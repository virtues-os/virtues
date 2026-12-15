//! Conversations whose source already says what belongs together: an email
//! thread, and a chat imported from another assistant.
//!
//! Nothing is cut here. An email's `conversation_id` (the Gmail threadId or
//! the Outlook conversationId) and an imported AI chat's `conversation_id`
//! name the conversation, and every member with that id is in it, however
//! long the thread goes quiet (the project owner, 2026-11-30, after the gaps
//! were measured: "Yes, settle both"). Ids are still minted and carried by
//! overlap (`super::carry`), so a split added later keeps every link.
//!
//! **Email** text is read for people: quoted replies and signatures are split
//! off ([`split_quoted`]), so a thread's text is each email's own words once.
//! A thread you never wrote in, where every email came from an automated
//! address or is bulk mail, is marked `is_automated` and gets no title,
//! summary, task or project. Bulk mail sits in one of Gmail's bulk tabs
//! (Promotions, Updates, Forums, Social, and not Personal) and is neither a
//! forward nor from someone you have written to ([`is_automated`]): Gmail
//! files a booking a relative forwards you under Updates too. Receipts and newsletters come from
//! addresses like hello@ or team@ as often as from noreply@, and Gmail's own
//! tabs sort them far better than an address list can ([`BULK_TABS`]).
//!
//! **AI chats** are cut into exchanges: each question you asked and the
//! answers to it are one exchange, so a question is read and searched with
//! its answer.
//!
//! A conversation is open while a member arrived in the last [`OPEN_FOR`];
//! after that it is closed and can be titled. A new member opens it again.
//! See `agents/plan/sessions-plan.md`, slice 6.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use sqlx::{PgPool, Row};

use super::carry::{carry, lost_members, lost_words, mint, overlaps};
use super::Kind;
use crate::error::Result;

/// How long after its last member a conversation stays open.
const OPEN_FOR: Duration = Duration::days(1);

/// The most of one member's own words a conversation's text keeps.
const MEMBER_CHARS: usize = 4_000;

/// A pass reads rows changed since the last pass started, less this.
const SINCE_SLACK: Duration = Duration::minutes(5);

/// One email or one AI chat turn, as a conversation reads it.
#[derive(Debug, Clone)]
pub struct Member {
    pub id: String,
    pub at: DateTime<Utc>,
    pub from_me: bool,
    /// "You", the sender's name or address, or the assistant's name.
    pub who: String,
    /// An email's sender address; `None` for a chat turn.
    pub address: Option<String>,
    /// An email Gmail sorted into a bulk tab and not into Personal
    /// ([`BULK_TABS`]), which is not a forward ([`FORWARD`]). `false` for a
    /// chat turn. Whether you have written to its sender is asked once per
    /// thread ([`is_automated`]), because it reads all your sent mail.
    pub is_bulk: bool,
    pub subject: Option<String>,
    /// The member's own words: an email without its quoted replies and
    /// signature.
    pub text: String,
    /// What was split off an email: the quoted replies and the signature.
    pub quoted: Option<String>,
    pub provider: String,
}

/// An email body cut into the sender's own words and the rest: the quoted
/// earlier emails and the signature. The rest starts at the first line that
/// begins a quote ("> …", "On … wrote:", an Outlook header block, a forwarded
/// or original message marker) or a signature ("-- ", "Sent from my …").
pub fn split_quoted(body: &str) -> (String, Option<String>) {
    let lines: Vec<&str> = body.lines().collect();
    let starts_rest = |i: usize| {
        let l = lines[i].trim();
        let next = |k: usize| lines.get(i + k).map(|s| s.trim()).unwrap_or("");
        l.starts_with('>')
            || l == "--"
            || lines[i] == "-- "
            || l.starts_with("Sent from my ")
            || l.contains("-----Original Message-----")
            || l.contains("---------- Forwarded message")
            || l.starts_with("________________________________")
            || (l.starts_with("On ") && (l.ends_with("wrote:") || next(1).ends_with("wrote:")))
            || (l.starts_with("From: ") && (1..=4).any(|k| next(k).starts_with("Sent: ") || next(k).starts_with("Date: ")))
    };
    let cut = (0..lines.len()).find(|&i| starts_rest(i)).unwrap_or(lines.len());
    let own = lines[..cut].join("\n").trim().to_string();
    let rest = lines[cut..].join("\n").trim().to_string();
    (own, (!rest.is_empty()).then_some(rest))
}

/// A subject without its reply and forward prefixes.
fn clean_subject(subject: &str) -> String {
    let mut s = subject.trim();
    loop {
        let lower = s.to_ascii_lowercase();
        let Some(rest) = ["re:", "fw:", "fwd:", "aw:"].iter().find_map(|p| lower.starts_with(p).then(|| &s[p.len()..])) else {
            return s.to_string();
        };
        s = rest.trim_start();
    }
}

/// The assistant's name as you would say it.
pub fn assistant_name(provider: &str) -> &'static str {
    match provider.to_ascii_lowercase().as_str() {
        "claude" | "anthropic" => "Claude",
        "chatgpt" | "openai" => "ChatGPT",
        "gemini" | "google" => "Gemini",
        _ => "The assistant",
    }
}

/// Gmail's tabs for mail nobody wrote to you in person. An email with one of
/// these labels and without `CATEGORY_PERSONAL` is bulk mail. Outlook mail
/// carries none of them, so only its sender address can mark it.
const BULK_TABS: [&str; 4] = ["CATEGORY_PROMOTIONS", "CATEGORY_UPDATES", "CATEGORY_FORUMS", "CATEGORY_SOCIAL"];

/// A subject that forwards mail, as a Postgres regular expression read
/// case-insensitively: "Fwd:", "FW:", "Re: Fwd:" or "[Fwd: ...]". A person
/// forwards; a mailing does not.
const FORWARD: &str = r"^\s*(re\s*:\s*)*\[?\s*fwd?\s*:";

/// One conversation's members, oldest first.
pub async fn load_members<'e>(db: impl sqlx::PgExecutor<'e>, kind: Kind, conversation_id: &str) -> Result<Vec<Member>> {
    let mut out = Vec::new();
    match kind {
        Kind::Email => {
            for r in sqlx::query(
                "SELECT id, occurred_at, direction, from_name, from_email, subject, body, source_provider, \
                        COALESCE(labels ?| $2 AND NOT labels ? 'CATEGORY_PERSONAL', false) \
                        AND COALESCE(subject, '') !~* $3 AS is_bulk \
                 FROM data_communication_email \
                 WHERE conversation_id = $1 AND deleted_at_source IS NULL ORDER BY occurred_at, id",
            )
            .bind(conversation_id)
            .bind(&BULK_TABS[..])
            .bind(FORWARD)
            .fetch_all(db)
            .await?
            {
                let from_me = r.try_get::<Option<String>, _>("direction")?.as_deref() == Some("sent");
                let name: Option<String> = r.try_get("from_name")?;
                let address: Option<String> = r.try_get("from_email")?;
                let body: Option<String> = r.try_get("body")?;
                let (own, quoted) = split_quoted(body.as_deref().unwrap_or(""));
                out.push(Member {
                    id: r.try_get("id")?,
                    at: r.try_get("occurred_at")?,
                    from_me,
                    who: if from_me {
                        "You".into()
                    } else {
                        name.filter(|n| !n.trim().is_empty()).or(address.clone()).unwrap_or_else(|| "Someone".into())
                    },
                    address,
                    is_bulk: r.try_get("is_bulk")?,
                    subject: r.try_get::<Option<String>, _>("subject")?.map(|s| clean_subject(&s)).filter(|s| !s.is_empty()),
                    text: own,
                    quoted,
                    provider: r.try_get("source_provider")?,
                });
            }
        }
        Kind::AiChat => {
            for r in sqlx::query(
                "SELECT id, occurred_at, role, content, provider, source_provider FROM data_content_conversation \
                 WHERE conversation_id = $1 AND deleted_at_source IS NULL ORDER BY occurred_at, id",
            )
            .bind(conversation_id)
            .fetch_all(db)
            .await?
            {
                let role: Option<String> = r.try_get("role")?;
                let from_me = role.as_deref() == Some("user");
                let provider: Option<String> = r.try_get("provider")?;
                out.push(Member {
                    id: r.try_get("id")?,
                    at: r.try_get("occurred_at")?,
                    from_me,
                    who: if from_me { "You".into() } else { assistant_name(provider.as_deref().unwrap_or("")).into() },
                    address: None,
                    is_bulk: false,
                    subject: None,
                    text: r.try_get::<Option<String>, _>("content")?.unwrap_or_default().trim().to_string(),
                    quoted: None,
                    provider: r.try_get("source_provider")?,
                });
            }
        }
        Kind::Messages => unreachable!("message conversations are cut by sessionize::messages"),
        Kind::Audio => unreachable!("recorded conversations are cut by sessionize::audio"),
    }
    Ok(out)
}

/// A conversation's words in order, for search and the Lite call: one
/// "Name: words" block per member, each held to [`MEMBER_CHARS`].
pub fn content(members: &[Member]) -> String {
    members
        .iter()
        .filter(|m| !m.text.is_empty())
        .map(|m| {
            let text: String = m.text.chars().take(MEMBER_CHARS).collect();
            format!("{}: {}", m.who, text)
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Each exchange of an AI chat as a range of its members: a question you
/// asked and the answers to it. Turns before your first question are their
/// own exchange.
pub fn exchanges(members: &[Member]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for i in 1..members.len() {
        if members[i].from_me && !members[i - 1].from_me {
            out.push(start..i);
            start = i;
        }
    }
    if !members.is_empty() {
        out.push(start..members.len());
    }
    out
}

/// Whether you never wrote in this thread and every email in it is bulk mail
/// or came from an automated address.
fn only_automated(members: &[Member]) -> bool {
    !members.is_empty()
        && members.iter().all(|m| {
            !m.from_me && (m.is_bulk || m.address.as_deref().is_some_and(virtues_helpers::handles::is_automated_address))
        })
}

/// Whether a thread is automated: [`only_automated`], and you have never
/// written to anyone whose bulk mail is in it. Gmail files a booking a
/// relative sends you under Updates too.
async fn is_automated(conn: &mut sqlx::PgConnection, members: &[Member], written: &mut WrittenTo) -> Result<bool> {
    if !only_automated(members) {
        return Ok(false);
    }
    let senders: Vec<String> = members
        .iter()
        .filter(|m| m.is_bulk)
        .filter_map(|m| m.address.as_deref())
        .filter(|a| !virtues_helpers::handles::is_automated_address(a))
        .map(str::to_lowercase)
        .collect();
    Ok(!written.any(conn, &senders).await?)
}

/// Every address on mail you sent (To, Cc and Bcc), lowercase, one row each,
/// as `a` from `e`. A caller narrows it with `AND`.
const SENT_TO: &str = "SELECT lower(t.a) AS a FROM data_communication_email e \
     CROSS JOIN LATERAL jsonb_array_elements_text( \
         CASE WHEN jsonb_typeof(e.to_emails || e.cc_emails || e.bcc_emails) = 'array' \
              THEN e.to_emails || e.cc_emails || e.bcc_emails ELSE '[]'::jsonb END) AS t(a) \
     WHERE e.direction = 'sent'";

/// Whether you have ever sent mail to one of `addrs`. `addrs` are lowercase.
pub(crate) async fn owner_wrote_to_any<'e>(db: impl sqlx::PgExecutor<'e>, addrs: &[String]) -> Result<bool> {
    if addrs.is_empty() {
        return Ok(false);
    }
    Ok(sqlx::query_scalar(&format!("SELECT EXISTS ({SENT_TO} AND lower(t.a) = ANY($1))"))
        .bind(addrs)
        .fetch_one(db)
        .await?)
}

/// The addresses you have sent mail to, read on first need and kept for the
/// rest of a pass. Reading them covers all your sent mail, so a pass over a
/// mailbox's first sync reads them once and not once per thread.
#[derive(Default)]
pub struct WrittenTo(Option<HashSet<String>>);

impl WrittenTo {
    /// Whether you have sent mail to one of `addrs`, which are lowercase.
    async fn any(&mut self, conn: &mut sqlx::PgConnection, addrs: &[String]) -> Result<bool> {
        if addrs.is_empty() {
            return Ok(false);
        }
        if self.0.is_none() {
            let all: Vec<String> = sqlx::query_scalar(&format!("SELECT DISTINCT a FROM ({SENT_TO}) sent"))
                .fetch_all(&mut *conn)
                .await?;
            self.0 = Some(all.into_iter().collect());
        }
        Ok(self.0.as_ref().is_some_and(|all| addrs.iter().any(|a| all.contains(a))))
    }
}

/// The automated threads with mail from someone you sent mail to after
/// `since`. Whether a thread is automated depends on mail outside it, so a
/// thread cut before your mail to its sender synced, or before you first
/// wrote to them, is cut again.
async fn written_to_since(pool: &PgPool, since: DateTime<Utc>) -> Result<Vec<String>> {
    let addrs: Vec<String> = sqlx::query_scalar(&format!("SELECT DISTINCT a FROM ({SENT_TO} AND e.updated_at > $1) sent"))
        .bind(since)
        .fetch_all(pool)
        .await?;
    if addrs.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_scalar(
        "SELECT DISTINCT s.conversation_id FROM data_email_session s \
         JOIN data_communication_email m ON m.conversation_id = s.conversation_id \
         WHERE s.is_automated AND m.direction = 'received' AND lower(m.from_email) = ANY($1)",
    )
    .bind(&addrs)
    .fetch_all(pool)
    .await?)
}

struct OldSession {
    id: String,
    started_at: DateTime<Utc>,
    ended_at: DateTime<Utc>,
    member_count: i32,
    content: String,
    title: Option<String>,
    summary: Option<String>,
    summary_model: Option<String>,
    summarized_at: Option<DateTime<Utc>>,
    summary_tried_at: Option<DateTime<Utc>>,
    is_title_yours: bool,
    opened_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

/// Rebuild one conversation from its members. A conversation with no members
/// left is removed.
pub async fn resessionize(pool: &PgPool, kind: Kind, conversation_id: &str) -> Result<()> {
    resessionize_with(pool, kind, conversation_id, &mut WrittenTo::default()).await
}

/// [`resessionize`] with the pass's [`WrittenTo`].
async fn resessionize_with(pool: &PgPool, kind: Kind, conversation_id: &str, written: &mut WrittenTo) -> Result<()> {
    // Read under the lock a rename and the opened mark take too.
    let mut tx = pool.begin().await?;
    super::carry::lock(&mut tx, kind.record_type(), conversation_id).await?;
    let members = load_members(&mut *tx, kind, conversation_id).await?;
    let table = kind.table();
    let old_rows = sqlx::query(&format!(
        "SELECT id, started_at, ended_at, member_count, content, title, summary, summary_model, summarized_at, \
                summary_tried_at, is_title_yours, opened_at, created_at FROM {table} WHERE conversation_id = $1 ORDER BY started_at"
    ))
    .bind(conversation_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut old = Vec::with_capacity(old_rows.len());
    for r in &old_rows {
        old.push(OldSession {
            id: r.try_get("id")?,
            started_at: r.try_get("started_at")?,
            ended_at: r.try_get("ended_at")?,
            member_count: r.try_get("member_count")?,
            content: r.try_get::<Option<String>, _>("content")?.unwrap_or_default(),
            title: r.try_get("title")?,
            summary: r.try_get("summary")?,
            summary_model: r.try_get("summary_model")?,
            summarized_at: r.try_get("summarized_at")?,
            summary_tried_at: r.try_get("summary_tried_at")?,
            is_title_yours: r.try_get("is_title_yours")?,
            opened_at: r.try_get("opened_at")?,
            created_at: r.try_get("created_at")?,
        });
    }
    let old_ids: Vec<String> = old.iter().map(|o| o.id.clone()).collect();
    let old_spans: Vec<_> = old.iter().map(|o| (o.started_at, o.ended_at)).collect();
    let times: Vec<DateTime<Utc>> = members.iter().map(|m| m.at).collect();
    // One conversation per id today; the carry still runs, so a split rule
    // added later keeps ids.
    let pieces: Vec<std::ops::Range<usize>> = if members.is_empty() { Vec::new() } else { vec![0..members.len()] };
    let shared = overlaps(&times, &pieces, &old_spans);
    let carried = carry(&shared);

    let old_exchanges: HashMap<String, Vec<(String, DateTime<Utc>, DateTime<Utc>, i32, Option<String>, DateTime<Utc>)>> =
        if kind == Kind::AiChat {
            let mut m: HashMap<String, Vec<_>> = HashMap::new();
            for r in sqlx::query(
                "SELECT id, session_id, started_at, ended_at, member_count, heading, created_at FROM data_session_exchange \
                 WHERE session_record_type = $1 AND session_id = ANY($2) ORDER BY session_id, ordinal",
            )
            .bind(kind.record_type())
            .bind(&old_ids)
            .fetch_all(&mut *tx)
            .await?
            {
                m.entry(r.try_get("session_id")?).or_default().push((
                    r.try_get("id")?,
                    r.try_get("started_at")?,
                    r.try_get("ended_at")?,
                    r.try_get("member_count")?,
                    r.try_get("heading")?,
                    r.try_get("created_at")?,
                ));
            }
            m
        } else {
            HashMap::new()
        };

    let mut people: HashMap<String, Vec<String>> = HashMap::new();
    let ids: Vec<String> = members.iter().map(|m| m.id.clone()).collect();
    for r in sqlx::query(
        "SELECT source_id, entity_id FROM wiki_refs WHERE source_table = $1 AND entity_type = 'person' AND source_id = ANY($2)",
    )
    .bind(kind.member_table())
    .bind(&ids)
    .fetch_all(&mut *tx)
    .await?
    {
        people.entry(r.try_get("source_id")?).or_default().push(r.try_get("entity_id")?);
    }

    let now = Utc::now();
    sqlx::query("DELETE FROM data_session_exchange WHERE session_record_type = $1 AND session_id = ANY($2)")
        .bind(kind.record_type())
        .bind(&old_ids)
        .execute(&mut *tx)
        .await?;
    sqlx::query(&format!("DELETE FROM {table} WHERE id = ANY($1)"))
        .bind(&old_ids)
        .execute(&mut *tx)
        .await?;

    let (mut kept_ids, mut lost_ids, mut new_ids) = (Vec::new(), Vec::new(), Vec::new());
    for (n, piece) in pieces.iter().enumerate() {
        let ms = &members[piece.clone()];
        let first = &ms[0];
        let last = &ms[ms.len() - 1];
        let kept = carried[n].map(|o| &old[o]);
        let text = content(ms);
        let lost = lost_members(&shared[n], carried[n], |o| old[o].member_count)
            || kept.is_some_and(|o| lost_words(&o.content, &text, true));
        let grew = carried[n].is_some_and(|o| shared[n].get(&o).copied().unwrap_or(0) < ms.len());
        let retitle = lost || (grew && kept.is_some_and(|o| o.opened_at.is_none()));
        let yours = kept.is_some_and(|o| o.is_title_yours);
        let keep = |v: Option<&Option<String>>| if retitle { None } else { v.cloned().flatten() };
        let id = kept.map_or_else(|| mint(kind.id_prefix(), conversation_id), |o| o.id.clone());
        if kept.is_some() {
            kept_ids.push(id.clone());
            if lost {
                lost_ids.push(id.clone());
            }
        }
        let mut participants: Vec<String> = ms.iter().flat_map(|m| people.get(&m.id).into_iter().flatten().cloned()).collect();
        participants.sort();
        participants.dedup();
        let is_open = now - last.at < OPEN_FOR;
        let automated = kind == Kind::Email && is_automated(&mut tx, ms, written).await?;

        let (extra_cols, extra_vals) = match kind {
            Kind::Email => (", subject, is_automated", ", $19, $20"),
            _ => ("", ""),
        };
        let sql = format!(
            "INSERT INTO {table} \
               (id, conversation_id, started_at, ended_at, member_count, participant_ids, content, title, summary, \
                summary_model, summarized_at, is_open, closed_by, is_title_yours, opened_at, source_provider, \
                created_at, summary_tried_at, updated_at{extra_cols}) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, now(){extra_vals})"
        );
        let mut q = sqlx::query(&sql)
            .bind(&id)
            .bind(conversation_id)
            .bind(first.at)
            .bind(last.at)
            .bind(ms.len() as i32)
            .bind(&participants)
            .bind(&text)
            .bind(if yours { kept.and_then(|o| o.title.clone()) } else { keep(kept.map(|o| &o.title)) })
            .bind(keep(kept.map(|o| &o.summary)))
            .bind(keep(kept.map(|o| &o.summary_model)))
            .bind(if retitle { None } else { kept.and_then(|o| o.summarized_at) })
            .bind(is_open)
            .bind(if is_open { None } else { Some("quiet") })
            .bind(yours)
            .bind(kept.and_then(|o| o.opened_at))
            .bind(&first.provider)
            .bind(kept.map_or(now, |o| o.created_at))
            // A failed title call waits its day across a re-cut.
            .bind(if retitle { None } else { kept.and_then(|o| o.summary_tried_at) });
        if kind == Kind::Email {
            q = q.bind(ms.iter().find_map(|m| m.subject.clone())).bind(automated);
        }
        q.execute(&mut *tx).await?;

        if kind == Kind::AiChat {
            let olds = kept.and_then(|o| old_exchanges.get(&o.id)).map_or(&[][..], |v| v.as_slice());
            let ex_spans: Vec<_> = olds.iter().map(|e| (e.1, e.2)).collect();
            let ranges = exchanges(ms);
            let ex_times: Vec<DateTime<Utc>> = ms.iter().map(|m| m.at).collect();
            let ex_shared = overlaps(&ex_times, &ranges, &ex_spans);
            let ex_carried = carry(&ex_shared);
            for (k, r) in ranges.iter().enumerate() {
                let ex = &ms[r.clone()];
                let kept_ex = ex_carried[k].map(|o| &olds[o]);
                let lost_ex = retitle || lost_members(&ex_shared[k], ex_carried[k], |o| olds[o].3);
                sqlx::query(
                    "INSERT INTO data_session_exchange \
                       (id, session_record_type, session_id, ordinal, started_at, ended_at, member_count, heading, \
                        source_provider, created_at, updated_at) \
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, now())",
                )
                .bind(kept_ex.map_or_else(|| mint("exch", &id), |o| o.0.clone()))
                .bind(kind.record_type())
                .bind(&id)
                .bind(k as i32)
                .bind(ex[0].at)
                .bind(ex[ex.len() - 1].at)
                .bind(ex.len() as i32)
                .bind(if lost_ex { None } else { kept_ex.and_then(|o| o.4.clone()) })
                .bind(&first.provider)
                .bind(kept_ex.map_or(now, |o| o.5))
                .execute(&mut *tx)
                .await?;
            }
        }
        new_ids.push(id);
    }
    super::carry::settle(&mut tx, kind.record_type(), &old_ids, &kept_ids, &lost_ids, &new_ids, &shared).await?;
    tx.commit().await?;
    Ok(())
}

/// What a pass did.
#[derive(Debug, Default)]
pub struct PassOutcome {
    pub conversations: usize,
    pub failed: usize,
    /// The conversations that failed, for the next pass to try again.
    pub retry: Vec<super::Retry>,
}

/// Rebuild every conversation of `kind` with a member written or changed
/// after `since` (every conversation when `None`), every open one, which may
/// now close, every automated mail thread from someone you have written to
/// since ([`written_to_since`]), and the ones in `retry` that an earlier pass
/// failed. One that
/// fails is returned in [`PassOutcome::retry`] until it has failed
/// [`super::MAX_TRIES`] passes in a row.
pub async fn run_pass(pool: &PgPool, kind: Kind, since: Option<DateTime<Utc>>, retry: Vec<super::Retry>) -> Result<PassOutcome> {
    let member_table = kind.member_table();
    let mut targets: Vec<String> = sqlx::query_scalar(&format!(
        "SELECT DISTINCT conversation_id FROM {member_table} \
         WHERE conversation_id IS NOT NULL AND conversation_id <> '' \
           AND ($1::timestamptz IS NULL OR updated_at > $1)"
    ))
    .bind(since)
    .fetch_all(pool)
    .await?;
    if let (Kind::Email, Some(since)) = (kind, since) {
        targets.extend(written_to_since(pool, since).await?);
    }
    let open: Vec<String> =
        sqlx::query_scalar(&format!("SELECT conversation_id FROM {} WHERE is_open", kind.table())).fetch_all(pool).await?;
    targets.extend(open);
    let tries: HashMap<String, u32> = retry.iter().map(|r| (r.conversation.clone(), r.tries)).collect();
    targets.extend(retry.into_iter().map(|r| r.conversation));
    targets.sort();
    targets.dedup();

    let mut outcome = PassOutcome::default();
    let mut written = WrittenTo::default();
    for c in targets {
        match resessionize_with(pool, kind, &c, &mut written).await {
            Ok(()) => outcome.conversations += 1,
            Err(e) => {
                outcome.failed += 1;
                tracing::warn!(kind = kind.record_type(), conversation = %crate::ids::generate_id("conv", &[&c]), error = %e, "conversation not rebuilt");
                let tried = tries.get(&c).copied().unwrap_or(0);
                match super::Retry::again(c, None, tried) {
                    Some(r) => outcome.retry.push(r),
                    None => tracing::warn!(kind = kind.record_type(), "a conversation failed {} passes in a row; it is rebuilt when it changes", super::MAX_TRIES),
                }
            }
        }
    }
    Ok(outcome)
}

/// Where a background pass of `kind` resumes: the newest write to its
/// conversations, less a little, or from the start on a server with none.
pub async fn resume_from(pool: &PgPool, kind: Kind) -> Result<Option<DateTime<Utc>>> {
    let newest: Option<DateTime<Utc>> =
        sqlx::query_scalar(&format!("SELECT max(updated_at) FROM {}", kind.table())).fetch_one(pool).await?;
    Ok(newest.map(|t| t - SINCE_SLACK))
}

/// Rebuild the conversations of `kind` overlapping `from..=to`: what a
/// deletion of their members calls. One that fails does not stop the rest; it
/// is taken out of search and opened, so the next pass cuts it again.
pub async fn rebuild_span(pool: &PgPool, kind: Kind, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<()> {
    let conversations: Vec<String> = sqlx::query_scalar(&format!(
        "SELECT DISTINCT conversation_id FROM {} WHERE ended_at >= $1 AND started_at <= $2",
        kind.table()
    ))
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await?;
    let mut first_error = None;
    let mut written = WrittenTo::default();
    for c in conversations {
        if let Err(e) = resessionize_with(pool, kind, &c, &mut written).await {
            // Opened again and out of search, it is cut again by the next pass.
            let ids: Vec<String> = sqlx::query_scalar(&format!("SELECT id FROM {} WHERE conversation_id = $1", kind.table()))
                .bind(&c)
                .fetch_all(pool)
                .await?;
            super::carry::cut_again_later(pool, kind.table(), kind.record_type(), &ids).await?;
            first_error.get_or_insert(e);
        }
    }
    match first_error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_replies_and_signatures_are_split_off() {
        let (own, rest) = split_quoted("Friday works.\n\nOn Tue, Mar 3, 2026 at 9:00 AM Nick <nick@example.com> wrote:\n> Does Friday work?");
        assert_eq!(own, "Friday works.");
        assert!(rest.unwrap().starts_with("On Tue"));

        let (own, rest) = split_quoted("See the draft.\n-- \nDavid Okafor\nExample Co");
        assert_eq!((own.as_str(), rest.as_deref()), ("See the draft.", Some("-- \nDavid Okafor\nExample Co".trim())));

        let (own, _) = split_quoted("Sounds good\n\nFrom: Nick\nSent: Tuesday\nTo: you\nSubject: Plans");
        assert_eq!(own, "Sounds good");

        let (own, rest) = split_quoted("Just my words.");
        assert_eq!((own.as_str(), rest), ("Just my words.", None));
    }

    #[test]
    fn subjects_lose_their_reply_prefixes() {
        assert_eq!(clean_subject("Re: Fwd: RE: The lease"), "The lease");
        assert_eq!(clean_subject("Reunion plans"), "Reunion plans");
    }

    fn turn(id: &str, from_me: bool) -> Member {
        Member {
            id: id.into(),
            at: Utc::now(),
            from_me,
            who: if from_me { "You".into() } else { "Claude".into() },
            address: None,
            is_bulk: false,
            subject: None,
            text: "invented".into(),
            quoted: None,
            provider: "test".into(),
        }
    }

    #[test]
    fn a_question_and_its_answers_are_one_exchange() {
        let ms = [turn("a", true), turn("b", false), turn("c", false), turn("d", true), turn("e", true), turn("f", false)];
        assert_eq!(exchanges(&ms), vec![0..3, 3..6]);
        let opening = [turn("x", false), turn("y", true), turn("z", false)];
        assert_eq!(exchanges(&opening), vec![0..1, 1..3]);
    }

    async fn email(pool: &PgPool, id: &str, at: &str, direction: &str, from: &str, body: &str) {
        sqlx::query(
            "INSERT INTO data_communication_email \
               (id, message_id, conversation_id, subject, body, from_email, from_name, direction, occurred_at, \
                source_stream_id, source_table, source_provider) \
             VALUES ($1, $1, 'thread-1', 'Re: The lease', $2, $3, 'David Okafor', $4, $5::timestamptz, 'test:' || $1, 'test', 'gmail')",
        )
        .bind(id)
        .bind(body)
        .bind(from)
        .bind(direction)
        .bind(at)
        .execute(pool)
        .await
        .unwrap();
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_email_thread_is_one_conversation_and_keeps_its_id(pool: PgPool) {
        email(&pool, "e1", "2026-03-03T09:00:00Z", "received", "david@example.com", "Can you read clause 9?").await;
        email(&pool, "e2", "2026-03-03T10:00:00Z", "sent", "me@example.com", "Yes.\n\nOn Tue David wrote:\n> Can you read clause 9?").await;
        resessionize(&pool, Kind::Email, "thread-1").await.unwrap();
        let (id, subject, content, open): (String, Option<String>, String, bool) =
            sqlx::query_as("SELECT id, subject, content, is_open FROM data_email_session").fetch_one(&pool).await.unwrap();
        assert_eq!(subject.as_deref(), Some("The lease"));
        assert_eq!(content, "David Okafor: Can you read clause 9?\n\nYou: Yes.", "quoted text is left out");
        assert!(!open, "a thread quiet for a day is closed");

        email(&pool, "e3", "2026-03-20T10:00:00Z", "received", "david@example.com", "One more thing.").await;
        resessionize(&pool, Kind::Email, "thread-1").await.unwrap();
        let after: (String, i32) =
            sqlx::query_as("SELECT id, member_count FROM data_email_session").fetch_one(&pool).await.unwrap();
        assert_eq!(after, (id, 3), "a revived thread stays one conversation");

        sqlx::query("DELETE FROM data_communication_email").execute(&pool).await.unwrap();
        rebuild_span(&pool, Kind::Email, "2026-03-01T00:00:00Z".parse().unwrap(), "2026-03-31T00:00:00Z".parse().unwrap())
            .await
            .unwrap();
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM data_email_session").fetch_one(&pool).await.unwrap();
        assert_eq!(left, 0, "a thread with no emails left is removed");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn deleting_an_email_rebuilds_its_thread(pool: PgPool) {
        email(&pool, "e1", "2026-03-03T09:00:00Z", "received", "david@example.com", "Can you read clause 9?").await;
        email(&pool, "e2", "2026-03-03T10:00:00Z", "sent", "me@example.com", "Yes.").await;
        resessionize(&pool, Kind::Email, "thread-1").await.unwrap();
        sqlx::query("UPDATE data_email_session SET title = 'Invented title', summarized_at = now()").execute(&pool).await.unwrap();

        crate::api::deletions::delete_rows(&pool, "data_communication_email", &["e2".to_string()]).await.unwrap();
        let (count, title, content): (i32, Option<String>, String) =
            sqlx::query_as("SELECT member_count, title, content FROM data_email_session").fetch_one(&pool).await.unwrap();
        assert_eq!((count, title, content.as_str()), (1, None, "David Okafor: Can you read clause 9?"));
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_thread_only_automated_senders_wrote_is_marked(pool: PgPool) {
        email(&pool, "e1", "2026-03-03T09:00:00Z", "received", "noreply@shop.example.com", "Your order shipped.").await;
        resessionize(&pool, Kind::Email, "thread-1").await.unwrap();
        let automated: bool = sqlx::query_scalar("SELECT is_automated FROM data_email_session").fetch_one(&pool).await.unwrap();
        assert!(automated);
    }

    /// A newsletter from a person-shaped address is bulk mail when Gmail put
    /// it in a bulk tab, unless Gmail also called it Personal, you wrote in
    /// the thread, it is a forward, or you have written to its sender.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn mail_in_a_gmail_bulk_tab_is_automated(pool: PgPool) {
        #[derive(Default)]
        struct Case {
            subject: Option<&'static str>,
            reply: bool,
            written_to: bool,
        }
        let automated = |labels: &'static str, case: Case| {
            let pool = pool.clone();
            async move {
                sqlx::query("DELETE FROM data_email_session").execute(&pool).await.unwrap();
                sqlx::query("DELETE FROM data_communication_email").execute(&pool).await.unwrap();
                email(&pool, "e1", "2026-03-03T09:00:00Z", "received", "hello@shop.example.com", "Our winter sale starts now.").await;
                sqlx::query("UPDATE data_communication_email SET labels = $1::jsonb, subject = COALESCE($2, subject)")
                    .bind(labels)
                    .bind(case.subject)
                    .execute(&pool)
                    .await
                    .unwrap();
                if case.reply {
                    email(&pool, "e2", "2026-03-03T10:00:00Z", "sent", "me@example.com", "Please take me off this list.").await;
                }
                if case.written_to {
                    sqlx::query(
                        "INSERT INTO data_communication_email \
                           (id, message_id, conversation_id, subject, body, from_email, to_emails, direction, occurred_at, \
                            source_stream_id, source_table, source_provider) \
                         VALUES ('e3', 'e3', 'thread-2', 'A question', 'Do you ship overseas?', 'me@example.com', \
                                 '[\"Hello@Shop.example.com\"]', 'sent', '2026-02-01T09:00:00Z', 'test:e3', 'test', 'gmail')",
                    )
                    .execute(&pool)
                    .await
                    .unwrap();
                }
                resessionize(&pool, Kind::Email, "thread-1").await.unwrap();
                sqlx::query_scalar::<_, bool>("SELECT is_automated FROM data_email_session WHERE conversation_id = 'thread-1'")
                    .fetch_one(&pool)
                    .await
                    .unwrap()
            }
        };
        let plain = Case::default;
        assert!(automated(r#"["INBOX", "CATEGORY_PROMOTIONS"]"#, plain()).await, "a promotion");
        assert!(automated(r#"["CATEGORY_UPDATES", "UNREAD"]"#, plain()).await, "an update");
        assert!(!automated(r#"["CATEGORY_UPDATES", "CATEGORY_PERSONAL"]"#, plain()).await, "Gmail also called it personal");
        assert!(!automated(r#"["INBOX", "IMPORTANT"]"#, plain()).await, "no bulk tab");
        assert!(!automated(r#"["CATEGORY_PROMOTIONS"]"#, Case { reply: true, ..plain() }).await, "you wrote in the thread");
        assert!(
            !automated(r#"["CATEGORY_UPDATES"]"#, Case { subject: Some("Fwd: Your flight is confirmed"), ..plain() }).await,
            "a forward"
        );
        assert!(!automated(r#"["CATEGORY_UPDATES"]"#, Case { subject: Some("FW: Your order"), ..plain() }).await, "a forward");
        assert!(!automated(r#"["CATEGORY_UPDATES"]"#, Case { written_to: true, ..plain() }).await, "you have written to them");
    }

    /// Migration 0183 marks the stored threads the cut marks: bulk mail in
    /// any of Gmail's bulk tabs, and not a forward or mail from someone you
    /// have written to.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_bulk_mail_migration_marks_what_the_cut_marks(pool: PgPool) {
        let cases = [
            ("t-promo", "hello@shop.example.com", r#"["CATEGORY_PROMOTIONS"]"#, "Our winter sale", true),
            ("t-social", "hello@shop.example.com", r#"["CATEGORY_SOCIAL"]"#, "You have a new follower", true),
            ("t-forums", "hello@shop.example.com", r#"["CATEGORY_FORUMS"]"#, "This week in the forum", true),
            ("t-fwd", "maya@example.com", r#"["CATEGORY_UPDATES"]"#, "Re: Fwd: Your flight is confirmed", false),
            ("t-inbox", "maya@example.com", r#"["INBOX"]"#, "Lunch on Friday?", false),
            ("t-known", "orders@tiles.example.com", r#"["CATEGORY_UPDATES"]"#, "Your order has shipped", false),
        ];
        for (n, (conv, from, labels, subject, _)) in cases.iter().enumerate() {
            sqlx::query(
                "INSERT INTO data_communication_email \
                   (id, message_id, conversation_id, subject, body, from_email, direction, labels, occurred_at, \
                    source_stream_id, source_table, source_provider) \
                 VALUES ($1, $1, $2, $3, 'Invented words.', $4, 'received', $5::jsonb, '2026-03-03T09:00:00Z', \
                         'test:' || $1, 'test', 'gmail')",
            )
            .bind(format!("m{n}"))
            .bind(conv)
            .bind(subject)
            .bind(from)
            .bind(labels)
            .execute(&pool)
            .await
            .unwrap();
        }
        // You once asked the tile shop a question, in a thread of its own.
        sqlx::query(
            "INSERT INTO data_communication_email \
               (id, message_id, conversation_id, subject, body, from_email, cc_emails, direction, occurred_at, \
                source_stream_id, source_table, source_provider) \
             VALUES ('sent1', 'sent1', 't-asked', 'Grout colors', 'Which grays do you stock?', 'me@example.com', \
                     '[\"Orders@Tiles.example.com\"]', 'sent', '2026-02-01T09:00:00Z', 'test:sent1', 'test', 'gmail')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let marked = || async {
            sqlx::query_as::<_, (String, bool)>("SELECT conversation_id, is_automated FROM data_email_session ORDER BY 1")
                .fetch_all(&pool)
                .await
                .unwrap()
        };
        for (conv, ..) in &cases {
            resessionize(&pool, Kind::Email, conv).await.unwrap();
        }
        let cut = marked().await;
        for (conv, .., want) in &cases {
            assert!(cut.contains(&(conv.to_string(), *want)), "{conv} by the cut: {cut:?}");
        }

        sqlx::query("UPDATE data_email_session SET is_automated = false").execute(&pool).await.unwrap();
        sqlx::raw_sql(include_str!("../../migrations/0183_mark_bulk_mail_automated.sql")).execute(&pool).await.unwrap();
        assert_eq!(marked().await, cut);
    }

    /// A thread marked automated is cut again when you first write to its
    /// sender, or when your older mail to them syncs, and is then read like
    /// any other.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn writing_to_a_sender_unmarks_their_thread(pool: PgPool) {
        sqlx::query(
            "INSERT INTO data_communication_email \
               (id, message_id, conversation_id, subject, body, from_email, direction, labels, occurred_at, \
                source_stream_id, source_table, source_provider) \
             VALUES ('o1', 'o1', 't-order', 'Your order has shipped', 'Invented words.', 'orders@tiles.example.com', \
                     'received', '[\"CATEGORY_UPDATES\"]', '2026-03-03T09:00:00Z', 'test:o1', 'test', 'gmail')",
        )
        .execute(&pool)
        .await
        .unwrap();
        resessionize(&pool, Kind::Email, "t-order").await.unwrap();
        let automated = || async {
            sqlx::query_scalar::<_, bool>("SELECT is_automated FROM data_email_session WHERE conversation_id = 't-order'")
                .fetch_one(&pool)
                .await
                .unwrap()
        };
        assert!(automated().await);

        let since: DateTime<Utc> = sqlx::query_scalar("SELECT now()").fetch_one(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO data_communication_email \
               (id, message_id, conversation_id, subject, body, from_email, to_emails, direction, occurred_at, \
                source_stream_id, source_table, source_provider) \
             VALUES ('s1', 's1', 't-asked', 'Grout colors', 'Which grays do you stock?', 'me@example.com', \
                     '[\"orders@tiles.example.com\"]', 'sent', '2026-03-04T09:00:00Z', 'test:s1', 'test', 'gmail')",
        )
        .execute(&pool)
        .await
        .unwrap();
        run_pass(&pool, Kind::Email, Some(since), Vec::new()).await.unwrap();
        assert!(!automated().await);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_ai_chat_is_cut_into_question_and_answer_exchanges(pool: PgPool) {
        for (i, (role, at)) in [("user", "09:00"), ("assistant", "09:01"), ("user", "09:05"), ("assistant", "09:06")].iter().enumerate() {
            sqlx::query(
                "INSERT INTO data_content_conversation \
                   (id, conversation_id, message_id, role, content, provider, occurred_at, source_stream_id, source_table, source_provider) \
                 VALUES ($1, 'chat-1', $1, $2, 'An invented turn.', 'claude', $3::timestamptz, 'test:' || $1, 'test', 'claude')",
            )
            .bind(format!("c{i}"))
            .bind(role)
            .bind(format!("2026-03-03T{at}:00Z"))
            .execute(&pool)
            .await
            .unwrap();
        }
        resessionize(&pool, Kind::AiChat, "chat-1").await.unwrap();
        let content: String = sqlx::query_scalar("SELECT content FROM data_ai_chat_session").fetch_one(&pool).await.unwrap();
        assert!(content.starts_with("You: An invented turn.\n\nClaude: An invented turn."), "{content}");
        let exchanges: i64 = sqlx::query_scalar("SELECT count(*) FROM data_session_exchange WHERE session_record_type = 'ai_chat_session'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(exchanges, 2);
    }
}
