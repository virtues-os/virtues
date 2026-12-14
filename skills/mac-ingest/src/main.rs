//! Mac activity ingest.
//!
//! Webhook-driven, per-credential. The Mac client posts a single batch payload
//! containing app events, browser history, and iMessages. This binary
//! dispatches each kind to the appropriate transform.

mod attachments;
mod sessionize;
mod transform;

use anyhow::Result;
use serde_json::Value;
use virtues::storage::lake::{self, Envelope};
use virtues_helpers::{connect_from_env, output_with_records, read_input};

const PROVIDER: &str = "mac";
const STREAM_KEYS: [&str; 6] = [
    "app_events",
    "browser_history",
    "imessages",
    "bookmarks",
    "imessage_attachments",
    "imessage_deletions",
];

#[tokio::main]
async fn main() -> Result<()> {
    virtues_skills::init_tracing();

    let input = read_input()?;
    let pool = connect_from_env("virtues-action-mac_ingest").await?;

    let payload = input
        .payload
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("mac_ingest requires a payload"))?;

    let app_events: Vec<Value> = payload
        .get("app_events")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let browser: Vec<Value> = payload
        .get("browser_history")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let imessages: Vec<Value> = payload
        .get("imessages")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    // Per-browser FULL snapshots, present only when a bookmark file changed
    // (see transform::write_bookmarks for the shape and reconcile semantics).
    let bookmarks: Vec<Value> = payload
        .get("bookmarks")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    // Land the raw records BEFORE transforming them. If a transform below is
    // wrong we still fail loudly (500 → the device retries), but the bytes are
    // already durable — so fixing it is a `virtues replay`, not a re-collection
    // we cannot perform (a webhook push has no upstream to re-fetch from).
    //
    // One object per stream, not one per envelope: each key is independently
    // optional above, so `{"imessages": [...]}` on its own is a complete, valid,
    // replayable payload.
    // Attachment bytes and source deletions ride their own posts, after the
    // messages they refer to (see attachments.rs).
    let attachment_recs: Vec<Value> = payload
        .get("imessage_attachments")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let deletions: Vec<Value> = payload
        .get("imessage_deletions")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let storage = lake::storage_from_env()?;
    // Bytes FIRST, the microphone arm's order: the base64 leaves each record
    // for a media object before the record is archived, so the lake never
    // holds a second copy of the picture.
    let (attachment_recs, attachments_dropped) =
        attachments::externalize(&pool, &storage, &attachment_recs).await?;
    let residual = residual_envelope(payload);
    for (key, records) in [
        ("app_events", &app_events),
        ("browser_history", &browser),
        ("imessages", &imessages),
        ("bookmarks", &bookmarks),
        ("imessage_attachments", &attachment_recs),
        ("imessage_deletions", &deletions),
    ] {
        lake::archive(
            &pool,
            &storage,
            PROVIDER,
            PROVIDER,
            Envelope::MacKey(key),
            records,
            residual.clone(),
        )
        .await?;
    }

    // Sessions are held OPEN across batches, so the sessionizer must know whose
    // machine this is: two Macs would otherwise close each other's sessions.
    // The id comes from the device the server authenticated, never from the
    // body: a body that names another Mac must not close that Mac's sessions,
    // tombstone its bookmarks or overwrite its permissions.
    let authenticated = authenticated_device_id(&pool).await?;
    if let (Some(auth), Some(claimed)) = (
        authenticated.as_deref(),
        payload.get("device_id").and_then(|v| v.as_str()),
    ) {
        if auth != claimed {
            tracing::warn!(
                authenticated = auth,
                claimed,
                "mac_ingest: the payload names a different device; using the authenticated one"
            );
        }
    }
    let device_id = authenticated.as_deref().unwrap_or(UNANCHORED_DEVICE);

    // Postgres text and jsonb cannot store U+0000. The lake above keeps the
    // records as sent; what reaches the tables has it removed.
    let app_events: Vec<Value> = app_events.iter().map(transform::without_nul).collect();
    let bookmarks: Vec<Value> = bookmarks.iter().map(transform::without_nul).collect();

    let app_written = sessionize::ingest(&pool, device_id, &app_events).await?;
    let browser_written = transform::write_browser_history(&pool, &browser).await?;
    let imessage_written = transform::write_imessages(&pool, &imessages).await?;
    let (bm_written, bm_tombstoned) =
        transform::write_bookmarks(&pool, device_id, &bookmarks).await?;
    let attachments_linked = attachments::link(&pool, &attachment_recs).await?;
    let (messages_deleted, blobs_removed) = virtues::storage::message_media::purge_deleted_messages(
        &pool,
        &storage,
        &attachments::deleted_guids(&deletions),
    )
    .await?;

    // A batch with zero messages because the Mac has none, and one with zero
    // because macOS is denying the collector `chat.db`, are identical on the
    // wire. The collector now says which, so refuse to report a clean run when
    // a source is actually shut off: state it in the summary (the run history
    // is where someone looks) and warn in the log.
    // Park the collector's self-report on the device row so the UI can show it.
    // `device_info` already carries the client's build identity the same way;
    // permissions belong beside it, as a property of the device rather than of
    // any one run — a run scrolls out of history, a revoked permission persists.
    // Only for an authenticated device: with none, there is no device row this
    // run may write to.
    if let (Some(device_id), Some(health)) = (
        authenticated.as_deref(),
        payload.get("collector_health").filter(|h| h.is_object()),
    ) {
        if let Err(e) = record_device_permissions(&pool, device_id, health).await {
            // Never fail an ingest over telemetry — the records matter more.
            tracing::warn!(device_id, error = %e, "could not record collector permissions");
        }
    }

    let denied = denied_capabilities(payload);
    let mut summary = format!(
        "apps: {app_written} sessions, browser: {browser_written} visits, imessages: {imessage_written}"
    );
    // Bookmarks are absent from most batches (snapshots ship only on change),
    // so only report when the batch actually carried some.
    if !bookmarks.is_empty() {
        summary.push_str(&format!(
            ", bookmarks: {bm_written} upserted / {bm_tombstoned} tombstoned"
        ));
    }
    if !attachment_recs.is_empty() {
        summary.push_str(&format!(
            ", attachments: {attachments_linked} stored / {attachments_dropped} not kept"
        ));
    }
    if !deletions.is_empty() {
        summary.push_str(&format!(
            ", deleted at source: {messages_deleted} messages / {blobs_removed} attachments removed"
        ));
    }
    let summary = if denied.is_empty() {
        summary
    } else {
        tracing::warn!(
            device_id,
            denied = %denied.join(", "),
            "mac collector is missing permissions — affected streams cannot be read \
             and will look merely idle until this is granted"
        );
        format!(
            "{summary} — DENIED: {} (grant on the Mac)",
            denied.join(", ")
        )
    };
    // Every row this batch wrote or removed. A skill named `after mac-ingest`
    // starts only when this is above zero, which is how entity resolution
    // hears that new messages arrived.
    let records = [
        app_written as i64,
        browser_written as i64,
        imessage_written as i64,
        bm_written as i64,
        bm_tombstoned as i64,
        attachments_linked as i64,
        messages_deleted as i64,
    ]
    .iter()
    .sum();
    output_with_records(&summary, &input.config, records)
}

/// The device id sessions and bookmarks are filed under when this run has no
/// authenticated device: a run started on the server itself, or a skill with
/// no device anchor.
const UNANCHORED_DEVICE: &str = "mac";

/// The device this run is for, as the server authenticated it.
///
/// The webhook lets a proven device drive only the skills anchored to it
/// (`app_skills.device_id`), and every paired Mac gets its own `mac_ingest`
/// anchored to its device. So the run's skill's anchor is the authenticated
/// device. The runner names the run in `VIRTUES_SKILL_RUN_ID`.
///
/// `None` when there is no run id (the binary run by hand) or the skill has
/// no anchor.
async fn authenticated_device_id(pool: &sqlx::PgPool) -> Result<Option<String>> {
    let Some(run_id) = std::env::var("VIRTUES_SKILL_RUN_ID").ok().filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    device_for_run(pool, &run_id).await
}

async fn device_for_run(pool: &sqlx::PgPool, run_id: &str) -> Result<Option<String>> {
    // `fetch_optional` then flatten: no row (an unknown run) and a NULL anchor
    // both mean there is no authenticated device.
    let anchor: Option<Option<String>> = sqlx::query_scalar(
        "SELECT a.device_id FROM app_skill_runs r
           JOIN app_skills a ON a.id = r.skill_id
          WHERE r.id = $1",
    )
    .bind(run_id)
    .fetch_optional(pool)
    .await?;
    Ok(anchor.flatten())
}

/// Store the collector's self-reported permissions on its device row, beside
/// the build identity that already lives in `device_info`, and say so in the
/// log when they CHANGE.
///
/// The row is the current state, which is the right thing for the UI to read
/// and the wrong thing to learn from: it cannot tell you when a grant was
/// lost, and the existing warning fires on every single ingest for as long as
/// a permission is missing — so a permission that has been off for a month and
/// one that broke five minutes ago produce identical, equally ignorable
/// output. The moment of the change is the only part worth an alarm, and it
/// was the one part nothing recorded.
///
/// So: read what we had, write what we got, and log only the difference.
async fn record_device_permissions(
    pool: &sqlx::PgPool,
    device_id: &str,
    health: &Value,
) -> anyhow::Result<()> {
    let previous: Option<(Option<Value>,)> =
        sqlx::query_as("SELECT device_info -> 'permissions' FROM app_device WHERE id = $1")
            .bind(device_id)
            .fetch_optional(pool)
            .await?;
    let previous = previous.and_then(|(p,)| p);

    sqlx::query(
        "UPDATE app_device
            SET device_info = jsonb_set(
                COALESCE(device_info, '{}'::jsonb), '{permissions}', $2::jsonb, true)
          WHERE id = $1",
    )
    .bind(device_id)
    .bind(health)
    .execute(pool)
    .await?;

    // Only ever compare against something we actually stored. A device seen
    // for the first time has no previous state, and announcing "full disk
    // access granted" for a collector that has always had it would be a
    // fabricated event — the class of thing that teaches people to distrust
    // an alarm.
    if let Some(prev) = previous {
        // The WIRE keys, which are snake_case — not the Swift property names
        // (`fullDiskAccess`), which are camelCase. `collectorHealthPayload()`
        // in Uploader.swift builds the dictionary by hand, so the two differ,
        // and a mismatch here would silently compare None to None forever:
        // no panic, no error, just an alarm that never fires.
        for grant in [
            "full_disk_access",
            "safari_library",
            "accessibility",
            "system_audio",
            "microphone",
        ] {
            let was = prev.get(grant).and_then(Value::as_bool);
            let now = health.get(grant).and_then(Value::as_bool);
            match (was, now) {
                (Some(true), Some(false)) => tracing::warn!(
                    kind = "collector.permission.lost",
                    source = %format!("device:{device_id}"),
                    grant,
                    "the Mac collector lost a permission — the streams behind it \
                     will now look merely idle"
                ),
                (Some(false), Some(true)) => tracing::info!(
                    kind = "collector.permission.granted",
                    source = %format!("device:{device_id}"),
                    grant,
                    "the Mac collector regained a permission"
                ),
                // Unchanged, or a collector too old to report this grant at
                // all. Absence is not a denial, and must not read as one.
                _ => {}
            }
        }
    }
    Ok(())
}

/// Capabilities the Mac collector reports it does NOT currently have.
///
/// Absent for collectors older than the health field — which is not the same as
/// "everything is fine", so it maps to "nothing reported" rather than a
/// fabricated all-clear.
fn denied_capabilities(payload: &Value) -> Vec<String> {
    payload
        .get("collector_health")
        .and_then(|h| h.get("denied"))
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Every top-level key of the body that no transform reads — `device_id`, a
/// client's `sent_at`, whatever the collector adds next. Preserved on the lake
/// object because this is exactly the class of field that gets silently dropped
/// today and is unrecoverable once the payload is gone.
fn residual_envelope(payload: &Value) -> Value {
    let Some(obj) = payload.as_object() else {
        return Value::Object(Default::default());
    };
    let residual: serde_json::Map<String, Value> = obj
        .iter()
        .filter(|(k, _)| !STREAM_KEYS.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    Value::Object(residual)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test(migrator = "virtues::database::EMBEDDED_MIGRATIONS")]
    async fn the_device_is_the_runs_skill_anchor(pool: sqlx::PgPool) {
        sqlx::query(
            "INSERT INTO app_device (id, user_id, kind, label)
             VALUES ('dev_mac_a', '00000000-0000-0000-0000-000000000001', 'sensor', 'Mac')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO app_skills (id, name, device_id) VALUES
                ('mac-ingest.dev_mac_a', 'mac_ingest', 'dev_mac_a'),
                ('mac-ingest', 'mac_ingest', NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO app_skill_runs (id, skill_id, trigger) VALUES
                ('run_a', 'mac-ingest.dev_mac_a', 'webhook'),
                ('run_free', 'mac-ingest', 'webhook')",
        )
        .execute(&pool)
        .await
        .unwrap();

        assert_eq!(
            device_for_run(&pool, "run_a").await.unwrap().as_deref(),
            Some("dev_mac_a")
        );
        assert_eq!(device_for_run(&pool, "run_free").await.unwrap(), None);
        assert_eq!(device_for_run(&pool, "run_unknown").await.unwrap(), None);
    }
}
