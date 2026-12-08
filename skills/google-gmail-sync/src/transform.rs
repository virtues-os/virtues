//! Gmail messages → `data_communication_email` transform.
//!
//! Adapted from `core/src/sources/google/gmail/transform.rs`. The fetch path
//! is in `main.rs` (list message ids → batch fetch full messages); this
//! module just shapes a fully-fetched message into the email row.

use anyhow::Result;
use base64::Engine;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;
use virtues_helpers::dedup::{build_batch_insert_query, BATCH_SIZE};

#[allow(clippy::type_complexity)]
type EmailRow = (
    String,                 // id
    String,                 // message_id
    Option<String>,         // conversation_id
    Option<String>,         // subject
    Option<String>,         // body
    Option<String>,         // body_preview
    String,                 // from_email
    Option<String>,         // from_name
    Value,                  // to_emails (JSONB)
    Value,                  // to_names (JSONB)
    Value,                  // cc_emails (JSONB)
    Value,                  // bcc_emails (JSONB)
    String,                 // direction
    bool,                   // is_read
    bool,                   // is_starred
    bool,                   // has_attachments
    Value,                  // labels (JSONB)
    DateTime<Utc>,          // timestamp
    String,                 // source_stream_id
    Value,                  // metadata
);

pub async fn write_messages(
    db: &PgPool,
    user_email: &str,
    messages: &[Value],
) -> Result<usize> {
    let mut pending: Vec<EmailRow> = Vec::new();
    let mut written = 0;

    for msg in messages {
        let Some(row) = shape_one(msg, user_email) else {
            continue;
        };
        pending.push(row);
        if pending.len() >= BATCH_SIZE {
            written += flush(db, &pending).await?;
            pending.clear();
        }
    }
    if !pending.is_empty() {
        written += flush(db, &pending).await?;
    }
    Ok(written)
}

fn shape_one(msg: &Value, user_email: &str) -> Option<EmailRow> {
    let gid = msg.get("id").and_then(|v| v.as_str())?;
    let conversation_id = msg.get("threadId").and_then(|v| v.as_str()).map(String::from);

    let payload = msg.get("payload")?;
    let headers = payload
        .get("headers")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let header = |name: &str| -> Option<String> {
        headers.iter().find_map(|h| {
            if h.get("name").and_then(|v| v.as_str()).map(|s| s.eq_ignore_ascii_case(name))
                == Some(true)
            {
                h.get("value").and_then(|v| v.as_str()).map(String::from)
            } else {
                None
            }
        })
    };

    let subject = header("Subject");
    let from_raw = header("From").unwrap_or_default();
    let to_raw = header("To").unwrap_or_default();
    let cc_raw = header("Cc").unwrap_or_default();
    let bcc_raw = header("Bcc").unwrap_or_default();

    let (from_email, from_name) = parse_address(&from_raw);
    let (to_emails, to_names) = parse_address_list(&to_raw);
    let (cc_emails, _) = parse_address_list(&cc_raw);
    let (bcc_emails, _) = parse_address_list(&bcc_raw);

    let direction = if from_email.eq_ignore_ascii_case(user_email) {
        "sent"
    } else {
        "received"
    };

    let label_ids: Vec<String> = msg
        .get("labelIds")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let is_read = !label_ids.iter().any(|l| l == "UNREAD");
    let is_starred = label_ids.iter().any(|l| l == "STARRED");

    let body = extract_body(payload);
    let body_preview = msg
        .get("snippet")
        .and_then(|v| v.as_str())
        .map(String::from);

    let has_attachments = has_attachments(payload);

    let timestamp = msg
        .get("internalDate")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<i64>().ok())
        .and_then(|ms| chrono::DateTime::<Utc>::from_timestamp_millis(ms))
        .unwrap_or_else(Utc::now);

    let metadata = serde_json::json!({
        "gmail_id": gid,
        "conversation_id": conversation_id,
        "label_ids": label_ids,
        "size_estimate": msg.get("sizeEstimate"),
    });

    let id = Uuid::new_v5(
        &Uuid::NAMESPACE_OID,
        format!("google:gmail:{gid}").as_bytes(),
    )
    .to_string();

    Some((
        id,
        gid.to_string(),
        conversation_id,
        subject,
        body,
        body_preview,
        from_email,
        from_name,
        serde_json::json!(to_emails),
        serde_json::json!(to_names),
        serde_json::json!(cc_emails),
        serde_json::json!(bcc_emails),
        direction.to_string(),
        is_read,
        is_starred,
        has_attachments,
        serde_json::json!(label_ids),
        timestamp,
        gid.to_string(),
        metadata,
    ))
}

fn parse_address(raw: &str) -> (String, Option<String>) {
    // Patterns: `"Name" <email@x>`, `Name <email@x>`, or just `email@x`.
    let raw = raw.trim();
    if let (Some(lt), Some(gt)) = (raw.find('<'), raw.rfind('>')) {
        if gt > lt {
            let email = raw[lt + 1..gt].trim().to_string();
            let name = raw[..lt].trim().trim_matches('"').trim();
            let name = if name.is_empty() { None } else { Some(name.to_string()) };
            return (email, name);
        }
    }
    (raw.to_string(), None)
}

fn parse_address_list(raw: &str) -> (Vec<String>, Vec<Option<String>>) {
    let mut emails = Vec::new();
    let mut names = Vec::new();
    for part in raw.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let (e, n) = parse_address(p);
        emails.push(e);
        names.push(n);
    }
    (emails, names)
}

fn extract_body(payload: &Value) -> Option<String> {
    if let Some(b) = payload
        .get("body")
        .and_then(|b| b.get("data"))
        .and_then(|v| v.as_str())
    {
        return decode_b64url(b);
    }
    if let Some(parts) = payload.get("parts").and_then(|v| v.as_array()) {
        for p in parts {
            let mime = p.get("mimeType").and_then(|v| v.as_str()).unwrap_or("");
            if mime == "text/plain" {
                if let Some(d) = p.get("body").and_then(|b| b.get("data")).and_then(|v| v.as_str()) {
                    if let Some(decoded) = decode_b64url(d) {
                        return Some(decoded);
                    }
                }
            }
        }
        // Recurse one level for multipart/alternative.
        for p in parts {
            if let Some(b) = extract_body(p) {
                return Some(b);
            }
        }
    }
    None
}

fn decode_b64url(input: &str) -> Option<String> {
    base64::engine::general_purpose::URL_SAFE
        .decode(input)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
}

fn has_attachments(payload: &Value) -> bool {
    if payload
        .get("filename")
        .and_then(|v| v.as_str())
        .map(|s| !s.is_empty())
        .unwrap_or(false)
    {
        return true;
    }
    if let Some(parts) = payload.get("parts").and_then(|v| v.as_array()) {
        for p in parts {
            if has_attachments(p) {
                return true;
            }
        }
    }
    false
}

async fn flush(db: &PgPool, records: &[EmailRow]) -> Result<usize> {
    if records.is_empty() {
        return Ok(0);
    }
    let sql = build_batch_insert_query(
        "data_communication_email",
        &[
            "id",
            "message_id",
            "conversation_id",
            "subject",
            "body",
            "body_preview",
            "from_email",
            "from_name",
            "to_emails",
            "to_names",
            "cc_emails",
            "bcc_emails",
            "direction",
            "is_read",
            "is_starred",
            "has_attachments",
            "labels",
            "occurred_at",
            "source_stream_id",
            "source_table",
            "source_provider",
            "metadata",
        ],
        "source_stream_id",
        records.len(),
    );

    let mut q = sqlx::query(&sql);
    for r in records {
        q = q
            .bind(&r.0)
            .bind(&r.1)
            .bind(&r.2)
            .bind(&r.3)
            .bind(&r.4)
            .bind(&r.5)
            .bind(&r.6)
            .bind(&r.7)
            .bind(&r.8)
            .bind(&r.9)
            .bind(&r.10)
            .bind(&r.11)
            .bind(&r.12)
            .bind(r.13)
            .bind(r.14)
            .bind(r.15)
            .bind(&r.16)
            .bind(r.17)
            .bind(&r.18)
            .bind("google_gmail")
            .bind("google")
            .bind(&r.19);
    }
    let result = q.execute(db).await?;
    Ok(result.rows_affected() as usize)
}

/// Which of these Gmail ids already have a row. The backfill lists ids a page
/// at a time and fetches only the rest, so walking back over mail the sync
/// already holds costs one list call per hundred messages, not a fetch each.
pub async fn stored(db: &PgPool, gmail_ids: &[String]) -> Result<std::collections::HashSet<String>> {
    if gmail_ids.is_empty() {
        return Ok(Default::default());
    }
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT source_stream_id FROM data_communication_email \
         WHERE source_stream_id = ANY($1) AND source_table = 'google_gmail'",
    )
    .bind(gmail_ids)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Bring a stored message's labels up to date after Gmail reports a change.
/// `labels` is the message's full label set after the change. Returns 0 when
/// the message was never stored here (older than the first sync, or a draft).
pub async fn update_labels(db: &PgPool, gmail_id: &str, labels: &[String]) -> Result<u64> {
    let is_read = !labels.iter().any(|l| l == "UNREAD");
    let is_starred = labels.iter().any(|l| l == "STARRED");
    let res = sqlx::query(
        "UPDATE data_communication_email \
         SET labels = $2, is_read = $3, is_starred = $4, \
             metadata = jsonb_set(metadata, '{label_ids}', $2) \
         WHERE source_stream_id = $1 AND source_table = 'google_gmail' \
           AND (labels IS DISTINCT FROM $2 OR is_read IS DISTINCT FROM $3 OR is_starred IS DISTINCT FROM $4)",
    )
    .bind(gmail_id)
    .bind(serde_json::json!(labels))
    .bind(is_read)
    .bind(is_starred)
    .execute(db)
    .await?;
    Ok(res.rows_affected())
}

/// Mark messages Gmail deleted. The row stays: it is history, and
/// `deleted_at_source` is how the rest of the system reads "gone from Gmail".
pub async fn mark_deleted(db: &PgPool, gmail_ids: &[String]) -> Result<u64> {
    let res = sqlx::query(
        "UPDATE data_communication_email SET deleted_at_source = now() \
         WHERE source_stream_id = ANY($1) AND source_table = 'google_gmail' \
           AND deleted_at_source IS NULL",
    )
    .bind(gmail_ids)
    .execute(db)
    .await?;
    Ok(res.rows_affected())
}
