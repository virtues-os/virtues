//! What each collector says it is doing, sent with every upload.
//!
//! The server can count what arrives, but an empty hour looks the same
//! whether a stream is off, resting, or broken. So each collector registers a
//! function that writes its stream's state as one short word, and every
//! upload and every request for the notice list carries all of them in the
//! `X-Virtues-Streams` header (`virtues-core/src/api/attention/streams.rs`
//! reads it).
//!
//! The functions are asked just before each request, so the server reads the
//! state as of that request. A collector that reported only its changes
//! would leave the last one standing after a restart that failed.
//!
//! A stream with rows still on the phone (being sent, due, or waiting to be
//! sent again) is marked `waiting`: `microphone=recording waiting`. Rows that
//! have not arrived then mean nothing to the server, and it judges a stream
//! only from a request that left the mark off.
//!
//! Most streams say `on` or `off`. The microphone says more
//! (`AudioRecorder.streamState` in the audio plugin lists its words).
//!
//! Nothing is sent until a collector registers, so the Mac and Android
//! builds, which link this plugin too, send no header.

use std::collections::BTreeMap;
use std::ffi::{c_char, CStr};
use std::sync::Mutex;

/// Writes the stream's state into the buffer as a NUL-terminated string and
/// returns its length, or a negative number when it has nothing to say. The
/// second argument is the buffer's size in bytes. Called on whichever
/// background thread is sending the request.
pub(crate) type Provider = extern "C" fn(*mut c_char, i32) -> i32;

pub(crate) const HEADER: &str = "X-Virtues-Streams";

/// The longest stream name or state sent. The server refuses longer ones.
const WORD_MAX: usize = 32;

static PROVIDERS: Mutex<BTreeMap<String, Provider>> = Mutex::new(BTreeMap::new());

/// Register `stream`'s function, or remove it with `None`.
pub(crate) fn set_provider(stream: &str, provider: Option<Provider>) {
  if !is_word(stream) {
    return;
  }
  let Ok(mut providers) = PROVIDERS.lock() else { return };
  match provider {
    Some(p) => {
      providers.insert(stream.to_string(), p);
    }
    None => {
      providers.remove(stream);
    }
  }
}

/// The header's value, `location=on; microphone=recording waiting`, or `None`
/// when no collector has registered.
pub(crate) fn header_value() -> Option<String> {
  // A queue that cannot be read marks every stream: the server must not take
  // "unknown" for "nothing is waiting".
  value(virtues_reach_client::outbox::waiting_streams().ok().as_deref())
}

/// `waiting` lists the streams with rows still on the phone. `None` is
/// unknown, and marks them all.
fn value(waiting: Option<&[String]>) -> Option<String> {
  // Copied out first: a provider runs Swift, which must not run under the lock.
  let providers: Vec<(String, Provider)> =
    PROVIDERS.lock().ok()?.iter().map(|(stream, p)| (stream.clone(), *p)).collect();
  let parts: Vec<String> = providers
    .into_iter()
    .filter_map(|(stream, provider)| {
      let state = ask(provider)?;
      let mark = if waiting.is_none_or(|w| w.contains(&stream)) { " waiting" } else { "" };
      Some(format!("{stream}={state}{mark}"))
    })
    .collect();
  (!parts.is_empty()).then(|| parts.join("; "))
}

fn ask(provider: Provider) -> Option<String> {
  let mut buffer = [0 as c_char; WORD_MAX + 1];
  let written = provider(buffer.as_mut_ptr(), buffer.len() as i32);
  if written <= 0 {
    return None;
  }
  // The last byte stays NUL whatever the provider wrote.
  buffer[WORD_MAX] = 0;
  let state = unsafe { CStr::from_ptr(buffer.as_ptr()) }.to_str().ok()?;
  is_word(state).then(|| state.to_string())
}

/// Letters, digits and `: - _`, so a word can never break the header apart.
fn is_word(s: &str) -> bool {
  !s.is_empty()
    && s.len() <= WORD_MAX
    && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'-' | b'_'))
}

#[cfg(test)]
mod tests {
  use super::*;

  extern "C" fn says_recording(buffer: *mut c_char, size: i32) -> i32 {
    write(buffer, size, "recording")
  }

  extern "C" fn says_on(buffer: *mut c_char, size: i32) -> i32 {
    write(buffer, size, "on")
  }

  extern "C" fn says_nothing(_: *mut c_char, _: i32) -> i32 {
    -1
  }

  extern "C" fn says_two_headers(buffer: *mut c_char, size: i32) -> i32 {
    write(buffer, size, "on\r\nHost: x")
  }

  fn write(buffer: *mut c_char, size: i32, state: &str) -> i32 {
    let n = state.len().min(size as usize - 1);
    unsafe {
      std::ptr::copy_nonoverlapping(state.as_ptr() as *const c_char, buffer, n);
      *buffer.add(n) = 0;
    }
    n as i32
  }

  // One test, because the providers are one process-wide map.
  #[test]
  fn the_header_lists_each_stream_that_answers() {
    let none: &[String] = &[];
    assert_eq!(value(Some(none)), None);

    set_provider("microphone", Some(says_recording));
    set_provider("location", Some(says_on));
    set_provider("contacts", Some(says_nothing));
    set_provider("photos", Some(says_two_headers));
    set_provider("bad name", Some(says_on));
    assert_eq!(value(Some(none)).as_deref(), Some("location=on; microphone=recording"));

    // Rows still on the phone mark their stream, and an unreadable queue marks all.
    let mic = ["microphone".to_string(), "healthkit".to_string()];
    assert_eq!(value(Some(&mic)).as_deref(), Some("location=on; microphone=recording waiting"));
    assert_eq!(value(None).as_deref(), Some("location=on waiting; microphone=recording waiting"));

    set_provider("microphone", None);
    assert_eq!(value(Some(none)).as_deref(), Some("location=on"));

    for stream in ["location", "contacts", "photos"] {
      set_provider(stream, None);
    }
    assert_eq!(value(Some(none)), None);
  }
}
