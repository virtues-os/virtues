//! The socket a shipped skill's program reaches the server's browser through,
//! for the length of one run. The skill's `websites` bound what it may ask
//! for, and what the browser sent goes on the run beside the program's own
//! requests.
//!
//! One JSON request per connection, one JSON answer back:
//!
//! - `{"op": "seed", "page": URL, "replace": bool}` puts the run's stored
//!   sign-in (`credentials.secrets.jar`) into the browser for `page`'s
//!   website, each cookie the browser lacks, or all of them with `replace`.
//!   The program never handles the cookie values for this.
//! - `{"op": "fetch", "page": URL, "url": URL, "headers": {..}}` makes a GET
//!   from a side tab on `page`'s website ([`super::fetch`]).
//! - `{"op": "read", "page": URL, "capture": TEXT, "more": bool}` opens
//!   `page` in that side tab, or with `more` reads further down the page it
//!   is on, as a person does, and answers the responses the page itself
//!   loaded meanwhile whose address holds `capture` ([`super::read`]).
//!
//! An answer is `{"ok": ..}` or `{"error": "sentence"}`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

use crate::egress::Request;

/// The variable a program finds the socket in.
pub const ENV: &str = "VIRTUES_BROWSER_SOCKET";

/// The largest request a program may send.
const MAX_REQUEST_BYTES: u64 = 64 * 1024;

/// How long a connection may take to send its request.
const REQUEST_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

pub struct RunSocket {
    _dir: tempfile::TempDir,
    path: PathBuf,
    /// Taken by [`RunSocket::finish`]; still here on drop means the run
    /// ended early.
    task: Option<tokio::task::JoinHandle<()>>,
    sent: Arc<Mutex<Vec<Request>>>,
}

impl RunSocket {
    /// Listen for one run. `credentials` is the run's decrypted credential,
    /// whose jar `seed` uses.
    pub fn start(websites: Vec<String>, credentials: Option<Value>) -> std::io::Result<Self> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::Builder::new().prefix("virtues-browser-run").tempdir()?;
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))?;
        let path = dir.path().join("browser.sock");
        let listener = UnixListener::bind(&path)?;
        let sent: Arc<Mutex<Vec<Request>>> = Arc::default();
        let jar: Arc<Vec<Value>> = Arc::new(
            credentials
                .as_ref()
                .and_then(|c| c.get("secrets"))
                .and_then(|s| s.get("jar"))
                .and_then(Value::as_array)
                .cloned()
                // absent-ok: a credential with no jar has nothing to seed.
                .unwrap_or_default(),
        );
        let websites = Arc::new(websites);
        let kept = sent.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else { return };
                // Its own task, so a call in progress finishes, and puts the
                // browser's websites list back, when the run ends mid-call.
                // The browser takes one call at a time.
                let (websites, jar, kept) = (websites.clone(), jar.clone(), kept.clone());
                tokio::spawn(async move { serve(stream, &websites, &jar, &kept).await });
            }
        });
        Ok(Self { _dir: dir, path, task: Some(task), sent })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Stop listening, close the tabs the run used, and hand back what the
    /// browser sent.
    pub async fn finish(mut self) -> Vec<Request> {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        super::close_side_tabs().await;
        self.sent.lock().map(|mut s| std::mem::take(&mut *s)).unwrap_or_default()
    }
}

impl Drop for RunSocket {
    /// A run that ends early (a timeout) still stops listening, and its
    /// tabs close once the call in progress, if any, lets go of the browser.
    fn drop(&mut self) {
        let Some(task) = self.task.take() else { return };
        task.abort();
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(super::close_side_tabs());
        }
    }
}

async fn serve(stream: UnixStream, websites: &[String], jar: &[Value], sent: &Mutex<Vec<Request>>) {
    let (read, mut write) = stream.into_split();
    let mut line = String::new();
    let mut reader = BufReader::new(tokio::io::AsyncReadExt::take(read, MAX_REQUEST_BYTES));
    let answer = match tokio::time::timeout(REQUEST_WAIT, reader.read_line(&mut line)).await {
        Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return,
        Ok(Ok(_)) => match serde_json::from_str::<Value>(&line) {
            Ok(req) => answer(&req, websites, jar, sent).await,
            Err(e) => Err(format!("The request was not JSON: {e}")),
        },
    };
    let out = match answer {
        Ok(v) => json!({ "ok": v }),
        Err(e) => json!({ "error": e }),
    };
    let mut bytes = out.to_string().into_bytes();
    bytes.push(b'\n');
    let _ = write.write_all(&bytes).await;
}

async fn answer(req: &Value, websites: &[String], jar: &[Value], sent: &Mutex<Vec<Request>>) -> Result<Value, String> {
    let s = |k: &str| req.get(k).and_then(Value::as_str);
    let page = s("page").ok_or("`page` is required")?;
    match s("op") {
        Some("seed") => {
            if jar.is_empty() {
                return Ok(json!({ "set": 0 }));
            }
            let replace = req.get("replace").and_then(Value::as_bool) == Some(true);
            let n = super::seed_cookies(page, jar, replace, websites).await?;
            Ok(json!({ "set": n }))
        }
        Some("fetch") => {
            let url = s("url").ok_or("`url` is required")?;
            let headers = req.get("headers").cloned().unwrap_or(json!({}));
            let (out, requests) = super::fetch(page, url, &headers, websites).await?;
            if let Ok(mut kept) = sent.lock() {
                kept.extend(requests);
            }
            Ok(out)
        }
        Some("read") => {
            let capture = s("capture").filter(|c| !c.is_empty());
            if capture.is_some_and(|c| c.len() > 200) {
                return Err("`capture` is at most 200 characters.".into());
            }
            let more = req.get("more").and_then(Value::as_bool) == Some(true);
            let (out, requests) = super::read(page, capture, more, websites).await?;
            if let Ok(mut kept) = sent.lock() {
                kept.extend(requests);
            }
            Ok(out)
        }
        _ => Err("`op` must be `seed`, `fetch` or `read`.".into()),
    }
}
