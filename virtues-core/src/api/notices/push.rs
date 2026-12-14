//! Your server's notices, sent to your phones through Apple push.
//!
//! Each minute this reads the notice list (`super::notices`) and sends every
//! phone that gave your server a push address (`api::devices`) the notices it
//! has not had yet. virtues-api signs each one with the app's key and hands
//! it to Apple (`services/virtues-api/src/routes/apns.rs`). That key can reach
//! every phone that runs the app, so it never comes to a box.
//!
//! Without a linked key, or while virtues-api cannot sign, nothing is sent
//! and each phone posts the notices itself after its uploads
//! (`NoticePoster.swift`). The list a phone asks for says which notices are
//! sent from here (`Notice::pushed`), and records the rest as the phone's to
//! post, so no notice arrives both ways. `app_notice_deliveries` holds both.
//!
//! What Apple's answers do (agents/plan/reminders-plan.md, "Silent failures"):
//!
//! - 200: recorded as sent. Whether it shows is up to the phone.
//! - 410: the address is dead and is cleared, unless the phone reported an
//!   address after the time Apple gives, which means this send raced a new
//!   registration. The notice is left for the phone.
//! - 400 `BadDeviceToken` from both of Apple's servers: a build signed for
//!   neither. The phone posts its own notices until it next reports its
//!   address.
//! - Any other 400, and 413: this notification is wrong. It is left for the
//!   phone to post, and the address is kept.
//! - 403: our key or team is wrong. Nothing is recorded, every phone posts
//!   its own notices, and virtues-api is asked again an hour later.
//! - 429 and 5xx: sent again on the next pass.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::anyhow;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;

use super::Notice;
use crate::database::Database;
use crate::virtues_api::client::{BearerClient, Purpose};

const ROUTE: &str = "/v1/apns";
const PASS: Duration = Duration::from_secs(60);
/// How often virtues-api is asked again whether it can sign.
const ASK_AGAIN: Duration = Duration::from_secs(3600);
/// The row that says a phone's notices go by push from here on. Notice keys
/// always hold a colon, so neither marker can be a key.
const SEEDED: &str = "seeded";
/// The row that says Apple refused this phone's address on both servers.
const UNREACHABLE: &str = "unreachable";
/// More new notices than this for one phone go as one, as the phone does it.
const ONE_EACH_UP_TO: usize = 3;
/// Inside virtues-api's limits of 256 and 1024 bytes.
const TITLE_MAX_BYTES: usize = 200;
const BODY_MAX_BYTES: usize = 1000;
/// Apple's limit on a collapse id.
const ID_MAX_BYTES: usize = 64;
/// How long a delivery row outlives its notice on the list.
const KEEP: &str = "2 days";

/// Whether virtues-api said it can sign, the last time it was asked.
static READY: AtomicBool = AtomicBool::new(false);

pub fn ready() -> bool {
    READY.load(Ordering::Relaxed)
}

pub fn spawn(db: Database) {
    tokio::spawn(async move {
        let client = BearerClient::from_env(db.pool().clone()).with_purpose(Purpose::System);
        let mut asked: Option<tokio::time::Instant> = None;
        let mut tidied: Option<tokio::time::Instant> = None;
        loop {
            // Hourly, push or not: a phone's own fetches write rows too.
            if tidied.map_or(true, |t| t.elapsed() >= ASK_AGAIN) {
                match forget_settled(&db).await {
                    Ok(()) => tidied = Some(tokio::time::Instant::now()),
                    Err(e) => tracing::warn!(error = %e, "could not tidy notice deliveries"),
                }
            }
            if asked.map_or(true, |t| t.elapsed() >= ASK_AGAIN) {
                match can_sign(&client).await {
                    Ok(yes) => {
                        if yes != ready() {
                            tracing::info!(ready = yes, "Apple push through virtues-api");
                        }
                        READY.store(yes, Ordering::Relaxed);
                        asked = Some(tokio::time::Instant::now());
                    }
                    // Asked again on the next pass.
                    Err(e) => tracing::warn!(error = %e, "could not ask virtues-api about Apple push"),
                }
            }
            if ready() {
                match pass(&db, &client).await {
                    Ok(Pass::Done) => {}
                    Ok(Pass::CannotSign) => {
                        tracing::warn!("virtues-api cannot sign Apple push; phones post their own notices");
                        READY.store(false, Ordering::Relaxed);
                        asked = Some(tokio::time::Instant::now());
                    }
                    Err(e) => tracing::warn!(error = %e, "sending notices by Apple push failed; will retry"),
                }
            }
            tokio::time::sleep(PASS).await;
        }
    });
}

async fn can_sign(client: &BearerClient) -> anyhow::Result<bool> {
    match client.get_json(ROUTE).await {
        Ok(r) if r.is_success() => Ok(r.body.get("ready").and_then(Value::as_bool) == Some(true)),
        // Not linked, or a virtues-api from before this route.
        Ok(r) if matches!(r.status, 401 | 404) => Ok(false),
        Ok(r) => Err(anyhow!("virtues-api answered {}", r.status)),
        Err(e) if e.to_string().contains("no virtues_api key") => Ok(false),
        Err(e) => Err(e),
    }
}

/// Sets `pushed` on each notice for the device asking, and records the ones
/// it should post itself so they are never pushed later.
///
/// A notice already sent by push stays `pushed`, whatever happened since, so
/// the phone never posts it a second time. One the phone was given stays the
/// phone's. A new one is pushed when `ready` and the phone can be reached by
/// push ([`pushes_to`]).
pub async fn mark(pool: &PgPool, device_id: &str, list: &mut [Notice], ready: bool) -> crate::error::Result<()> {
    let Some(phone) = phone(pool, device_id).await? else {
        return Ok(());
    };
    let keys: Vec<&str> = list.iter().map(|n| n.key.as_str()).collect();
    let went: HashMap<String, String> = sqlx::query_as(
        "SELECT notice_key, via FROM app_notice_deliveries WHERE device_id = $1 AND notice_key = ANY($2)",
    )
    .bind(device_id)
    .bind(&keys)
    .fetch_all(pool)
    .await?
    .into_iter()
    .collect();
    let new_ones_pushed = ready && phone.pushes;
    let mut to_phone = Vec::new();
    for n in list.iter_mut() {
        n.pushed = match went.get(&n.key).map(String::as_str) {
            Some("push") => true,
            Some(_) => false,
            None => new_ones_pushed,
        };
        if !n.pushed && !went.contains_key(&n.key) {
            to_phone.push(n.key.clone());
        }
    }
    if phone.address.is_some() {
        record(pool, device_id, &to_phone, "phone", None, None).await?;
    }
    Ok(())
}

/// A paired device as this module sees it.
struct Phone {
    address: Option<String>,
    address_at: Option<DateTime<Utc>>,
    /// Has an address, was seeded, and Apple has not refused the address
    /// since the phone last reported it.
    pushes: bool,
}

/// `None` when there is no live device by that id, such as the console.
async fn phone(pool: &PgPool, device_id: &str) -> crate::error::Result<Option<Phone>> {
    let row: Option<(Option<String>, Option<DateTime<Utc>>, bool)> = sqlx::query_as(
        "SELECT d.push_address, d.push_address_at,
                d.push_address IS NOT NULL
                AND EXISTS (SELECT 1 FROM app_notice_deliveries s
                             WHERE s.device_id = d.id AND s.notice_key = $2)
                AND NOT EXISTS (SELECT 1 FROM app_notice_deliveries u
                                 WHERE u.device_id = d.id AND u.notice_key = $3
                                   AND u.created_at >= d.push_address_at)
           FROM app_device d
          WHERE d.id = $1 AND d.revoked_at IS NULL",
    )
    .bind(device_id)
    .bind(SEEDED)
    .bind(UNREACHABLE)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(address, address_at, pushes)| Phone { address, address_at, pushes }))
}

async fn record(
    pool: &PgPool,
    device_id: &str,
    keys: &[String],
    via: &str,
    status: Option<u16>,
    reason: Option<&str>,
) -> crate::error::Result<()> {
    if keys.is_empty() {
        return Ok(());
    }
    // A row is never overwritten: the first way a notice went is the way it went.
    sqlx::query(
        "INSERT INTO app_notice_deliveries (device_id, notice_key, via, apns_status, apns_reason)
         SELECT $1, k, $3, $4, $5 FROM unnest($2::text[]) AS k
         ON CONFLICT (device_id, notice_key) DO NOTHING",
    )
    .bind(device_id)
    .bind(keys)
    .bind(via)
    .bind(status.map(i32::from))
    .bind(reason)
    .execute(pool)
    .await?;
    Ok(())
}

enum Pass {
    Done,
    /// virtues-api cannot sign, or Apple refused our key.
    CannotSign,
}

async fn pass(db: &Database, client: &BearerClient) -> anyhow::Result<Pass> {
    let pool = db.pool();
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM app_device WHERE push_address IS NOT NULL AND revoked_at IS NULL ORDER BY id",
    )
    .fetch_all(pool)
    .await?;
    if ids.is_empty() {
        return Ok(Pass::Done);
    }
    let list = super::notices(db).await?;
    let keys: Vec<String> = list.iter().map(|n| n.key.clone()).collect();

    for device_id in ids {
        let Some(phone) = phone(pool, &device_id).await? else { continue };
        let Some(address) = phone.address.clone() else { continue };
        let had: Vec<String> =
            sqlx::query_scalar("SELECT notice_key FROM app_notice_deliveries WHERE device_id = $1")
                .bind(&device_id)
                .fetch_all(pool)
                .await?;
        // A phone's first pass sends nothing: what waits now was waiting
        // before push, and the phone has shown it or the Inbox holds it.
        if !had.iter().any(|k| k == SEEDED) {
            record(pool, &device_id, &[SEEDED.to_string()], "seed", None, None).await?;
            record(pool, &device_id, &keys, "seed", None, None).await?;
            continue;
        }
        if !phone.pushes {
            continue;
        }
        let fresh: Vec<&Notice> = list.iter().filter(|n| !had.contains(&n.key)).collect();
        for item in items(&fresh) {
            let answer = send(client, &address, &item).await?;
            match settle(pool, &device_id, &phone, &item.keys, &answer).await? {
                Next::Item => {}
                Next::Device => break,
                Next::CannotSign => return Ok(Pass::CannotSign),
            }
        }
    }
    Ok(Pass::Done)
}

/// Drops the rows of notices that left the list a while ago. A notice still
/// on the list keeps its row however old it is, or it would be sent again.
async fn forget_settled(db: &Database) -> anyhow::Result<()> {
    let keys: Vec<String> = super::notices(db).await?.into_iter().map(|n| n.key).collect();
    sqlx::query(&format!(
        "DELETE FROM app_notice_deliveries
          WHERE notice_key <> ALL($1) AND notice_key NOT IN ('{SEEDED}', '{UNREACHABLE}')
            AND created_at < now() - interval '{KEEP}'"
    ))
    .bind(&keys)
    .execute(db.pool())
    .await?;
    Ok(())
}

/// One notification to send, and the notices it stands for.
#[derive(Debug, PartialEq)]
struct Item {
    title: String,
    body: String,
    /// The phone names a notice it posts `notice:<key>`, and removes it from
    /// the lock screen once the key leaves the list. A pushed notice carries
    /// the same name when it fits Apple's limit, so that works for both.
    id: Option<String>,
    /// The in-app page a tap opens (`Notice::route`).
    route: String,
    keys: Vec<String>,
}

fn items(fresh: &[&Notice]) -> Vec<Item> {
    if fresh.len() <= ONE_EACH_UP_TO {
        return fresh
            .iter()
            .map(|n| {
                let id = format!("notice:{}", n.key);
                Item {
                    title: fit(&n.title, TITLE_MAX_BYTES),
                    body: fit(&n.body, BODY_MAX_BYTES),
                    id: (id.len() <= ID_MAX_BYTES).then_some(id),
                    route: n.route.clone(),
                    keys: vec![n.key.clone()],
                }
            })
            .collect();
    }
    // The phone's own wording for a busy hour (NoticePoster.swift). It never
    // says how many.
    vec![Item {
        title: "A few things need you".into(),
        body: fit(&format!("{}, and more. Open Virtues to see them.", fresh[0].title), BODY_MAX_BYTES),
        id: Some("notice:several".into()),
        // Where the notices it stands for are listed together.
        route: "/inbox".into(),
        keys: fresh.iter().map(|n| n.key.clone()).collect(),
    }]
}

/// `text` cut to `max` bytes at a word, with an ellipsis when cut.
fn fit(text: &str, max: usize) -> String {
    let t = text.trim();
    if t.len() <= max {
        return t.to_string();
    }
    let mut end = max - '…'.len_utf8();
    while !t.is_char_boundary(end) {
        end -= 1;
    }
    let cut = &t[..end];
    let cut = cut.rsplit_once(' ').map_or(cut, |(head, _)| head);
    format!("{}…", cut.trim_end())
}

#[derive(Debug)]
enum Answer {
    /// Apple's answer, passed on by virtues-api.
    Apple { status: u16, reason: Option<String>, dead_at: Option<DateTime<Utc>> },
    /// virtues-api refused the notification as malformed.
    Malformed,
    /// Over virtues-api's hourly limit, or Apple was unreachable from it.
    Later,
    /// Not linked, an older virtues-api, or no key there.
    CannotSign,
}

async fn send(client: &BearerClient, address: &str, item: &Item) -> anyhow::Result<Answer> {
    // A virtues-api from before `route` ignores it, and a tap then only
    // opens the app.
    let body = json!({ "address": address, "title": item.title, "body": item.body, "id": item.id, "route": item.route });
    let r = match client.post_json(ROUTE, &body).await {
        Ok(r) => r,
        Err(e) if e.to_string().contains("no virtues_api key") => return Ok(Answer::CannotSign),
        Err(e) => return Err(e),
    };
    Ok(match r.status {
        200 => {
            let status = r.body.get("status").and_then(Value::as_u64).ok_or_else(|| anyhow!("virtues-api sent no status"))?;
            Answer::Apple {
                status: u16::try_from(status)?,
                reason: r.body.get("reason").and_then(Value::as_str).map(str::to_owned),
                dead_at: r.body.get("timestamp").and_then(Value::as_i64).and_then(DateTime::from_timestamp_millis),
            }
        }
        400 => Answer::Malformed,
        401 | 404 | 503 => Answer::CannotSign,
        429 | 502 => Answer::Later,
        other => return Err(anyhow!("virtues-api answered {other} to a notification")),
    })
}

#[derive(Debug, PartialEq)]
enum Next {
    /// Send this phone's next item.
    Item,
    /// Leave this phone until the next pass.
    Device,
    CannotSign,
}

/// Writes down what `answer` means for the notices in one item.
async fn settle(pool: &PgPool, device_id: &str, phone: &Phone, keys: &[String], answer: &Answer) -> anyhow::Result<Next> {
    let (status, reason, dead_at) = match answer {
        Answer::Apple { status, reason, dead_at } => (*status, reason.as_deref(), *dead_at),
        Answer::Malformed => {
            record(pool, device_id, keys, "phone", None, Some("refused by virtues-api")).await?;
            return Ok(Next::Item);
        }
        Answer::Later => return Ok(Next::Device),
        Answer::CannotSign => return Ok(Next::CannotSign),
    };
    match (status, reason) {
        (200, _) => {
            record(pool, device_id, keys, "push", Some(200), None).await?;
            Ok(Next::Item)
        }
        (410, _) => {
            // Cleared only if the phone has not reported since Apple says the
            // address died, and has not reported since this pass read it.
            let dead_at = dead_at.unwrap_or_else(Utc::now);
            let cleared = sqlx::query(
                "UPDATE app_device SET push_address = NULL, push_address_at = NULL
                  WHERE id = $1 AND push_address_at = $2 AND push_address_at < $3",
            )
            .bind(device_id)
            .bind(phone.address_at)
            .bind(dead_at)
            .execute(pool)
            .await?;
            tracing::info!(cleared = cleared.rows_affected() == 1, "Apple says a phone's push address is gone");
            Ok(Next::Device)
        }
        (400, Some("BadDeviceToken" | "DeviceTokenNotForTopic")) => {
            sqlx::query(
                "INSERT INTO app_notice_deliveries (device_id, notice_key, via, apns_status, apns_reason)
                 VALUES ($1, $2, 'push', 400, $3)
                 ON CONFLICT (device_id, notice_key)
                 DO UPDATE SET apns_reason = EXCLUDED.apns_reason, created_at = now()",
            )
            .bind(device_id)
            .bind(UNREACHABLE)
            .bind(reason)
            .execute(pool)
            .await?;
            tracing::warn!(reason, "Apple refused a phone's push address on both servers; it posts its own notices");
            Ok(Next::Device)
        }
        (400 | 413, _) => {
            tracing::warn!(status, reason, "Apple refused a notification; the phone posts it");
            record(pool, device_id, keys, "phone", Some(status), reason).await?;
            Ok(Next::Item)
        }
        (403, _) => {
            tracing::error!(reason, "Apple refused our push key");
            Ok(Next::CannotSign)
        }
        _ => Ok(Next::Device),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(key: &str, title: &str) -> Notice {
        Notice {
            key: key.into(),
            kind: "reminder",
            title: title.into(),
            body: "You asked to be reminded.".into(),
            route: format!("/task/{}", key.rsplit(':').next().unwrap_or_default()),
            pushed: false,
        }
    }

    async fn pair(pool: &PgPool, id: &str, address: Option<&str>) {
        sqlx::query(
            "INSERT INTO app_device (id, user_id, kind, label, push_address, push_address_at)
             VALUES ($1, $2, 'mobile_app', 'Phone', $3, CASE WHEN $3::text IS NULL THEN NULL ELSE now() END)",
        )
        .bind(id)
        .bind(crate::middleware::http::OWNER_USER_ID)
        .bind(address)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn rows(pool: &PgPool, device_id: &str) -> Vec<(String, String, Option<i32>)> {
        sqlx::query_as(
            "SELECT notice_key, via, apns_status FROM app_notice_deliveries WHERE device_id = $1 ORDER BY notice_key",
        )
        .bind(device_id)
        .fetch_all(pool)
        .await
        .unwrap()
    }

    fn row(key: &str, via: &str, status: Option<i32>) -> (String, String, Option<i32>) {
        (key.into(), via.into(), status)
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_phone_posts_its_own_notices_until_push_reaches_it(pool: PgPool) {
        pair(&pool, "dev_phone", Some("a1b2")).await;
        pair(&pool, "dev_mac", None).await;

        // Push is ready, but the phone was never seeded: it posts, and what
        // it was given is recorded so push never sends it later.
        let mut list = vec![notice("reminder:r1", "Buy stamps")];
        mark(&pool, "dev_phone", &mut list, true).await.unwrap();
        assert!(!list[0].pushed);
        assert_eq!(rows(&pool, "dev_phone").await, vec![row("reminder:r1", "phone", None)]);

        // A device with no address gets the list as it was, and no rows.
        let mut list = vec![notice("reminder:r1", "Buy stamps")];
        mark(&pool, "dev_mac", &mut list, true).await.unwrap();
        assert!(!list[0].pushed);
        assert!(rows(&pool, "dev_mac").await.is_empty());

        // Seeded: a new notice is push's, and one the phone had stays its own.
        record(&pool, "dev_phone", &[SEEDED.into()], "seed", None, None).await.unwrap();
        let mut list = vec![notice("reminder:r1", "Buy stamps"), notice("reminder:r2", "Call the vet")];
        mark(&pool, "dev_phone", &mut list, true).await.unwrap();
        assert_eq!((list[0].pushed, list[1].pushed), (false, true));

        // Once sent, it stays push's even when push stops, so the phone never
        // posts it a second time. A new one goes to the phone.
        record(&pool, "dev_phone", &["reminder:r2".into()], "push", Some(200), None).await.unwrap();
        let mut list = vec![notice("reminder:r2", "Call the vet"), notice("reminder:r3", "Water the garden")];
        mark(&pool, "dev_phone", &mut list, false).await.unwrap();
        assert_eq!((list[0].pushed, list[1].pushed), (true, false));
        assert!(rows(&pool, "dev_phone").await.contains(&row("reminder:r3", "phone", None)));
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn apples_answers_are_written_down_as_the_plan_says(pool: PgPool) {
        pair(&pool, "dev_phone", Some("a1b2")).await;
        record(&pool, "dev_phone", &[SEEDED.into()], "seed", None, None).await.unwrap();
        let read = |pool: PgPool| async move { phone(&pool, "dev_phone").await.unwrap().unwrap() };
        let apple = |status, reason: Option<&str>, dead_at| Answer::Apple { status, reason: reason.map(Into::into), dead_at };
        let keys = |k: &str| vec![k.to_string()];

        let p = read(pool.clone()).await;
        assert!(p.pushes);
        assert_eq!(settle(&pool, "dev_phone", &p, &keys("k:ok"), &apple(200, None, None)).await.unwrap(), Next::Item);
        assert_eq!(settle(&pool, "dev_phone", &p, &keys("k:big"), &apple(413, Some("PayloadTooLarge"), None)).await.unwrap(), Next::Item);
        assert_eq!(settle(&pool, "dev_phone", &p, &keys("k:busy"), &apple(429, None, None)).await.unwrap(), Next::Device);
        assert_eq!(settle(&pool, "dev_phone", &p, &keys("k:key"), &apple(403, Some("InvalidProviderToken"), None)).await.unwrap(), Next::CannotSign);
        assert_eq!(settle(&pool, "dev_phone", &p, &keys("k:bad"), &Answer::Malformed).await.unwrap(), Next::Item);
        let got = rows(&pool, "dev_phone").await;
        assert!(got.contains(&row("k:ok", "push", Some(200))));
        assert!(got.contains(&row("k:big", "phone", Some(413))));
        assert!(got.contains(&row("k:bad", "phone", None)));
        assert!(!got.iter().any(|r| r.0 == "k:busy" || r.0 == "k:key"), "those are sent again later");

        // An address refused on both servers: the phone posts its own until
        // it reports its address again.
        settle(&pool, "dev_phone", &p, &keys("k:env"), &apple(400, Some("BadDeviceToken"), None)).await.unwrap();
        assert!(!read(pool.clone()).await.pushes);
        sqlx::query("UPDATE app_device SET push_address_at = now() + interval '1 second' WHERE id = 'dev_phone'")
            .execute(&pool)
            .await
            .unwrap();
        assert!(read(pool.clone()).await.pushes);

        // A 410 older than the phone's last report raced a new registration
        // and keeps the address. A newer one clears it.
        let p = read(pool.clone()).await;
        let before = p.address_at.unwrap() - chrono::Duration::minutes(5);
        settle(&pool, "dev_phone", &p, &keys("k:gone"), &apple(410, Some("Unregistered"), Some(before))).await.unwrap();
        assert!(read(pool.clone()).await.address.is_some());
        let after = p.address_at.unwrap() + chrono::Duration::minutes(5);
        settle(&pool, "dev_phone", &p, &keys("k:gone"), &apple(410, Some("Unregistered"), Some(after))).await.unwrap();
        let p = read(pool.clone()).await;
        assert!(p.address.is_none() && !p.pushes);
    }

    #[test]
    fn more_than_three_new_notices_go_as_one() {
        let ns: Vec<Notice> = (1..=4).map(|i| notice(&format!("reminder:r{i}"), "Buy stamps")).collect();
        let three: Vec<&Notice> = ns.iter().take(3).collect();
        let got = items(&three);
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].id.as_deref(), Some("notice:reminder:r1"));
        assert_eq!(got[0].route, "/task/r1");
        let four: Vec<&Notice> = ns.iter().collect();
        let got = items(&four);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].title, "A few things need you");
        assert_eq!(got[0].body, "Buy stamps, and more. Open Virtues to see them.");
        assert_eq!(got[0].keys.len(), 4);
        assert_eq!(got[0].route, "/inbox");
    }

    #[test]
    fn a_long_title_is_cut_at_a_word_and_a_long_key_sends_no_id() {
        let long = notice(&format!("reminder:{}", "x".repeat(70)), &"word ".repeat(60));
        let got = items(&[&long]);
        assert!(got[0].title.len() <= TITLE_MAX_BYTES && got[0].title.ends_with("word…"), "{}", got[0].title);
        assert_eq!(got[0].id, None);
        assert_eq!(fit("  short  ", 10), "short");
        assert!(fit(&"é".repeat(200), 11).len() <= 11);
    }
}
