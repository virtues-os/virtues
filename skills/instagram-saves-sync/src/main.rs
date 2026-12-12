//! Instagram saves sync.
//!
//! Cron-driven, per-credential. Replays the same authenticated call the
//! Instagram web app makes for its Saved feed — there is no read API for your
//! own saves a personal appliance can use, and this is not that API: it is the
//! web client's own request, made from the box.
//!
//! A spike (agents/record/bookmarks.md) established that the box can
//! replay `GET /api/v1/feed/saved/posts/` from its own IP and get a 200. The
//! credential is the browser's cookie jar: the login `sessionid`, the
//! `csrftoken` (which Instagram wants echoed in the `x-csrftoken` header), and
//! the device cookies the server checks. One header is unresolved —
//! `x-ig-www-claim`, an HMAC — so the skill sends it when the credential
//! carries one (the collector harvest can supply it) and, if a run 401/302s
//! without it, fails loudly saying so rather than syncing nothing.
//!
//! The half that makes an image findable is not the page — the permalink is
//! login-walled and will not fetch — it is the caption (written here as the
//! description) and the picture. Each saved image's CDN URL is signed and
//! expires within hours, long before a delayed enrichment sweep would reach it,
//! so this sync downloads the image now and keeps it in Drive; the image pass
//! (`bookmark_enrichment::enrich_image`) reads it from there. Caption
//! findability survives even when the image cannot be fetched: the row is
//! written either way.
//!
//! When the server runs its own browser, the request is made from a
//! side tab on instagram.com there instead (`virtues_skills::browser`):
//! the site sees its own page asking, with the tab's cookies, its own
//! `x-ig-www-claim` and Chrome's headers. The stored sign-in starts the
//! browser's session, and the browser keeps whatever the site changes in it.
//! Replay stays for servers without a browser.
//!
//! In the browser, a run first opens Instagram's home page and reads it as
//! a person does, with a pause and a few scrolls, then asks for the saves
//! from that page. It makes no other request to Instagram's API. Pages
//! after the first wait a few seconds, never the same number twice in a row.
//!
//! Saves are an EVENT source, not a snapshot: a post's absence from a page
//! means nothing, so there is no tombstoning. Un-saves are a known gap, as with
//! X un-bookmarks and GitHub un-stars.

mod transform;

use anyhow::{Context, Result};
use virtues_skills::CheckStatus;
use serde_json::Value;
use virtues::storage::lake;
use virtues_helpers::{connect_from_env, output, read_input};

const ACTION: &str = "instagram_saves_sync";
const SAVED_URL: &str = "https://www.instagram.com/api/v1/feed/saved/posts/";

/// The page the browser asks from.
const HOME: &str = "https://www.instagram.com/";

/// The config key for the sign-in the browser last started from: a digest
/// of its session cookie, never the cookie.
const SEEDED_KEY: &str = "browser_session";

/// The web client's app id, a public constant it sends on every request.
const IG_APP_ID: &str = "936619743392459";

/// Runaway guard and first-backfill ceiling. At the endpoint's 25 a page this
/// reaches ~1,500 saves; stated in the summary when hit, per the no-silent-caps
/// rule.
const MAX_PAGES: u32 = 60;

#[tokio::main]
async fn main() -> Result<()> {
    virtues_skills::init_tracing();

    let mut input = read_input()?;
    let pool = connect_from_env("virtues-action-instagram_saves_sync").await?;

    // The browser needs the sign-in as a cookie jar to start from; one
    // pasted as a header string replays as before. A browser that is not
    // ready (still downloading, or failing to start) leaves this run on
    // replay too.
    let browser = if virtues_skills::browser::socket().is_some() && virtues_skills::has_cookie_jar(&input) {
        // A sign-in the browser has not started from yet (the owner
        // reconnected) replaces its cookies. Otherwise the cookies the
        // browser has stay: the site may have changed them since the
        // sign-in was stored.
        let stored = stored_session(&input);
        let replace = stored.is_some() && stored.as_deref() != virtues_skills::config_str(&input, SEEDED_KEY);
        match virtues_skills::browser::seed(HOME, replace).await {
            Ok(set) => {
                if let (true, Some(s)) = (replace, stored) {
                    input.config[SEEDED_KEY] = Value::String(s);
                }
                tracing::info!(set, replace, "instagram: asking from the server's browser");
                true
            }
            Err(e) => {
                tracing::warn!(error = %e, "instagram: the server's browser is not ready; replaying the session");
                false
            }
        }
    } else {
        false
    };
    let cookies = if browser {
        String::new()
    } else {
        virtues_skills::cookie_header(&input, "cookies")?.trim().to_string()
    };
    let csrftoken = if browser {
        String::new()
    } else {
        csrftoken_from(&cookies).context("the saved cookies carry no csrftoken — re-copy the whole cookie jar")?
    };
    // Optional: only present if the collector harvest captured it. Read without
    // erroring, because a manual paste has no way to supply it.
    let www_claim = input
        .credentials
        .as_ref()
        .and_then(|c| c.get("secrets"))
        .and_then(|s| s.get("www_claim"))
        .and_then(Value::as_str)
        .map(str::to_string);

    let last_seen = virtues_skills::config_str(&input, "newest_id").map(String::from);

    let storage = lake::storage_from_env()?;
    // Redirects are not followed: a dead session is a 302 to the login page,
    // which the status check below turns into a reconnect request.
    let client = virtues_skills::http_client_no_redirects();

    let mut total_written = 0usize;
    let mut images_stored = 0usize;
    // Each author's picture, kept once per run: a run often holds several
    // saves from one account, and the Drive copy is content-addressed anyway.
    // `None` remembers a picture that could not be kept, so it is not retried
    // for every post.
    let mut author_pictures: std::collections::HashMap<String, Option<String>> =
        std::collections::HashMap::new();
    let mut new_high: Option<String> = None;
    let mut max_id: Option<String> = None;
    let mut reached_last_seen = false;
    let mut hit_page_cap = true;
    let mut items_seen = 0usize;

    // A visit that lands on the login page ends the run before any request
    // to Instagram's API: a session Instagram ended is never asked again.
    if browser && visit_home().await {
        virtues_skills::needs_reconnect(&pool, &input, "Instagram ended this session. Log in again to reconnect.").await;
        anyhow::bail!("instagram sent the server's browser to its login page. Reconnect Instagram.");
    }

    for page in 0..MAX_PAGES {
        // Pace multi-page runs — Instagram flags rapid automated access, and a
        // flagged session costs the whole credential. Only a first backfill
        // pages at all; a steady-state run is one page and never sleeps.
        if page > 0 {
            tokio::time::sleep(page_pause()).await;
        }

        let body: Value = if browser {
            match browser_page(max_id.as_deref()).await? {
                Some(body) => body,
                None => {
                    virtues_skills::needs_reconnect(
                        &pool,
                        &input,
                        "Instagram ended this session. Log in again to reconnect.",
                    )
                    .await;
                    anyhow::bail!("instagram sent the server's browser to its login page. Reconnect Instagram.");
                }
            }
        } else {
        let mut req = client
            .get(SAVED_URL)
            .header("accept", "*/*")
            .header("x-ig-app-id", IG_APP_ID)
            .header("x-csrftoken", &csrftoken)
            .header("x-requested-with", "XMLHttpRequest")
            .header("cookie", &cookies)
            .header("referer", "https://www.instagram.com/")
            .header("user-agent", virtues_skills::session_user_agent(&input));
        if let Some(claim) = &www_claim {
            req = req.header("x-ig-www-claim", claim);
        }
        if let Some(cursor) = &max_id {
            req = req.query(&[("max_id", cursor.as_str())]);
        }

        let resp = req
            .send()
            .await
            .context("instagram saved-feed request failed")?;
        // A 302 to login or a 401 is the session gone, or the missing
        // www-claim. Say which, loudly, rather than treating an empty redirect
        // body as "no saves".
        let status = resp.status();
        if status.is_redirection() || status == reqwest::StatusCode::UNAUTHORIZED {
            virtues_skills::needs_reconnect(
                &pool,
                &input,
                "Instagram ended this session. Log in again to reconnect.",
            )
            .await;
            anyhow::bail!(
                "instagram returned {status} — the session is invalid, or the request needs an \
                 x-ig-www-claim header this credential does not carry. Reconnect Instagram."
            );
        }
        let resp = resp
            .check_status("Instagram saves")
            .await?;
        resp.json().await.context("instagram response was not JSON")?
        };
        lake::archive_cloud(&pool, &storage, "instagram", ACTION, "saves", &[body.clone()]).await?;

        let page_data = transform::parse_page(&body)?;
        items_seen += page_data.items.len();
        if new_high.is_none() {
            new_high = page_data.items.first().map(|i| i.media_id.clone());
        }

        for save in page_data.items {
            if last_seen.as_deref() == Some(save.media_id.as_str()) {
                reached_last_seen = true;
                break;
            }
            // Best-effort: keep the picture so the image pass can read it. A
            // failure (expired URL, CDN hiccup) is logged and the row is still
            // written — the caption alone makes it findable.
            let stored = match &save.image_url {
                Some(url) => match virtues::bookmark_media::store_saved_image(&pool, url).await {
                    Ok(s) => {
                        images_stored += 1;
                        Some(s)
                    }
                    Err(e) => {
                        tracing::warn!(media_id = %save.media_id, error = %e,
                            "could not store a saved image; writing the caption alone");
                        None
                    }
                },
                None => None,
            };
            // The author's picture link expires as the post's does, so it is
            // kept now rather than by a later pass.
            let author_picture = match (&save.author, &save.author_picture_url) {
                (Some(author), Some(url)) => {
                    if !author_pictures.contains_key(author) {
                        let kept = match virtues::bookmark_media::store_saved_image(&pool, url).await {
                            Ok(img) => Some(img.file_id),
                            Err(e) => {
                                tracing::warn!(author = %author, error = %e,
                                    "could not keep an author's picture; showing the name alone");
                                None
                            }
                        };
                        author_pictures.insert(author.clone(), kept);
                    }
                    author_pictures.get(author).cloned().flatten()
                }
                _ => None,
            };
            total_written +=
                transform::write_save(&pool, &save, stored.as_ref(), author_picture.as_deref()).await?;
        }

        if reached_last_seen {
            hit_page_cap = false;
            break;
        }
        match page_data.next_max_id {
            Some(next) if page_data.more_available && Some(&next) != max_id.as_ref() => {
                max_id = Some(next);
            }
            _ => {
                hit_page_cap = false;
                break;
            }
        }
    }

    if empty_first_run(last_seen.as_deref(), items_seen) {
        anyhow::bail!(
            "Instagram answered with no saved posts for this connection. If you have saves, \
             Instagram may be hiding them from your server: reconnect Instagram. If you have \
             none yet, this clears after your first save."
        );
    }

    if let Some(id) = new_high {
        input.config["newest_id"] = Value::String(id);
    }

    let mut summary = if total_written == 0 {
        "no new Instagram saves".to_string()
    } else {
        format!("synced {total_written} Instagram saves ({images_stored} images kept)")
    };
    if hit_page_cap {
        summary.push_str(&format!(
            " — stopped at the {MAX_PAGES}-page cap; saves past the oldest fetched are not synced yet"
        ));
    }
    output(&summary, &input.config)
}

/// Open the home page in the browser and read it as a person does, so the
/// request for saves comes from a visit to it. A visit that fails leaves
/// the run to ask anyway: the request after it says whether the session
/// still works. Answers whether Instagram sent the visit to its login page.
async fn visit_home() -> bool {
    match virtues_skills::browser::visit(HOME).await {
        Ok(at) => {
            let login = at.contains("/accounts/login");
            tracing::info!(login, "instagram: visited before asking");
            login
        }
        Err(e) => {
            tracing::warn!(error = %e, "instagram: the visit before asking failed");
            false
        }
    }
}

/// A short digest of the stored sign-in's session cookie, which changes
/// when the owner signs in again.
fn stored_session(input: &virtues_helpers::SkillInput) -> Option<String> {
    let id = virtues_skills::cookie(input, "sessionid").ok()?;
    Some(virtues::bookmark_media::sha256_hex(id.as_bytes())[..16].to_string())
}

/// Two to five seconds, to the millisecond, from the clock's nanoseconds.
fn page_pause() -> std::time::Duration {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    std::time::Duration::from_millis(2_000 + u64::from(nanos) % 3_000)
}

/// One page of saves from the server's browser, or `None` when Instagram
/// ended the session. An ended session is not asked again: a request
/// after Instagram ends a session is one more mark of a program.
async fn browser_page(max_id: Option<&str>) -> Result<Option<Value>> {
    let url = match max_id {
        Some(cursor) => reqwest::Url::parse_with_params(SAVED_URL, &[("max_id", cursor)])?.to_string(),
        None => SAVED_URL.to_string(),
    };
    let headers = [
        ("accept", "*/*"),
        ("x-ig-app-id", IG_APP_ID),
        ("x-csrftoken", "{cookie:csrftoken}"),
        ("x-requested-with", "XMLHttpRequest"),
        // What Instagram's page sends before it has a claim of its own.
        ("x-ig-www-claim", "{sessionStorage:www-claim-v2|0}"),
    ];
    let got = virtues_skills::browser::fetch(HOME, &url, &headers).await?;
    if got.redirected || got.status == 401 || got.page_url.contains("/accounts/login") {
        return Ok(None);
    }
    if !(200..300).contains(&got.status) {
        let said: String = got.body.chars().take(300).collect();
        anyhow::bail!("Instagram saves returned {} from the server's browser: {said}", got.status);
    }
    Ok(Some(serde_json::from_str(&got.body).context("instagram response was not JSON")?))
}

/// Whether a run found nothing on a connection that has never synced. A
/// session Instagram does not trust can get an empty list with an `ok`
/// status, which would otherwise read as "no new saves" on every run.
fn empty_first_run(last_seen: Option<&str>, items_seen: usize) -> bool {
    last_seen.is_none() && items_seen == 0
}

/// Pull the `csrftoken` value out of a `Cookie:` header string. Instagram wants
/// it echoed in the `x-csrftoken` header, and it is already inside the jar the
/// person pasted, so ask for it once rather than as a second field.
fn csrftoken_from(cookies: &str) -> Option<String> {
    cookies.split(';').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k.trim() == "csrftoken")
            .then(|| v.trim().to_string())
            .filter(|s| !s.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_pause_is_two_to_five_seconds() {
        for _ in 0..50 {
            let p = page_pause();
            assert!(p >= std::time::Duration::from_secs(2) && p < std::time::Duration::from_secs(5));
        }
    }

    #[test]
    fn csrftoken_is_read_out_of_the_jar() {
        let jar = "datr=abc; csrftoken=THE_TOKEN; sessionid=1%3Axyz; mid=zzz";
        assert_eq!(csrftoken_from(jar).as_deref(), Some("THE_TOKEN"));
    }

    #[test]
    fn only_an_empty_answer_on_a_first_run_is_a_problem() {
        assert!(empty_first_run(None, 0));
        assert!(!empty_first_run(None, 3));
        assert!(!empty_first_run(Some("123_456"), 0));
    }

    #[test]
    fn a_jar_without_a_csrftoken_is_none() {
        assert_eq!(csrftoken_from("sessionid=1%3Axyz; mid=zzz"), None);
        assert_eq!(csrftoken_from("csrftoken=  ; sessionid=x"), None);
    }
}
