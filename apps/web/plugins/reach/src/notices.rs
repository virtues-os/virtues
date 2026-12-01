//! Notices from the box, fetched on the phone's own uploads.
//!
//! The box keeps one list of what is worth a notification
//! (`GET /api/inbox/notices`, `virtues-core/src/api/notices.rs`). The Mac app
//! asks for it every minute. The phone cannot keep a connection open in the
//! background, but while it records it already dials the box to upload, every
//! few minutes. So each upload that got a connection asks for the list on the
//! same connection, before the endpoint parks, and hands it to the Swift side
//! (`NoticePoster.swift`), which shows what it has not shown before. No dial
//! is ever made for notices alone.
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

const REQUEST: &[u8] = b"GET /api/inbox/notices HTTP/1.1\r\nHost: virtues\r\nConnection: close\r\n\r\n";

/// Ask for the list on `client` and hand it over. Bounded, so a slow box
/// never holds the endpoint awake; a failure only means no notices this time.
pub(crate) async fn hand_off(client: &VirtuesIrohClient) {
  let Some(handler) = handler() else { return };
  let resp = match tokio::time::timeout(std::time::Duration::from_secs(8), client.request(REQUEST)).await {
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
  let Ok((200, body)) = virtues_reach_client::handoff::split_response(&resp) else { return };
  let Ok(json) = CString::new(body) else { return };
  handler(json.as_ptr(), crate::app_backgrounded() as i32);
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn the_request_asks_for_the_notices_route() {
    let s = String::from_utf8_lossy(REQUEST);
    assert!(s.starts_with("GET /api/inbox/notices HTTP/1.1\r\n"));
    assert!(s.ends_with("\r\n\r\n"));
  }
}
