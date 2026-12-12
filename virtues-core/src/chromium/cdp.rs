//! The DevTools protocol over a pipe.
//!
//! Chrome started with `--remote-debugging-pipe` reads commands from file
//! descriptor 3 and writes answers and events to 4, each message JSON ended by
//! a NUL byte. The browser's unit wires those to its stdin and stdout
//! (`super::unit`), so this client talks to the child process the server
//! spawned and nothing else can: there is no port and no socket to find.
//!
//! Sessions are flat (`Target.attachToTarget` with `flatten`): a command for a
//! page carries its `sessionId`, and so does every answer and event from it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{broadcast, oneshot};

/// How long a command may take before the client gives up on it.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);

/// The most a single message from Chrome may be. A full-page screenshot is
/// the largest thing asked for, and it is a viewport at JPEG quality.
const MAX_MESSAGE_BYTES: usize = 64 * 1024 * 1024;

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

/// What Chrome sent that was not an answer: `{method, params, sessionId?}`.
pub type Event = Value;

pub struct Cdp {
    writer: tokio::sync::Mutex<Box<dyn AsyncWrite + Send + Unpin>>,
    pending: Pending,
    events: broadcast::Sender<Event>,
    next: AtomicU64,
    closed: Arc<AtomicBool>,
    reader: tokio::task::JoinHandle<()>,
}

impl Cdp {
    /// A client over a child's stdin (`writer`) and stdout (`reader`).
    pub fn new(writer: impl AsyncWrite + Send + Unpin + 'static, reader: impl AsyncRead + Send + Unpin + 'static) -> Self {
        let pending: Pending = Arc::default();
        let (events, _) = broadcast::channel(1024);
        let closed = Arc::new(AtomicBool::new(false));
        let reader = {
            let (pending, events, closed) = (pending.clone(), events.clone(), closed.clone());
            tokio::spawn(async move {
                read_loop(reader, &pending, &events).await;
                closed.store(true, Ordering::SeqCst);
                // Every command still waiting ends now, not at its timeout.
                let waiting: Vec<_> = pending.lock().map(|mut p| p.drain().collect()).unwrap_or_default();
                for (_, tx) in waiting {
                    let _ = tx.send(Err(STOPPED.into()));
                }
            })
        };
        Self { writer: tokio::sync::Mutex::new(Box::new(writer)), pending, events, next: AtomicU64::new(1), closed, reader }
    }

    /// Whether the pipe has closed: the browser exited or was stopped.
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// Events from now on. A receiver that falls 1024 events behind loses the
    /// oldest, which is why callers read them as hints and check state with a
    /// command before acting on it.
    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    /// Send `method` to the browser (`session` None) or a page, and wait for
    /// its answer. Chrome's own error message comes back as the `Err`.
    pub async fn send(&self, session: Option<&str>, method: &str, params: Value) -> Result<Value, String> {
        if self.is_closed() {
            return Err(STOPPED.into());
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut msg = json!({ "id": id, "method": method, "params": params });
        if let Some(s) = session {
            msg["sessionId"] = json!(s);
        }
        let (tx, rx) = oneshot::channel();
        self.pending.lock().map_err(|_| "the browser client's lock was poisoned".to_string())?.insert(id, tx);
        let mut bytes = msg.to_string().into_bytes();
        bytes.push(0);
        {
            let mut w = self.writer.lock().await;
            if w.write_all(&bytes).await.is_err() || w.flush().await.is_err() {
                self.forget(id);
                return Err(STOPPED.into());
            }
        }
        match tokio::time::timeout(COMMAND_TIMEOUT, rx).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err(STOPPED.into()),
            Err(_) => {
                self.forget(id);
                Err(format!("The browser did not answer `{method}` within {} seconds.", COMMAND_TIMEOUT.as_secs()))
            }
        }
    }

    fn forget(&self, id: u64) {
        if let Ok(mut p) = self.pending.lock() {
            p.remove(&id);
        }
    }
}

impl Drop for Cdp {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

pub const STOPPED: &str = "The browser on the server stopped.";

async fn read_loop(reader: impl AsyncRead + Unpin, pending: &Pending, events: &broadcast::Sender<Event>) {
    let mut reader = BufReader::with_capacity(256 * 1024, reader);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        // `take` bounds one message; a longer one is a broken stream.
        let mut limited = (&mut reader).take(MAX_MESSAGE_BYTES as u64 + 1);
        match limited.read_until(0, &mut buf).await {
            Ok(0) => return,
            Ok(_) => {}
            Err(e) => {
                tracing::warn!(error = %e, "browser: the DevTools pipe failed");
                return;
            }
        }
        if buf.last() != Some(&0) {
            if buf.len() > MAX_MESSAGE_BYTES {
                tracing::warn!("browser: a DevTools message was larger than the client accepts");
            }
            return;
        }
        buf.pop();
        let Ok(msg) = serde_json::from_slice::<Value>(&buf) else {
            tracing::warn!("browser: a DevTools message was not JSON");
            continue;
        };
        dispatch(msg, pending, events);
    }
}

fn dispatch(msg: Value, pending: &Pending, events: &broadcast::Sender<Event>) {
    let Some(id) = msg.get("id").and_then(Value::as_u64) else {
        // No receiver is fine: nobody is listening for events right now.
        if let Some(ev) = kept(msg) {
            let _ = events.send(ev);
        }
        return;
    };
    let Some(tx) = pending.lock().ok().and_then(|mut p| p.remove(&id)) else { return };
    let answer = match msg.get("error") {
        Some(err) => Err(err.get("message").and_then(Value::as_str).unwrap_or("the browser refused the command").to_string()),
        None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
    };
    let _ = tx.send(answer);
}

/// The events the engine reads, cut to what it reads from them. A page sends
/// several `Network` events per request, some carrying every header, and the
/// channel holds the last 1024 until a step reads them: kept whole, a page
/// could fill the server's memory with them and push target events out of
/// the channel. A request keeps only its host, and the response to a page's
/// own data request (`fetch` or XHR) only its id, address and status, for a
/// skill's read (`super::read`). Every other `Network` and `Page` event
/// except a dialog opening is dropped.
fn kept(ev: Value) -> Option<Value> {
    let method = ev.get("method").and_then(Value::as_str).unwrap_or_default();
    match method {
        "Network.requestWillBeSent" => {
            let host = ev["params"]["request"]["url"]
                .as_str()
                .and_then(|u| url::Url::parse(u).ok())
                .and_then(|u| u.host_str().map(str::to_ascii_lowercase))?;
            Some(json!({ "method": method, "sessionId": ev["sessionId"], "params": { "host": host } }))
        }
        "Network.responseReceived" if matches!(ev["params"]["type"].as_str(), Some("Fetch" | "XHR")) => {
            let r = &ev["params"]["response"];
            Some(json!({
                "method": method,
                "sessionId": ev["sessionId"],
                "params": { "requestId": ev["params"]["requestId"], "url": r["url"], "status": r["status"] },
            }))
        }
        "Page.javascriptDialogOpening" => Some(ev),
        m if m.starts_with("Network.") || m.starts_with("Page.") => None,
        _ => Some(ev),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::duplex;

    /// A fake browser on the far end of two in-memory pipes: it answers each
    /// command with `{"echo": method}`, except `Fail`, which it refuses, and
    /// sends one event before the first answer.
    async fn fake_browser(mut commands: tokio::io::DuplexStream, mut out: tokio::io::DuplexStream) {
        let mut buf = Vec::new();
        let mut first = true;
        loop {
            let mut byte = [0u8; 1];
            if commands.read_exact(&mut byte).await.is_err() {
                return;
            }
            if byte[0] != 0 {
                buf.push(byte[0]);
                continue;
            }
            let msg: Value = serde_json::from_slice(&buf).unwrap();
            buf.clear();
            if first {
                first = false;
                out.write_all(b"{\"method\":\"Target.targetCreated\",\"params\":{}}\0").await.unwrap();
            }
            let reply = if msg["method"] == "Fail" {
                json!({ "id": msg["id"], "error": { "code": -32000, "message": "no such thing" } })
            } else {
                json!({ "id": msg["id"], "result": { "echo": msg["method"] }, "sessionId": msg["sessionId"] })
            };
            let mut bytes = reply.to_string().into_bytes();
            bytes.push(0);
            out.write_all(&bytes).await.unwrap();
        }
    }

    #[tokio::test]
    async fn answers_events_and_errors_reach_the_right_caller() {
        let (to_browser, browser_in) = duplex(4096);
        let (browser_out, from_browser) = duplex(4096);
        tokio::spawn(fake_browser(browser_in, browser_out));
        let cdp = Cdp::new(to_browser, from_browser);
        let mut events = cdp.events();

        let a = cdp.send(Some("S1"), "Page.navigate", json!({})).await.unwrap();
        assert_eq!(a["echo"], "Page.navigate");
        let e = events.recv().await.unwrap();
        assert_eq!(e["method"], "Target.targetCreated");
        let err = cdp.send(None, "Fail", json!({})).await.unwrap_err();
        assert_eq!(err, "no such thing");
    }

    #[tokio::test]
    async fn a_closed_pipe_ends_every_waiting_command() {
        let (to_browser, _browser_in) = duplex(4096);
        let (browser_out, from_browser) = duplex(4096);
        let cdp = Arc::new(Cdp::new(to_browser, from_browser));
        // A command already waiting for its answer when the pipe closes.
        let waiting = tokio::spawn({
            let cdp = cdp.clone();
            async move { cdp.send(None, "Page.navigate", json!({})).await }
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(browser_out);
        let started = std::time::Instant::now();
        assert_eq!(waiting.await.unwrap().unwrap_err(), STOPPED);
        assert!(started.elapsed() < Duration::from_secs(5), "ended by the close, not the timeout");
        // And a command sent after it fails at once.
        assert_eq!(cdp.send(None, "Browser.getVersion", json!({})).await.unwrap_err(), STOPPED);
    }

    #[tokio::test]
    async fn a_message_split_across_reads_arrives_whole() {
        let (to_browser, _browser_in) = duplex(4096);
        let (mut browser_out, from_browser) = duplex(16);
        let cdp = Cdp::new(to_browser, from_browser);
        let mut events = cdp.events();
        let msg = b"{\"method\":\"Target.targetDestroyed\",\"params\":{\"targetId\":\"T1\"}}\0";
        for chunk in msg.chunks(5) {
            browser_out.write_all(chunk).await.unwrap();
        }
        let ev = events.recv().await.unwrap();
        assert_eq!(ev["params"]["targetId"], "T1");
    }

    #[test]
    fn network_events_keep_only_the_host() {
        let big = json!({
            "method": "Network.requestWillBeSent",
            "sessionId": "S1",
            "params": { "request": { "url": "https://Cdn.Example.com/a?b=1", "headers": { "x": "y".repeat(1000) } } }
        });
        assert_eq!(kept(big).unwrap(), json!({ "method": "Network.requestWillBeSent", "sessionId": "S1", "params": { "host": "cdn.example.com" } }));
        assert!(kept(json!({ "method": "Network.dataReceived", "params": {} })).is_none());
        let data = json!({ "method": "Network.responseReceived", "sessionId": "S1", "params": {
            "requestId": "R1", "type": "Fetch", "response": { "url": "https://example.com/api", "status": 200, "headers": { "a": "b" } } } });
        assert_eq!(kept(data).unwrap(), json!({ "method": "Network.responseReceived", "sessionId": "S1",
            "params": { "requestId": "R1", "url": "https://example.com/api", "status": 200 } }));
        assert!(kept(json!({ "method": "Network.responseReceived", "params": { "type": "Image", "response": {} } })).is_none());
        assert!(kept(json!({ "method": "Page.frameNavigated", "params": {} })).is_none());
        assert!(kept(json!({ "method": "Page.javascriptDialogOpening", "params": { "type": "confirm" } })).is_some());
        assert!(kept(json!({ "method": "Target.targetCreated", "params": {} })).is_some());
    }
}
