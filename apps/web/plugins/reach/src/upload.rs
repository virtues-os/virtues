//! Upload coordinator — drains the shared outbox to the box over iroh.
//!
//! Native collectors enqueue box-shaped records into the durable outbox
//! (`virtues_reach_client::outbox`, one row per record, deterministic id). This
//! reads due rows per stream, batches them into `{stream, records}`, POSTs to
//! the box's `ios_ingest` webhook over the warm iroh client, and **deletes rows
//! only after the box durably acks** (`{status:"success"}`). At-least-once +
//! idempotent: a crash between ack and delete re-sends the same ids and the box
//! dedups on `source_stream_id`.

use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use serde_json::json;
use virtues_reach_client::{outbox, PairedBox, VirtuesIrohClient};

/// Per-chunk bounds — a few thousand records / ~2 MB keeps each ingest fast
/// (server inserts in 500-row ON CONFLICT batches) and cheap to retry.
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_ROWS: usize = 1000;

/// Stop starting new chunks once this much wall-clock has elapsed, so a drain
/// triggered in a ~30 s background window never gets killed mid-flight.
const TIME_BUDGET: Duration = Duration::from_secs(22);

/// Drain all due streams to the box. Returns the number of records acked.
pub async fn drain(client: &VirtuesIrohClient, rec: &PairedBox) -> Result<usize> {
    let started = Instant::now();
    let mut total = 0usize;

    for stream in outbox::due_streams()? {
        if started.elapsed() >= TIME_BUDGET {
            break;
        }
        // Resolve the concrete action id for this stream's ingest action.
        let skill_key = outbox::skill_key_for(&stream)?.unwrap_or_else(|| "ios_ingest".into());
        let skill_id = rec
            .skill_ids
            .get(&skill_key)
            .or_else(|| rec.skill_ids.get("ios_ingest"))
            .or_else(|| rec.skill_ids.values().next())
            .ok_or_else(|| anyhow!("no ingest action id in pairing — re-pair to fix"))?
            .clone();

        // Drain this stream in chunks until dry or out of time.
        loop {
            if started.elapsed() >= TIME_BUDGET {
                break;
            }
            let batch = outbox::claim_batch(&stream, MAX_BYTES, MAX_ROWS)?;
            if batch.ids.is_empty() {
                break;
            }
            match post_batch(client, &skill_id, &stream, &batch.records).await {
                Ok(true) => {
                    outbox::ack(&batch.ids)?;
                    total += batch.ids.len();
                    crate::stats::note_contact();
                    crate::stats::bump(|s| {
                        s.records += batch.ids.len() as u64;
                        s.delivered.insert(stream.clone(), crate::stats::now_secs());
                    });
                }
                // The box answered but did not ingest durably (most often
                // "skipped": an earlier batch is still running) — release the
                // claim + back off. Reachable all the same.
                Ok(false) => {
                    outbox::nack(&batch.ids)?;
                    crate::stats::note_contact();
                    break;
                }
                // No answer — release the claim + back off.
                Err(_) => {
                    outbox::nack(&batch.ids)?;
                    crate::stats::note_unreachable();
                    break;
                }
            }
        }
    }
    crate::stats::bump(|s| {
        s.drains += 1;
        s.last_drain_at = Some(crate::stats::now_secs());
    });
    crate::widget::publish(true);
    Ok(total)
}

/// POST one batch; returns `true` only on a durable `{status:"success"}`.
async fn post_batch(
    client: &VirtuesIrohClient,
    skill_id: &str,
    stream: &str,
    records: &[serde_json::Value],
) -> Result<bool> {
    let body = json!({ "stream": stream, "records": records }).to_string();
    // What every collector is doing as of this request (`crate::stream_state`).
    let streams = crate::stream_state::header_value()
        .map(|v| format!("{}: {v}\r\n", crate::stream_state::HEADER))
        .unwrap_or_default();
    let raw = format!(
        "POST /webhook/{skill_id} HTTP/1.1\r\nHost: box\r\nContent-Type: application/json\r\n\
         {streams}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let resp = client.request(raw.as_bytes()).await?;
    let acked = body_acks(&resp);
    if acked {
        crate::stats::bump(|s| s.bytes += body.len() as u64);
    }
    Ok(acked)
}

/// The box returns `{"status":"success"}` on a durable ingest. Anything else
/// (skipped/running/error, or a reply that can't be read) is retryable —
/// leave the rows queued.
fn body_acks(resp: &[u8]) -> bool {
    virtues_reach_client::http::parse_response(resp)
        .ok()
        .and_then(|r| serde_json::from_slice::<serde_json::Value>(&r.body).ok())
        .is_some_and(|v| v.get("status").and_then(|s| s.as_str()) == Some("success"))
}

#[cfg(test)]
mod tests {
  use super::body_acks;

  #[test]
  fn only_a_success_status_acks() {
    assert!(body_acks(b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\n{\"status\":\"success\"}"));
    assert!(body_acks(
      b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n6\r\n{\"stat\r\ne\r\nus\":\"success\"}\r\n0\r\n\r\n"
    ));
    assert!(!body_acks(b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\n{\"status\":\"skipped\"}"));
    assert!(!body_acks(b"HTTP/1.1 500 Internal Server Error\r\n\r\n"));
    assert!(!body_acks(b"no head"));
  }
}
