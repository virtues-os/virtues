//! Notices from the box, fetched on the phone's own uploads.
//!
//! The box keeps one list of what is worth a notification
//! (`GET /api/inbox/notices`, `virtues-core/src/api/notices.rs`). The Mac app
//! asks for it every minute. The phone cannot keep a connection open in the
//! background, but while it records it already dials the box to upload, every
//! few minutes. So each upload that delivered records asks for the list on
//! the same connection, before the endpoint parks, and hands it to the Swift
//! side (`NoticePoster.swift`), which shows what it has not shown before. An
//! unreachable box costs no extra dial. When the app goes to the background, Swift asks once more on the
//! connection the app was using (`seed`), marked as seen in the foreground,
//! so what you read in the app does not buzz later.
//!
//! Nothing here runs until Swift registers a handler, so the Mac and Android
//! builds, which link this plugin too, never fetch.

use std::ffi::{c_char, CString};
use std::sync::Mutex;

use virtues_reach_client::VirtuesIrohClient;

/// Called with the list as JSON and whether the app is in the background.
/// Runs on a tokio worker; the handler copies the string and returns.
pub(crate) type Handler = extern "C" fn(*const c_char, i32);

static HANDLER: Mutex<Option<Handler>> = Mutex::new(None);

pub(crate) fn set_handler(handler: Option<Handler>) {
  if let Ok(mut g) = HANDLER.lock() {
    *g = handler;
  }
}

fn handler() -> Option<Handler> {
  HANDLER.lock().ok().and_then(|g| *g)
}

/// The request for the list. It says what each collector is doing, as every
/// upload does (`crate::stream_state`): this one also goes out as the app
/// leaves the foreground, which is the first word the server gets from a
/// recorder that opening the app just restarted.
fn request() -> Vec<u8> {
  let streams = crate::stream_state::header_value()
    .map(|v| format!("{}: {v}\r\n", crate::stream_state::HEADER))
    .unwrap_or_default();
  format!("GET /api/inbox/notices HTTP/1.1\r\nHost: virtues\r\n{streams}Connection: close\r\n\r\n").into_bytes()
}

/// Ask for the list on `client` and hand it over, with whether the app is in
/// the background. Bounded, so a slow box never holds the endpoint awake; a
/// failure only means no notices this time.
pub(crate) async fn hand_off(client: &VirtuesIrohClient, backgrounded: bool) {
  let Some(handler) = handler() else { return };
  let resp = match tokio::time::timeout(std::time::Duration::from_secs(8), client.request(&request())).await {
    Ok(Ok(resp)) => resp,
    Ok(Err(e)) => {
      tracing::debug!(error = %format!("{e:#}"), "notices fetch failed");
      return;
    }
    Err(_) => {
      tracing::debug!("notices fetch timed out");
      return;
    }
  };
  // A box older than the route answers 404, and then nothing is shown.
  let Ok((200, body)) = virtues_reach_client::http::split_response(&resp) else { return };
  let Ok(json) = CString::new(body) else { return };
  handler(json.as_ptr(), backgrounded as i32);
}

/// Ask on the warm client as the app leaves the foreground, and hand the list
/// over as seen. Never builds a client: with none warm there is nothing the
/// app was showing to mark.
pub(crate) async fn seed() {
  if handler().is_none() {
    return;
  }
  let Some(client) = crate::warm_client() else { return };
  hand_off(&client, false).await;
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_request_asks_for_the_notices_route() {
    let raw = request();
    let s = String::from_utf8_lossy(&raw);
    assert!(s.starts_with("GET /api/inbox/notices HTTP/1.1\r\n"));
    assert!(s.ends_with("\r\n\r\n"));
  }
}
