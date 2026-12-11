//! The loopback half of signing in with ChatGPT, for "Use your ChatGPT plan".
//!
//! The server makes the sign-in attempt (the PKCE verifier and `state`) and
//! hands the page an authorize URL whose redirect is
//! `http://127.0.0.1:1455/auth/callback`. OpenAI ends the sign-in in the
//! person's own browser with a redirect to that address, so something on this
//! computer has to answer it. `chatgpt_sign_in` binds the port, opens the URL
//! in the system browser, waits for the callback, and returns its `code` and
//! `state` to the page, which posts them to the server to finish. The verifier
//! and the tokens stay on the server, and this computer only relays the code.
//!
//! OpenAI's sign-in docs ask the client to check `state` against the pending
//! attempt and to handle an OAuth `error` before using the result. A callback
//! whose `state` is not the one in the authorize URL is answered and ignored,
//! so a stale tab from an earlier attempt cannot end this one. An `error=`
//! callback with the right `state` ends the wait and returns OpenAI's code
//! and words in place of a code, and the page posts them to the server, which
//! ends the attempt and forgets a registration OpenAI no longer accepts.
//!
//! A second call supersedes the first: the person may close the browser tab
//! and press the button again, and the first wait lets go of the port within
//! one poll so the second can bind it.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Url};
use tauri_plugin_opener::OpenerExt;

/// Where OpenAI's sign-in redirects. The server registers this exact address
/// as the attempt's `redirect_uri`, and OpenAI's docs say not to use
/// `localhost` in its place.
const CALLBACK_ADDR: &str = "127.0.0.1:1455";
const CALLBACK_PATH: &str = "/auth/callback";

/// How long the sign-in may take. The server keeps the attempt for ten
/// minutes, so a wait of five ends well inside it.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// How often the wait checks for a connection, a result, a newer attempt and
/// the deadline.
const POLL: Duration = Duration::from_millis(50);

/// How long a new attempt keeps trying to bind while the attempt it
/// supersedes lets go of the port.
const BIND_GRACE: Duration = Duration::from_secs(2);

/// How long one connection may take to send its request. A browser can open a
/// spare connection it never uses, and each connection has its own thread, so
/// an idle one never delays the callback.
const READ_TIMEOUT: Duration = Duration::from_secs(10);

/// The most of a request's head that is read. A callback's is far smaller.
const MAX_HEAD: usize = 16 * 1024;

/// The most of OpenAI's error text that reaches the server.
const MAX_ERROR_TEXT: usize = 300;

const DONE_PAGE: &str = "You can close this window and go back to Virtues.";
const FAILED_PAGE: &str = "ChatGPT did not sign you in. You can close this window and go back to Virtues.";
const STALE_PAGE: &str = "This sign-in is not the one Virtues is waiting for. Go back to Virtues and start again.";

const PORT_TAKEN: &str = "Another app on this computer is using port 1455, which ChatGPT's sign-in needs. \
                          Quit that app and try again. Codex signs in on the same port.";
const TIMED_OUT: &str = "Signing in took longer than 5 minutes, so it stopped. Try again.";
const SUPERSEDED: &str = "A newer sign-in started, so this one stopped.";

/// The newest attempt. A wait whose number is no longer this one stops.
static ATTEMPT: AtomicU64 = AtomicU64::new(0);

/// What OpenAI's callback carried, for the page to post to the server.
#[derive(Debug, PartialEq, Serialize)]
pub struct Callback {
    pub code: String,
    pub state: String,
    /// The client id OpenAI issues on a first sign-in. Its docs say the
    /// callback of a new registration carries it beside the code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// OpenAI's OAuth error code, when the callback carried one in place of
    /// a code. `code` is then empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_description: Option<String>,
}

/// Open `auth_url` in the system browser and wait for OpenAI's redirect to
/// `http://127.0.0.1:1455/auth/callback`.
#[tauri::command]
pub async fn chatgpt_sign_in(app: AppHandle, auth_url: String) -> Result<Callback, String> {
    let url = Url::parse(&auth_url)
        .ok()
        .filter(|u| u.scheme() == "https")
        .ok_or_else(|| "Your server sent a sign-in address that is not a secure web address. Try again.".to_string())?;
    let state = url.query_pairs().find(|(k, _)| k == "state").map(|(_, v)| v.into_owned());
    let mine = ATTEMPT.fetch_add(1, Ordering::SeqCst) + 1;

    tauri::async_runtime::spawn_blocking(move || {
        let listener = bind(CALLBACK_ADDR)?;
        app.opener()
            .open_url(url.as_str(), None::<&str>)
            .map_err(|e| format!("Your browser could not open ChatGPT's sign-in page: {e}"))?;
        wait(listener, state, Instant::now() + SIGN_IN_TIMEOUT, move || ATTEMPT.load(Ordering::SeqCst) != mine)
    })
    .await
    .map_err(|e| format!("The sign-in stopped unexpectedly: {e}"))?
}

/// Bind `addr`, retrying for [`BIND_GRACE`] while a superseded attempt lets go.
fn bind(addr: &str) -> Result<TcpListener, String> {
    let until = Instant::now() + BIND_GRACE;
    loop {
        match TcpListener::bind(addr) {
            Ok(listener) => return Ok(listener),
            Err(e) if e.kind() == ErrorKind::AddrInUse => {
                if Instant::now() >= until {
                    return Err(PORT_TAKEN.into());
                }
                std::thread::sleep(POLL);
            }
            Err(e) => return Err(format!("Virtues could not listen for ChatGPT's sign-in on this computer: {e}")),
        }
    }
}

/// Answer connections on `listener` until one carries the callback for
/// `state`, the deadline passes, or `superseded` says a newer attempt began.
fn wait(
    listener: TcpListener,
    state: Option<String>,
    deadline: Instant,
    superseded: impl Fn() -> bool,
) -> Result<Callback, String> {
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Virtues could not listen for ChatGPT's sign-in on this computer: {e}"))?;
    let (tx, rx) = mpsc::channel();
    loop {
        if let Ok(done) = rx.try_recv() {
            return done;
        }
        if superseded() {
            return Err(SUPERSEDED.into());
        }
        match listener.accept() {
            Ok((stream, _)) => {
                let tx = tx.clone();
                let state = state.clone();
                std::thread::spawn(move || {
                    if let Some(done) = serve(stream, state.as_deref()) {
                        // The wait may have ended already; the page was answered either way.
                        let _ = tx.send(done);
                    }
                });
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    // A callback answered in the last poll still counts.
                    return rx.try_recv().unwrap_or_else(|_| Err(TIMED_OUT.into()));
                }
                std::thread::sleep(POLL);
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(format!("Virtues stopped listening for ChatGPT's sign-in: {e}")),
        }
    }
}

/// What one request means for the sign-in.
#[derive(Debug, PartialEq)]
enum Reply {
    /// Not the callback path, such as the browser asking for a favicon.
    NotFound,
    /// The callback of another attempt.
    Stale,
    /// The callback of this attempt: its code or OpenAI's error, or why
    /// there is neither.
    Done(Result<Callback, String>),
}

/// Read one request, answer it, and return the sign-in's result if it was
/// this attempt's callback.
fn serve(mut stream: TcpStream, state: Option<&str>) -> Option<Result<Callback, String>> {
    // A socket accepted from a non-blocking listener is non-blocking on macOS.
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(READ_TIMEOUT)).ok()?;
    let target = read_target(&mut stream)?;
    let reply = judge(&target, state);
    let (status, page) = match &reply {
        Reply::NotFound => ("404 Not Found", "Not found."),
        Reply::Stale => ("400 Bad Request", STALE_PAGE),
        Reply::Done(Ok(callback)) if callback.error.is_none() => ("200 OK", DONE_PAGE),
        Reply::Done(_) => ("200 OK", FAILED_PAGE),
    };
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Virtues</title></head>\
         <body><p>{page}</p></body></html>"
    );
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    // The result counts even if the browser went away before the page arrived.
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
    match reply {
        Reply::Done(done) => Some(done),
        _ => None,
    }
}

/// The target of a GET request (`/auth/callback?code=…`). The whole head is
/// read first: closing a socket with unread bytes resets the connection, and
/// the browser would show an error in place of the page.
fn read_target(stream: &mut TcpStream) -> Option<String> {
    let mut head = Vec::new();
    let mut chunk = [0u8; 2048];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        if head.len() >= MAX_HEAD {
            return None;
        }
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        head.extend_from_slice(&chunk[..n]);
    }
    let head = String::from_utf8_lossy(&head);
    let mut line = head.lines().next()?.split(' ');
    let (method, target) = (line.next()?, line.next()?);
    (method == "GET").then(|| target.to_string())
}

/// What a request target means, given the `state` this attempt expects.
fn judge(target: &str, expected: Option<&str>) -> Reply {
    let Ok(url) = Url::parse(&format!("http://{CALLBACK_ADDR}{target}")) else {
        return Reply::NotFound;
    };
    if url.path() != CALLBACK_PATH {
        return Reply::NotFound;
    }
    let param = |name: &str| url.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned());
    let state = param("state");
    if expected.is_some() && state.as_deref() != expected {
        return Reply::Stale;
    }
    if let Some(error) = param("error").filter(|e| !e.is_empty()) {
        let Some(state) = state else {
            return Reply::Done(Err(format!("ChatGPT did not sign you in. OpenAI said: {error}")));
        };
        let error_description = param("error_description")
            .filter(|d| !d.trim().is_empty())
            .map(|d| d.chars().take(MAX_ERROR_TEXT).collect());
        return Reply::Done(Ok(Callback {
            code: String::new(),
            state,
            client_id: param("client_id"),
            error: Some(error.chars().take(MAX_ERROR_TEXT).collect()),
            error_description,
        }));
    }
    match (param("code").filter(|c| !c.is_empty()), state) {
        (Some(code), Some(state)) => Reply::Done(Ok(Callback {
            code,
            state,
            client_id: param("client_id"),
            error: None,
            error_description: None,
        })),
        _ => Reply::Done(Err("ChatGPT's sign-in came back without a code. Try again.".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;

    /// Send one GET for `target` to `addr` and return the whole response.
    fn get(addr: SocketAddr, target: &str) -> String {
        let mut s = TcpStream::connect(addr).unwrap();
        write!(s, "GET {target} HTTP/1.1\r\nHost: {addr}\r\nAccept: text/html\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    fn listener() -> (TcpListener, SocketAddr) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        (l, addr)
    }

    fn soon() -> Instant {
        Instant::now() + Duration::from_secs(10)
    }

    #[test]
    fn the_callback_returns_its_code_and_state() {
        let (l, addr) = listener();
        let browser = std::thread::spawn(move || {
            let favicon = get(addr, "/favicon.ico");
            let page = get(addr, "/auth/callback?code=c-123&state=s-456&client_id=app_789&scope=openid");
            (favicon, page)
        });
        let got = wait(l, Some("s-456".into()), soon(), || false).unwrap();
        assert_eq!(
            got,
            Callback {
                code: "c-123".into(),
                state: "s-456".into(),
                client_id: Some("app_789".into()),
                error: None,
                error_description: None,
            }
        );
        let (favicon, page) = browser.join().unwrap();
        assert!(favicon.starts_with("HTTP/1.1 404"));
        assert!(page.starts_with("HTTP/1.1 200"));
        assert!(page.contains(DONE_PAGE));
    }

    #[test]
    fn a_callback_for_another_attempt_is_ignored() {
        let (l, addr) = listener();
        let browser = std::thread::spawn(move || {
            let stale = get(addr, "/auth/callback?code=old&state=earlier");
            let page = get(addr, "/auth/callback?code=new&state=now");
            (stale, page)
        });
        let got = wait(l, Some("now".into()), soon(), || false).unwrap();
        assert_eq!(got.code, "new");
        let (stale, _) = browser.join().unwrap();
        assert!(stale.starts_with("HTTP/1.1 400"));
        assert!(stale.contains(STALE_PAGE));
    }

    #[test]
    fn an_idle_connection_does_not_hold_up_the_callback() {
        let (l, addr) = listener();
        let browser = std::thread::spawn(move || {
            // A browser's spare connection, opened and never used.
            let _idle = TcpStream::connect(addr).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            get(addr, "/auth/callback?code=c&state=s")
        });
        let started = Instant::now();
        assert_eq!(wait(l, Some("s".into()), soon(), || false).unwrap().code, "c");
        assert!(started.elapsed() < READ_TIMEOUT);
        browser.join().unwrap();
    }

    #[test]
    fn an_error_callback_ends_the_wait_with_openais_code_and_words() {
        let (l, addr) = listener();
        let browser = std::thread::spawn(move || {
            get(addr, "/auth/callback?error=unauthorized_client&error_description=Unknown+client&state=s")
        });
        let got = wait(l, Some("s".into()), soon(), || false).unwrap();
        assert_eq!(
            got,
            Callback {
                code: String::new(),
                state: "s".into(),
                client_id: None,
                error: Some("unauthorized_client".into()),
                error_description: Some("Unknown client".into()),
            }
        );
        assert!(browser.join().unwrap().contains(FAILED_PAGE));
    }

    #[test]
    fn the_wait_stops_at_the_deadline() {
        let (l, _) = listener();
        let started = Instant::now();
        let err = wait(l, None, Instant::now() + Duration::from_millis(200), || false).unwrap_err();
        assert_eq!(err, TIMED_OUT);
        assert!(started.elapsed() >= Duration::from_millis(200));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_newer_attempt_stops_the_wait_and_frees_the_port() {
        let (l, addr) = listener();
        assert_eq!(wait(l, None, soon(), || true).unwrap_err(), SUPERSEDED);
        TcpListener::bind(addr).expect("the port is free again");
    }

    #[test]
    fn a_taken_port_is_named() {
        let (_held, addr) = listener();
        assert_eq!(bind(&addr.to_string()).unwrap_err(), PORT_TAKEN);
    }

    #[test]
    fn judging_targets() {
        assert_eq!(judge("/", Some("s")), Reply::NotFound);
        assert_eq!(judge("/auth/callback/extra?code=c&state=s", Some("s")), Reply::NotFound);
        assert_eq!(judge("/auth/callback?code=c", Some("s")), Reply::Stale);
        assert!(matches!(judge("/auth/callback?state=s", Some("s")), Reply::Done(Err(_))));
        assert!(matches!(judge("/auth/callback?code=&state=s", Some("s")), Reply::Done(Err(_))));
        // With no state in the authorize URL any state is taken, and the
        // server checks it when the page posts the code.
        assert!(matches!(judge("/auth/callback?code=c&state=x", None), Reply::Done(Ok(_))));
        assert!(matches!(judge("/auth/callback?code=c", None), Reply::Done(Err(_))));
        // An error is relayed with its state, and with no description when
        // OpenAI sent none.
        assert!(matches!(
            judge("/auth/callback?error=server_error&state=s", Some("s")),
            Reply::Done(Ok(Callback { ref error, error_description: None, .. })) if error.as_deref() == Some("server_error")
        ));
        // An error with no state to post it under ends the wait here.
        assert_eq!(
            judge("/auth/callback?error=server_error", None),
            Reply::Done(Err("ChatGPT did not sign you in. OpenAI said: server_error".into()))
        );
    }
}
