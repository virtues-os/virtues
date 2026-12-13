//! Web pages as main items: the bridge between the page's `WebPageView` and
//! the Swift core that owns the pages (`browser-core/`, linked by build.rs).
//! agents/plan/mac-browser-plan.md, slice 1.
//!
//! The page sends one command, `web_page`, with a JSON object such as
//! `{cmd: "show", id, url, x, y, w, h}`. The core answers with `web-page`
//! events on the main window: page state, visits, pages a page opened,
//! downloads, camera and microphone prompts, find results and ⌘ keys typed
//! while a page has focus. The core is set up on the first command, with the
//! main window, its web view and the loopback port, which no page may load.
//!
//! These pages are the person's own browser; the assistant never drives them.
//! The Browser tab in the side pane is `browser_host.rs`.

use tauri::AppHandle;

/// The window the pages live in.
#[cfg(target_os = "macos")]
const MAIN: &str = "main";

#[cfg(target_os = "macos")]
mod history;
#[cfg(target_os = "macos")]
mod logins;

#[cfg(target_os = "macos")]
mod core {
    use std::ffi::{c_char, c_void, CStr, CString};
    use std::sync::OnceLock;

    use tauri::{AppHandle, Emitter};

    unsafe extern "C" {
        fn vb_init(
            window: *mut c_void,
            ui: *mut c_void,
            loopback_port: u16,
            cb: extern "C" fn(*const c_char),
        );
        fn vb_command(json: *const c_char);
    }

    static APP: OnceLock<AppHandle> = OnceLock::new();

    extern "C" fn on_event(json: *const c_char) {
        // SAFETY: the core passes a NUL-terminated string valid for this call.
        let text = unsafe { CStr::from_ptr(json) }.to_string_lossy();
        let Some(app) = APP.get() else { return };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else { return };
        let kind = value.get("type").and_then(|t| t.as_str()).unwrap_or("");
        // A sent sign-in carries a password: it is never printed.
        if super::tracing() && kind != "login_submitted" {
            // A frozen page's picture is a long data URL.
            let short: String = text.chars().take(400).collect();
            eprintln!("[web_page] event {short}");
        }
        super::history::on_event(&value);
        if super::logins::on_event(app, &value) {
            return;
        }
        let _ = app.emit_to(super::MAIN, "web-page", value);
    }

    /// Set up the core once, then pass it the command. Runs on the main
    /// thread, inside `with_webview`.
    ///
    /// # Safety
    /// `window` and `ui` are the main window's NSWindow and WKWebView, alive
    /// for the call.
    pub unsafe fn run(app: &AppHandle, window: *mut c_void, ui: *mut c_void, json: &CString) {
        if APP.set(app.clone()).is_ok() {
            // SAFETY: the caller's contract; the core keeps weak references.
            unsafe { vb_init(window, ui, tauri_plugin_reach::loopback_port(), on_event) };
        }
        // SAFETY: a valid C string for the call; the core copies it.
        unsafe { vb_command(json.as_ptr()) };
    }
}

/// One command to the web pages. Errors on a computer other than a Mac.
///
/// The history commands are answered here, from the history file, and
/// return what they read: `history_list` `{query, limit}` the pages visited,
/// `history_clear` `{since}` (unix ms, or null for all) how many went.
/// `take_opened` returns the links opened in the app as your default
/// browser since the last call (`opened`).
/// `login_save` and `login_dismiss` `{rid}` answer an offer to save a
/// password (`logins.rs`). Every other command goes to the Swift core and
/// returns null.
#[tauri::command]
pub async fn web_page(app: AppHandle, cmd: serde_json::Value) -> Result<serde_json::Value, String> {
    #[cfg(target_os = "macos")]
    {
        if tracing() && cmd.get("cmd").and_then(|c| c.as_str()) != Some("show") {
            eprintln!("[web_page] command {cmd}");
        }
        history::open_once(&app);
        match cmd.get("cmd").and_then(|c| c.as_str()) {
            Some("history_list") => {
                let query = cmd.get("query").and_then(|q| q.as_str()).unwrap_or("");
                let limit = cmd.get("limit").and_then(|l| l.as_u64()).unwrap_or(200).min(2000) as u32;
                return history::list(query, limit).map_err(|e| e.to_string());
            }
            Some("history_clear") => {
                let since = cmd.get("since").and_then(|s| s.as_f64());
                return history::clear(since).map(|n| serde_json::json!(n)).map_err(|e| e.to_string());
            }
            Some("take_opened") => return Ok(serde_json::json!(take_opened())),
            Some(c @ ("login_save" | "login_dismiss")) => {
                let rid = cmd.get("rid").and_then(|r| r.as_str()).unwrap_or("");
                return logins::answer(&app, c, rid).await;
            }
            Some(c) if !logins::from_page_allowed(c) => return Err(format!("{c} is not a command the page sends")),
            _ => {}
        }
        to_core(&app, cmd).map(|()| serde_json::Value::Null)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, cmd);
        Err("Web pages open in the Mac app.".into())
    }
}

/// Web links opened in the app as your default browser, waiting for the
/// app's page to open them (`take_opened`).
static OPENED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Links macOS asked the app to open, when it is your default browser. They
/// wait here, since the app's page may not be loaded yet, and the page is
/// told to take them. Other addresses are left to their own handlers.
pub fn opened(app: &AppHandle, urls: &[url::Url]) {
    // Web links, and HTML files macOS hands the default browser.
    let web: Vec<String> =
        urls.iter().filter(|u| matches!(u.scheme(), "http" | "https" | "file")).map(|u| u.to_string()).collect();
    if web.is_empty() {
        return;
    }
    if let Ok(mut q) = OPENED.lock() {
        q.extend(web);
    }
    #[cfg(target_os = "macos")]
    {
        use tauri::Emitter;
        let _ = app.emit_to(MAIN, "web-page", serde_json::json!({ "type": "open_urls" }));
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

fn take_opened() -> Vec<String> {
    OPENED.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
}

/// Pass one command to the Swift core, on the main thread.
#[cfg(target_os = "macos")]
fn to_core(app: &AppHandle, cmd: serde_json::Value) -> Result<(), String> {
    use tauri::Manager;
    let json = std::ffi::CString::new(cmd.to_string()).map_err(|e| e.to_string())?;
    let win = app.get_webview_window(MAIN).ok_or("the main window is not open")?;
    let handle = app.clone();
    win.with_webview(move |pw| {
        // SAFETY: inside `with_webview`, on the main thread, where both
        // pointers are the main window's and alive.
        unsafe { core::run(&handle, pw.ns_window(), pw.inner(), &json) };
    })
    .map_err(|e| e.to_string())
}

/// `VIRTUES_WEB_TRACE=1` prints each command but `show`, and each event, to
/// stderr, for working on the core.
fn tracing() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VIRTUES_WEB_TRACE").is_some())
}
