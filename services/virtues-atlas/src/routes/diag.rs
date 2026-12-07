//! Diagnostic beacons from Virtues boxes.
//!
//! Two endpoints, both unauthenticated. Box-side runs are best-effort and
//! never have a session to authenticate with — a crashed box can't read
//! its DB to fetch a credential. Instead we rate-limit per `box_id` (the
//! anonymous per-install hash sent in every payload) so a runaway box
//! can't drown the table. Everything is logged at the application level
//! for SRE follow-up; we never proxy this to anything else.
//!
//! No job deletes rows from `diag_events`; they stay until someone removes
//! them by hand. The header of `migrations/0006_diag_events.sql` says a daily
//! cron deletes them after 90 days, which is wrong. Don't edit that file to
//! fix it: `sqlx::migrate!` checksums applied migrations, and a changed file
//! stops atlas at startup. Update this paragraph when a deletion job exists.

use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, State},
    http::StatusCode,
    response::IntoResponse,
    routing::post,
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::AppState;

const MAX_BOX_ID_LEN: usize = 40;
/// Bytes of crash log kept per report. The server sends at most 50 filtered
/// lines, which fit well under this.
const MAX_TAIL_BYTES: usize = 16 * 1024;

/// Maximum events per `box_id` per hour. A healthy box will send ~0–1
/// install beacons and 0 crash beacons; this cap exists to keep a
/// pathological restart-loop from filling the table. 60/hr ≈ one per
/// minute, plenty of headroom while still bounded.
const RATE_LIMIT_PER_HOUR: i64 = 60;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/diag/install", post(install))
        .route("/diag/crash", post(crash))
}

#[derive(Debug, Deserialize)]
struct InstallBeacon {
    box_id: String,
    distro: Option<String>,
    version: Option<String>,
    arch: Option<String>,
    /// "ok" | "failed"
    outcome: Option<String>,
    /// Set when outcome == failed; one of the install.sh step names.
    failed_step: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CrashBeacon {
    box_id: String,
    version: Option<String>,
    service_result: Option<String>,
    exit_code: Option<String>,
    exit_status: Option<String>,
    /// Up to 50 log lines the server's filter kept (`error_log_excerpt` in
    /// `virtues-core/src/cli/report_crash.rs`). The name must match the one
    /// the server sends: serde drops a field this struct doesn't declare, so a
    /// mismatch stores every report without its log lines. Only
    /// [`stored_log`]'s cut of it is kept.
    journal_tail_filtered: Option<String>,
    ts: Option<String>,
}

async fn install(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(beacon): Json<InstallBeacon>,
) -> impl IntoResponse {
    if let Err(resp) = validate_box_id(&beacon.box_id) {
        return resp;
    }
    if let Err(resp) = check_rate_limit(&state, &beacon.box_id).await {
        return resp;
    }
    let payload = json!({
        "distro": beacon.distro,
        "version": beacon.version,
        "arch": beacon.arch,
        "outcome": beacon.outcome,
        "failed_step": beacon.failed_step,
    });
    insert(&state, &beacon.box_id, "install", payload, addr).await
}

async fn crash(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(beacon): Json<CrashBeacon>,
) -> impl IntoResponse {
    if let Err(resp) = validate_box_id(&beacon.box_id) {
        return resp;
    }
    if let Err(resp) = check_rate_limit(&state, &beacon.box_id).await {
        return resp;
    }
    let payload = json!({
        "version": beacon.version,
        "service_result": beacon.service_result,
        "exit_code": beacon.exit_code,
        "exit_status": beacon.exit_status,
        "journal_tail_filtered": beacon.journal_tail_filtered.as_deref().map(stored_log),
        "ts": beacon.ts,
    });
    insert(&state, &beacon.box_id, "crash", payload, addr).await
}

/// What atlas keeps of a crash log: where things failed, never what the
/// server was working on (`crash_cut`), and at most `MAX_TAIL_BYTES` of it.
///
/// Servers released before the cut moved into the server send whole lines:
/// every ERROR record with its message and fields, and every plain-text line.
/// Those can quote the owner's record, so atlas cuts every report itself
/// rather than trusting the sender to have done it.
fn stored_log(log: &str) -> String {
    keep_tail(&virtues_helpers::observe::crash_cut(log))
}

/// The end of a crash log, at most `MAX_TAIL_BYTES`. The end is where the
/// crash happened, so a long log loses its start. The cut moves forward to a
/// character boundary, since slicing inside a UTF-8 character panics.
fn keep_tail(t: &str) -> String {
    if t.len() <= MAX_TAIL_BYTES {
        return t.to_string();
    }
    let mut cut = t.len() - MAX_TAIL_BYTES;
    while !t.is_char_boundary(cut) {
        cut += 1;
    }
    format!("[…{cut} bytes truncated…]\n{}", &t[cut..])
}

async fn insert(
    state: &AppState,
    box_id: &str,
    event_type: &'static str,
    payload: Value,
    addr: SocketAddr,
) -> axum::response::Response {
    let res = sqlx::query(
        "INSERT INTO diag_events (box_id, event_type, payload, src_ip) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(box_id)
    .bind(event_type)
    .bind(&payload)
    .bind(addr.ip().to_string())
    .execute(&state.pool)
    .await;
    match res {
        Ok(_) => (StatusCode::ACCEPTED, Json(json!({ "ok": true }))).into_response(),
        Err(e) => {
            tracing::warn!(error = %e, %event_type, %box_id, "diag insert failed");
            // Don't surface internal-error detail to the caller — the box
            // doesn't care and there's nothing it can do.
            (
                StatusCode::ACCEPTED,
                Json(json!({ "ok": true, "stored": false })),
            )
                .into_response()
        }
    }
}

fn validate_box_id(box_id: &str) -> Result<(), axum::response::Response> {
    if box_id.is_empty() || box_id.len() > MAX_BOX_ID_LEN {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_box_id" })),
        )
            .into_response());
    }
    // box_id is either `i:<hex>` (install) or `h:<hex>` (host fallback)
    // — any other shape is a client we don't recognize.
    if !(box_id.starts_with("i:") || box_id.starts_with("h:")) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_box_id_prefix" })),
        )
            .into_response());
    }
    Ok(())
}

async fn check_rate_limit(state: &AppState, box_id: &str) -> Result<(), axum::response::Response> {
    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT COUNT(*) FROM diag_events \
         WHERE box_id = $1 AND received_at > now() - interval '1 hour'",
    )
    .bind(box_id)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();
    let n = row.map(|(n,)| n).unwrap_or(0);
    if n >= RATE_LIMIT_PER_HOUR {
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "error": "rate_limited" })),
        )
            .into_response());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_servers_crash_payload_keeps_its_log_lines() {
        // The keys `report` in virtues-core/src/cli/report_crash.rs sends.
        let sent = json!({
            "box_id": "h:0123456789abcdef",
            "version": "v0.1.5",
            "service_result": "signal",
            "exit_code": "killed",
            "exit_status": "SEGV",
            "journal_tail_filtered": "thread 'main' panicked at src/main.rs:1:1",
            "ts": "2026-12-07T00:00:00Z",
        });
        let beacon: CrashBeacon = serde_json::from_value(sent).unwrap();
        assert_eq!(
            beacon.journal_tail_filtered.as_deref(),
            Some("thread 'main' panicked at src/main.rs:1:1")
        );
    }

    #[test]
    fn a_report_from_an_older_server_is_stored_without_the_owners_record() {
        // What a server released before the cut sends: whole ERROR records
        // and every plain-text line, including a panic's message.
        let sent = json!({
            "box_id": "h:0123456789abcdef",
            "version": "v0.1.1",
            "service_result": "signal",
            "exit_code": "killed",
            "exit_status": "ABRT",
            "journal_tail_filtered": concat!(
                r#"{"timestamp":"2026-12-07T10:00:00Z","level":"ERROR","message":"could not parse any events","response":"Lunch with David Okafor","target":"virtues::api::day_summary"}"#, "\n",
                r#"{"timestamp":"2026-12-07T10:00:01Z","level":"ERROR","message":"upload failed","device":"Nick's iPhone"}"#, "\n",
                "thread 'main' panicked at src/api/events.rs:88:9:\n",
                "no row for Nick\n",
            ),
            "ts": "2026-12-07T10:00:02Z",
        });
        let beacon: CrashBeacon = serde_json::from_value(sent).unwrap();
        let stored = stored_log(beacon.journal_tail_filtered.as_deref().unwrap());
        assert_eq!(
            stored,
            concat!(
                r#"{"level":"ERROR","target":"virtues::api::day_summary","timestamp":"2026-12-07T10:00:00Z"}"#, "\n",
                r#"{"level":"ERROR","timestamp":"2026-12-07T10:00:01Z"}"#, "\n",
                "thread 'main' panicked at src/api/events.rs:88:9",
            )
        );
        for content in ["David", "Nick", "could not parse", "upload failed"] {
            assert!(!stored.contains(content), "{content:?} stored: {stored}");
        }
    }

    #[test]
    fn a_short_log_is_kept_whole() {
        assert_eq!(keep_tail("one\ntwo"), "one\ntwo");
    }

    #[test]
    fn a_long_log_keeps_its_end() {
        let log = format!("{}the crash", "x".repeat(MAX_TAIL_BYTES));
        let kept = keep_tail(&log);
        assert!(kept.ends_with("the crash"));
        assert!(kept.starts_with("[…9 bytes truncated…]\n"));
    }

    #[test]
    fn a_cut_inside_a_character_moves_to_the_next_one() {
        // "é" is two bytes, so the first cut lands inside one.
        let log = format!("aé{}", "x".repeat(MAX_TAIL_BYTES - 1));
        let kept = keep_tail(&log);
        assert!(kept.starts_with("[…3 bytes truncated…]\n"));
        assert!(kept.ends_with(&"x".repeat(MAX_TAIL_BYTES - 1)));
    }
}
