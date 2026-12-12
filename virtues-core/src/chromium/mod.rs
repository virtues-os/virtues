//! The assistant's browser on the server: Google Chrome (`install`), always
//! available while the server is on, whatever the owner's Mac is doing.
//!
//! **Where it runs.** In the sandbox (`crate::sandbox`), as model code and the
//! door do: a transient `systemd-run` unit, [`UNIT`], with a throwaway uid, no
//! network of its own, and the server's data out of reach. Its one way out is
//! the egress proxy (`crate::egress`), which Chrome is told to use for every
//! request, loopback included (`--proxy-bypass-list=<-loopback>`). The proxy
//! resolves each name itself and refuses loopback, the LAN, link-local and the
//! server's own addresses, so neither a link, a redirect nor a DNS answer can
//! take the browser to the server's ports, the router or a device at home.
//! The unit runs Xvfb, a virtual display the live view will capture, and Chrome
//! headed on it, in an ordinary window the size of the display. On a server
//! with a GPU the unit is given its render node and nothing else of `/dev`,
//! and Chrome draws pages and WebGL on it through Vulkan ([`render_node`]).
//!
//! **How it is driven.** The DevTools protocol over a pipe
//! (`--remote-debugging-pipe`), wired to the unit's stdin and stdout
//! ([`cdp`]). No debugging port exists, so no other process on the server can
//! drive a browser that is signed in as the owner.
//!
//! **Its profile.** The unit's `StateDirectory`, which systemd keeps at
//! `/var/lib/private/virtues-browser` and hands to each run's throwaway uid.
//! It lives outside the state root, so backups do not carry live sessions.
//! It is root's (`/var/lib/private` is 0700), so the server reads it only
//! through the sudo the installer grants it, as it could any file.
//!
//! **Its life.** Started by the first browser call, stopped after
//! [`IDLE_STOP`] without one. One page at a time is the active one: the
//! newest tab, so a popup such as "Continue with Google" is where the next
//! step acts, and its opener again once it closes.
//!
//! What it needs from the chromium sandbox that model code does not get: user,
//! PID and network namespaces and `chroot`, which Chrome's own renderer
//! sandbox is built from, and more tasks than a script.
//!
//! The plan this builds is agents/plan/box-browser-plan.md, slice 1.

pub mod cdp;
pub mod install;
mod page;
pub mod run_socket;
pub mod view;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::broadcast;

use crate::egress::{Request, Websites};
use crate::sandbox::{Backend, Bind, Running, Unit};
use cdp::Cdp;
use page::Page;

/// The transient unit's name.
pub const UNIT: &str = "virtues-browser";

/// How long the browser stays up after its last call.
pub const IDLE_STOP: Duration = Duration::from_secs(10 * 60);

/// The virtual display, a common laptop screen's size. Its height is a
/// multiple of 16, which the hardware encoder the live view uses needs
/// (agents/record/screen-stream-spike.md).
const WIDTH: u32 = 1536;
const HEIGHT: u32 = 864;

/// Where the unit sees Chrome's folder (`install::dir`), read-only.
const CHROME_INSIDE: &str = "/opt/chrome";

/// The unit's state directory as the unit sees it.
const STATE_INSIDE: &str = "/var/lib/virtues-browser";

/// The virtual display's program. The installer installs it.
const XVFB: &str = "/usr/bin/Xvfb";

/// Where Google Chrome reads the policies an administrator sets. The unit
/// sees [`write_policies`]' folder here, read-only.
const POLICIES_INSIDE: &str = "/etc/opt/chrome/policies";

/// The browser's policies. Chrome does not offer to save a password typed
/// into a page, which it would keep as plain text in the profile
/// (`--password-store=basic`), and it does not sign in to Google itself.
fn policies() -> Value {
    json!({
        "PasswordManagerEnabled": false,
        "BrowserSignin": 0,
    })
}

/// Write [`policies`] where the unit reads them, and return the folder to
/// mount at [`POLICIES_INSIDE`]. Written on every start, so a changed policy
/// reaches the next browser.
fn write_policies() -> std::io::Result<PathBuf> {
    let dir = install::root().join("policies");
    let managed = dir.join("managed");
    std::fs::create_dir_all(&managed)?;
    let file = managed.join("virtues.json");
    std::fs::write(&file, policies().to_string())?;
    // The unit's throwaway uid reads them.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for d in [&dir, &managed] {
            std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o755))?;
        }
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644))?;
    }
    Ok(dir)
}

/// A handoff no one can take: a skill's run, which the owner is not
/// watching, or a server with no live view.
pub const HANDOFF_UNAVAILABLE: &str = "The owner is not watching this browser, so they cannot take a step in it. \
     Stop here and say what you need from them, such as a sign-in or a code.";

/// Why a skill cannot browse here.
pub const UNAVAILABLE: &str = "This server cannot run its own browser, so a skill cannot browse here. \
     It needs Linux with systemd.";

/// Whether this server can run the browser: a Linux server with the sandbox's
/// systemd backend, a processor Google publishes Chrome for, and Xvfb. Chrome
/// itself is downloaded on first use if it is not there yet.
pub fn can_run() -> bool {
    cfg!(target_os = "linux")
        && Backend::for_this_server() == Backend::Systemd
        && crate::skill_runner::which_systemd_run().is_some()
        && Path::new(XVFB).is_file()
        && install::supported()
}

/// Download Chrome in the background when this server can run
/// the browser and does not have it yet, so the first browser call does not
/// wait on a 150 MB download.
pub fn prefetch() {
    if !can_run() || install::installed() {
        return;
    }
    tokio::spawn(async {
        if let Err(e) = install::ensure().await {
            tracing::warn!(error = %e, "browser: could not download Chrome; the first browser call will try again");
        }
    });
}

struct Engine {
    cdp: Arc<Cdp>,
    running: Running,
    proxy: crate::egress::Proxy,
    events: broadcast::Receiver<cdp::Event>,
    /// Hosts the pages asked for since the step began, from `Network`
    /// events. `None` when events were lost and the list is incomplete.
    page_hosts: Option<HashSet<String>>,
    /// Page targets, oldest first. The last is the active one.
    pages: Vec<String>,
    /// The flat session attached to each page target.
    sessions: HashMap<String, String>,
    /// Events were lost, so `pages` may be wrong until rebuilt from Chrome.
    targets_stale: bool,
    /// Side tabs a skill program's requests go through, one per
    /// website, kept out of `pages` so the agent's tab stays the active one.
    side_tabs: HashMap<String, (String, String)>,
    last_used: Instant,
}

static ENGINE: tokio::sync::Mutex<Option<Engine>> = tokio::sync::Mutex::const_new(None);

/// The owner's timezone, which the browser shows sites (`TZ` at start). The
/// scheduler sets it from the profile on every refresh; a change reaches a
/// browser that is running at its next start.
static TIMEZONE: Mutex<Option<String>> = Mutex::new(None);

/// Show sites `name` (an IANA zone such as `America/Chicago`) from the next
/// browser start.
pub fn set_timezone(name: &str) {
    if let Ok(mut tz) = TIMEZONE.lock() {
        *tz = Some(name.to_string());
    }
}

/// The websites the browser's proxy lets through now. `None` inside is any
/// public website; a skill's run sets its own `websites:` (`Scope`).
fn websites() -> &'static Websites {
    static W: OnceLock<Websites> = OnceLock::new();
    W.get_or_init(Websites::default)
}

/// What the browser sent while a [`Scope`] was held, for the run's record.
fn collected() -> &'static Mutex<Option<Vec<Request>>> {
    static C: Mutex<Option<Vec<Request>>> = Mutex::new(None);
    &C
}

fn set_websites(list: Option<Vec<String>>) -> Option<Vec<String>> {
    match websites().write() {
        Ok(mut w) => std::mem::replace(&mut *w, list),
        Err(_) => None,
    }
}

/// A skill run's hold on the browser: while it lives, the browser reaches
/// only the run's websites, and what it sent is kept for the run.
pub struct Scope {
    id: u64,
    finished: bool,
}

/// The [`Scope`] held now, so a scope dropped late cannot end a newer one.
static SCOPE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How long closing the browser's connections may wait for them to be
/// recorded.
const CLOSE_GRACE: Duration = Duration::from_secs(2);

impl Scope {
    /// Hold the browser to `list`. Every tab the browser had is closed first,
    /// and the task's tabs do not read the cache: a page an earlier task left
    /// open, or one in the cache, would show the run a website off its list
    /// with no request for the proxy to refuse. The cache itself stays for
    /// the owner and for skill programs, which come back to their websites.
    pub async fn new(list: Vec<String>) -> Self {
        let mut slot = ENGINE.lock().await;
        let id = SCOPE_ID.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        set_websites(Some(list));
        // Started now if it is not running: its cache is on disk and
        // outlives a restart. A browser that cannot start fails the task's
        // first step, which says why.
        if let Ok(engine) = engine(&mut slot).await {
            if let Err(e) = engine.fresh_start().await {
                tracing::warn!(error = %e, "browser: could not clear the tabs for a skill's task");
            }
            // A connection opened before the list narrowed would otherwise
            // stay usable for a host off it.
            engine.proxy.close_open(CLOSE_GRACE).await;
            let _ = engine.proxy.take_requests();
        }
        if let Ok(mut c) = collected().lock() {
            *c = Some(Vec::new());
        }
        Scope { id, finished: false }
    }

    /// End the scope and hand back what the browser sent under it, the
    /// connections still open included.
    pub async fn finish(mut self) -> Vec<Request> {
        let slot = ENGINE.lock().await;
        if let Some(engine) = slot.as_ref() {
            engine.proxy.close_open(CLOSE_GRACE).await;
            let _ = engine.take_requests();
            // The tabs the task leaves read the cache again.
            for session in engine.sessions.values() {
                if let Err(e) = engine.cdp.send(Some(session), "Network.setCacheDisabled", json!({ "cacheDisabled": false })).await {
                    tracing::debug!(error = %e, "browser: a tab was already gone");
                }
            }
        }
        self.finished = true;
        end_scope(self.id).unwrap_or_default()
    }
}

/// Clear the list and the kept requests if scope `id` is still the one
/// held, returning what was kept. The caller holds the engine lock, so no
/// browser call is between steps.
fn end_scope(id: u64) -> Option<Vec<Request>> {
    if SCOPE_ID.load(std::sync::atomic::Ordering::SeqCst) != id {
        return None;
    }
    set_websites(None);
    collected().lock().ok().and_then(|mut c| c.take())
}

impl Drop for Scope {
    /// A task cancelled before [`Scope::finish`]: the list is cleared once
    /// the browser call in progress, if any, has finished with it.
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let id = self.id;
        match tokio::runtime::Handle::try_current() {
            Ok(rt) => {
                rt.spawn(async move {
                    let _slot = ENGINE.lock().await;
                    end_scope(id);
                });
            }
            Err(_) => {
                end_scope(id);
            }
        }
    }
}

/// The running browser, started when it is not.
async fn engine(slot: &mut Option<Engine>) -> Result<&mut Engine, String> {
    if slot.as_ref().is_some_and(|e| e.cdp.is_closed()) {
        if let Some(mut dead) = slot.take() {
            dead.stop().await;
        }
    }
    if slot.is_none() && can_run() && !install::installed() {
        // The download is about 150 MB and would not fit in one call's
        // wait; it goes on in the background and a later call starts.
        prefetch();
        return Err(INSTALLING.into());
    }
    if slot.is_none() {
        *slot = Some(Engine::start().await?);
        watch_idle();
    }
    let engine = slot.as_mut().expect("started above");
    engine.last_used = Instant::now();
    Ok(engine)
}

impl Engine {
    /// The proxy's log since the last read, kept for a [`Scope`] if one is
    /// held. Chrome's own refused requests are left out of what is kept,
    /// as from the refusal notes ([`page_refusals`]).
    fn take_requests(&self) -> Vec<Request> {
        let all = self.proxy.take_requests();
        if let Ok(mut c) = collected().lock() {
            if let Some(kept) = c.as_mut() {
                kept.extend(all.iter().filter(|r| self.pages_asked(r)).cloned());
            }
        }
        all
    }

    /// Whether a page asked for `r`: every request let through, and a
    /// refused one for a host a page requested.
    fn pages_asked(&self, r: &Request) -> bool {
        r.refused.is_none() || self.page_hosts.as_ref().is_none_or(|h| h.contains(&r.host))
    }
}

/// Run one browser operation (`open`, `snapshot`, …) on the server's browser,
/// starting it when it is not running.
pub async fn run_op(op: &str, args: &Value) -> Result<Value, String> {
    // A handoff waits on the owner without holding the browser, which they
    // use meanwhile through the live view.
    if op == "handoff" {
        let skill_task = collected().lock().map(|c| c.is_some()).unwrap_or(false);
        return if view::can_view() && !skill_task { view::handoff(args).await } else { Err(HANDOFF_UNAVAILABLE.into()) };
    }
    let mut slot = ENGINE.lock().await;
    let engine = engine(&mut slot).await?;
    // What the proxy and the pages did before this step belongs to earlier
    // steps.
    let _ = engine.take_requests();
    engine.follow_targets();
    engine.page_hosts = Some(HashSet::new());
    let out = engine.perform(op, args).await;
    engine.last_used = Instant::now();
    engine.follow_targets();
    let refused = page_refusals(engine.take_requests(), engine.page_hosts.as_ref());
    with_refusals(op, out, &refused)
}

/// The CDP client and the active tab's session, for the live view's input,
/// starting the browser when it is not running.
async fn view_target() -> Result<(Arc<Cdp>, String), String> {
    let mut slot = ENGINE.lock().await;
    let engine = engine(&mut slot).await?;
    engine.view_target().await
}

/// Make a request from inside a signed-in tab of `page`'s website, for a
/// skill program (`run_socket`): the tab's cookies go with it, and the
/// website sees its own page asking. `headers` values may hold
/// `{cookie:NAME}`, filled from the cookies sent to `url`, or
/// `{sessionStorage:KEY}`, filled from the page ([`page::Page::fetch`]). Only
/// `websites` are reached for the length of the call. Answers
/// `{status, redirected, url, page_url, body}` and what the browser sent.
pub async fn fetch(page: &str, url: &str, headers: &Value, list: &[String]) -> Result<(Value, Vec<Request>), String> {
    in_side_tab(page, SideCall::Fetch { url, headers }, list).await
}

/// Read `page` in the side tab for its website as a person does, and keep
/// what the page itself loaded while it was read: each response whose
/// address holds `capture`. Without `more` the tab opens `page`, pauses and
/// scrolls a little ([`page::Page::linger`]); with `more` it reads further
/// down the page it is on ([`page::Page::read_on`]), so a page that loads
/// more near its end asks for the next part. The skill sends no request of
/// its own. Answers `{page_url, responses: [{url, status, body, truncated}]}`
/// and what the browser sent.
pub async fn read(page: &str, capture: Option<&str>, more: bool, list: &[String]) -> Result<(Value, Vec<Request>), String> {
    in_side_tab(page, SideCall::Read { capture, more }, list).await
}

enum SideCall<'a> {
    Fetch { url: &'a str, headers: &'a Value },
    Read { capture: Option<&'a str>, more: bool },
}

/// The most responses one read keeps.
const MAX_CAPTURED: usize = 20;

/// How long a read waits, after it finished scrolling, for responses it is
/// keeping to finish loading.
const CAPTURE_WAIT: Duration = Duration::from_secs(15);

/// The responses a read is keeping, by request id, address and status, and
/// when the last one arrived.
#[derive(Default)]
struct Captures {
    seen: Vec<(String, String, u64)>,
    last: Option<Instant>,
}

/// Follow `session`'s data responses (`cdp::kept`) and keep each whose
/// address holds `capture`. Ends when the events end or the task is aborted.
async fn capture_responses(mut events: broadcast::Receiver<cdp::Event>, session: String, capture: String, kept: Arc<Mutex<Captures>>) {
    loop {
        let ev = match events.recv().await {
            Ok(ev) => ev,
            Err(broadcast::error::RecvError::Lagged(n)) => {
                tracing::debug!(lost = n, "browser: a read lost network events");
                continue;
            }
            Err(broadcast::error::RecvError::Closed) => return,
        };
        if ev["method"] != "Network.responseReceived" || ev["sessionId"].as_str() != Some(session.as_str()) {
            continue;
        }
        let p = &ev["params"];
        let (Some(id), Some(url)) = (p["requestId"].as_str(), p["url"].as_str()) else { continue };
        let Ok(mut k) = kept.lock() else { return };
        if url.contains(&capture) && k.seen.len() < MAX_CAPTURED {
            k.seen.push((id.to_string(), url.to_string(), p["status"].as_u64().unwrap_or(0)));
            k.last = Some(Instant::now());
        }
    }
}

/// One call in a website's side tab, held to `list` and with what the
/// browser sent recorded.
async fn in_side_tab(page: &str, call: SideCall<'_>, list: &[String]) -> Result<(Value, Vec<Request>), String> {
    let page = checked_url(page)?;
    let url = match &call {
        SideCall::Fetch { url, .. } => Some(checked_url(url)?),
        SideCall::Read { .. } => None,
    };
    for u in std::iter::once(&page).chain(url.as_ref()) {
        let host = url::Url::parse(u).ok().and_then(|p| p.host_str().map(str::to_string)).unwrap_or_default();
        if !crate::egress::policy::website_allowed(&host, list) {
            return Err(format!("{host} is not one of the websites this skill may use ({}).", list.join(", ")));
        }
    }
    let mut slot = ENGINE.lock().await;
    let engine = engine(&mut slot).await?;
    // Closing the browser's connections before holds it to the list; closing
    // them after records each with its bytes.
    let before = set_websites(Some(list.to_vec()));
    engine.proxy.close_open(CLOSE_GRACE).await;
    let _ = engine.take_requests();
    engine.follow_targets();
    engine.page_hosts = Some(HashSet::new());
    let out = match (&call, &url) {
        (SideCall::Fetch { headers, .. }, Some(url)) => engine.fetch_in_side_tab(&page, url, headers).await,
        (SideCall::Read { capture, more }, _) => engine.read_in_side_tab(&page, *capture, *more).await,
        (SideCall::Fetch { .. }, None) => unreachable!("a fetch's url is checked above"),
    };
    // The list goes back before the connections close, so none opened under
    // this call's list outlives it. What they sent is this call's alone,
    // not a scope's that may be held beside it.
    set_websites(before);
    engine.proxy.close_open(CLOSE_GRACE).await;
    engine.follow_targets();
    let sent: Vec<Request> = engine.proxy.take_requests().into_iter().filter(|r| engine.pages_asked(r)).collect();
    engine.last_used = Instant::now();
    out.map(|v| (v, sent))
}

/// Put the cookies of a sign-in the server already holds into the browser,
/// for `url`'s website: each that the browser does not have, or every one
/// with `replace`. Entries are the Mac app's cookie jar (`name`, `value`,
/// and `domain`, `path`, `expires`, `httpOnly`, `secure` when it kept
/// them). Answers how many were set.
pub async fn seed_cookies(url: &str, cookies: &[Value], replace: bool, list: &[String]) -> Result<usize, String> {
    let url = checked_url(url)?;
    let host = url::Url::parse(&url).ok().and_then(|p| p.host_str().map(str::to_string)).unwrap_or_default();
    if !crate::egress::policy::website_allowed(&host, list) {
        return Err(format!("{host} is not one of the websites this skill may use."));
    }
    let mut slot = ENGINE.lock().await;
    let engine = engine(&mut slot).await?;
    let had = engine.cdp.send(None, "Storage.getCookies", json!({})).await?;
    let have: HashSet<String> = had["cookies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["domain"].as_str().is_some_and(|d| crate::egress::policy::website_allowed(d.trim_start_matches('.'), &[host.clone()]) || crate::egress::policy::website_allowed(&host, &[d.trim_start_matches('.').to_string()])))
        .filter_map(|c| c["name"].as_str().map(str::to_string))
        .collect();
    let mut set = Vec::new();
    for c in cookies {
        let (Some(name), Some(value)) = (c["name"].as_str(), c["value"].as_str()) else { continue };
        if !replace && have.contains(name) {
            continue;
        }
        let domain = c["domain"].as_str().map(|d| d.trim_start_matches('.').to_string()).unwrap_or_else(|| host.clone());
        if !crate::egress::policy::website_allowed(&domain, list) {
            continue;
        }
        // The jar does not keep which cookies were host-only (the Mac app's
        // `JarCookie`), so a `__Host-` cookie is, as its name requires, and
        // the rest are domain cookies.
        let host_only = name.starts_with("__Host-");
        let path = if host_only { "/" } else { c["path"].as_str().unwrap_or("/") };
        let flag = |snake: &str, camel: &str| c[snake].as_bool().or(c[camel].as_bool());
        let mut cookie = json!({
            "name": name,
            "value": value,
            "path": path,
            "secure": host_only || flag("secure", "secure").unwrap_or(true),
            // A cookie the site marked HttpOnly stays out of reach of the
            // page's scripts. One the jar says nothing about stays readable:
            // a page echoes some back, as Instagram does its `csrftoken`.
            "httpOnly": flag("http_only", "httpOnly").unwrap_or(false),
        });
        if host_only {
            cookie["url"] = json!(format!("https://{domain}/"));
        } else {
            cookie["domain"] = json!(format!(".{domain}"));
        }
        if let Some(same) = c["same_site"].as_str().or(c["sameSite"].as_str()).filter(|s| ["Strict", "Lax", "None"].contains(s)) {
            cookie["sameSite"] = json!(same);
        }
        if let Some(exp) = c["expires"].as_f64().filter(|e| *e > 0.0) {
            cookie["expires"] = json!(exp);
        }
        set.push(cookie);
    }
    if !set.is_empty() {
        engine.cdp.send(None, "Storage.setCookies", json!({ "cookies": set })).await?;
    }
    Ok(set.len())
}

/// The browser's sign-in to a website: its cookies for `url`'s host and for
/// `domains`, in the jar shape the app's connect form sends
/// (`credentials::jar`), and the browser's user agent. The server keeps them
/// as a source's credential when the owner signed in here
/// (`api::source_auth::browser_signin_handler`); they are never sent to the
/// app.
pub async fn site_session(url: &str, domains: &[String]) -> Result<(Vec<Value>, Option<String>), String> {
    let url = checked_url(url)?;
    let host = url::Url::parse(&url).ok().and_then(|p| p.host_str().map(str::to_string)).unwrap_or_default();
    let mut sites: Vec<String> = vec![host];
    sites.extend(domains.iter().cloned());
    let mut slot = ENGINE.lock().await;
    let engine = engine(&mut slot).await?;
    let had = engine.cdp.send(None, "Storage.getCookies", json!({})).await?;
    let jar = had["cookies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| {
            let d = c["domain"].as_str().unwrap_or("").trim_start_matches('.');
            crate::egress::policy::website_allowed(d, &sites) || sites.iter().any(|s| crate::egress::policy::website_allowed(s, &[d.to_string()]))
        })
        .map(|c| {
            json!({
                "name": c["name"],
                "value": c["value"],
                "domain": c["domain"].as_str().map(|d| d.trim_start_matches('.')),
                "path": c["path"],
                // A session cookie reports -1.
                "expires": c["expires"].as_f64().filter(|e| *e > 0.0).map(|e| e as i64),
                "secure": c["secure"],
                "http_only": c["httpOnly"],
                "same_site": c["sameSite"],
            })
        })
        .collect();
    let agent = engine
        .cdp
        .send(None, "Browser.getVersion", json!({}))
        .await
        .ok()
        .and_then(|v| v["userAgent"].as_str().map(str::to_string));
    Ok((jar, agent))
}

/// Close the side tabs skill programs used.
pub async fn close_side_tabs() {
    let mut slot = ENGINE.lock().await;
    let Some(engine) = slot.as_mut() else { return };
    let closed = !engine.side_tabs.is_empty();
    for (_, (target, _)) in engine.side_tabs.drain() {
        if let Err(e) = engine.cdp.send(None, "Target.closeTarget", json!({ "targetId": target })).await {
            tracing::debug!(error = %e, "browser: a side tab was already gone");
        }
    }
    // A side tab may have been in front; the live view shows the assistant's
    // tab again.
    if let (true, Some(tab)) = (closed, engine.pages.last()) {
        let _ = engine.cdp.send(None, "Target.activateTarget", json!({ "targetId": tab })).await;
    }
}

/// The proxy's refusals for hosts a page asked for. Chrome's own requests,
/// such as fetching its components on a new profile, are not the page's and
/// would read as something the site did. When request events were lost
/// every refusal counts, since one of them may be the page's.
fn page_refusals(requests: Vec<crate::egress::Request>, page_hosts: Option<&HashSet<String>>) -> Vec<crate::egress::Request> {
    requests
        .into_iter()
        .filter(|r| r.refused.is_some())
        .filter(|r| page_hosts.is_none_or(|hosts| hosts.contains(&r.host)))
        .collect()
}

/// Say what the proxy refused during a step, or the step reads as if the
/// page simply did nothing. For `open` a refusal is the answer; for anything
/// else it is a note on the result.
fn with_refusals(op: &str, out: Result<Value, String>, refused: &[crate::egress::Request]) -> Result<Value, String> {
    let Some(first) = refused.first() else { return out };
    let why = first.refused.as_deref().unwrap_or("refused");
    let said = format!("The browser on the server refused {}: {why}", first.host);
    match out {
        Err(_) if op == "open" => Err(said),
        Ok(mut v) if v.is_object() && v.get("note").is_none() => {
            v["note"] = json!(format!("The page tried to load something the browser refuses. {said}"));
            Ok(v)
        }
        other => other,
    }
}

const INSTALLING: &str = "The browser on the server is being downloaded (about 150 MB). Try again in a \
     minute or two, and tell the owner if it still is not ready.";

/// Stop the browser after [`IDLE_STOP`] without a call. One watcher at a
/// time: it watches whichever browser is running, across restarts, and ends
/// when none is.
fn watch_idle() {
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    tokio::spawn(async {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            let mut slot = ENGINE.lock().await;
            let stop = match slot.as_ref() {
                None => true,
                Some(e) => {
                    e.cdp.is_closed()
                        || (e.last_used.elapsed() >= IDLE_STOP && view::VIEWERS.load(Ordering::SeqCst) == 0)
                }
            };
            if stop {
                if let Some(mut e) = slot.take() {
                    e.stop().await;
                    tracing::info!("browser: stopped after being idle");
                }
                // Cleared while the engine lock is held, so a start that
                // follows finds no watcher and starts one.
                WATCHING.store(false, Ordering::SeqCst);
                return;
            }
        }
    });
}

/// Answer each dialog a page opens, the way the Mac app's browser does with
/// no one to ask: an alert and a "leave this page?" go ahead, a confirm and a
/// prompt are cancelled. A dialog left open blocks every later step on that
/// page. Ends when the browser does.
fn answer_dialogs(cdp: std::sync::Weak<Cdp>, mut events: broadcast::Receiver<cdp::Event>) {
    tokio::spawn(async move {
        loop {
            let ev = match events.recv().await {
                Ok(ev) => ev,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return,
            };
            if ev["method"] != "Page.javascriptDialogOpening" {
                continue;
            }
            let Some(cdp) = cdp.upgrade() else { return };
            let accept = matches!(ev["params"]["type"].as_str(), Some("alert" | "beforeunload"));
            let session = ev["sessionId"].as_str();
            if let Err(e) = cdp.send(session, "Page.handleJavaScriptDialog", json!({ "accept": accept })).await {
                tracing::warn!(error = %e, "browser: could not answer a page's dialog");
            }
        }
    });
}

impl Engine {
    async fn start() -> Result<Self, String> {
        if !can_run() {
            return Err("This server cannot run a browser: it needs Linux with systemd, Xvfb and a supported processor.".into());
        }
        let dir = install::ensure().await.map_err(|e| format!("The browser on the server could not be set up: {e}"))?;
        // A unit left by a server that stopped without stopping it.
        crate::sandbox::stop_unit(UNIT).await;
        let mut grant = crate::egress::Grant::new();
        grant.websites = Some(websites().clone());
        let proxy = crate::skill_runner::sandboxed::start_proxy(UNIT, grant)
            .map_err(|e| format!("The browser's network could not start: {e}"))?;
        let policies = write_policies().map_err(|e| format!("The browser's policies could not be written: {e}"))?;
        let gpu = render_node();
        let unit = browser_unit(&dir, &policies, proxy.path(), gpu.as_ref());
        let sandbox = unit.sandbox().ok_or("The sandbox the browser runs in is not available on this server.")?;
        let argv = vec!["/bin/bash".to_string(), "-c".to_string(), launch_script(gpu.is_some())];
        let tz = TIMEZONE.lock().ok().and_then(|t| t.clone());
        let env: Vec<(&str, &str)> = tz.as_deref().map(|t| vec![("TZ", t)]).unwrap_or_default();
        let mut cmd = sandbox.command(&argv, &env).ok_or("The sandbox the browser runs in is not available on this server.")?;
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        let mut running = sandbox.spawn(cmd).map_err(|e| format!("The browser could not start: {e}"))?;
        let stdin = running.child.stdin.take().ok_or("The browser's pipe could not be opened.")?;
        let stdout = running.child.stdout.take().ok_or("The browser's pipe could not be opened.")?;
        // Chrome's last lines, kept to explain a start that fails: a missing
        // library or a display that did not come up says so only here.
        let tail: Arc<Mutex<VecDeque<String>>> = Arc::default();
        if let Some(stderr) = running.child.stderr.take() {
            let tail = tail.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    tracing::debug!(target: "virtues::chromium::chrome", "{line}");
                    if let Ok(mut t) = tail.lock() {
                        if t.len() == 8 {
                            t.pop_front();
                        }
                        t.push_back(line);
                    }
                }
            });
        }
        let cdp = Arc::new(Cdp::new(stdin, stdout));
        let events = cdp.events();
        answer_dialogs(Arc::downgrade(&cdp), cdp.events());
        let mut engine = Self {
            cdp,
            running,
            proxy,
            events,
            pages: Vec::new(),
            sessions: HashMap::new(),
            page_hosts: Some(HashSet::new()),
            targets_stale: false,
            side_tabs: HashMap::new(),
            last_used: Instant::now(),
        };
        let version = engine.cdp.send(None, "Browser.getVersion", json!({})).await;
        if let Err(e) = version {
            engine.stop().await;
            let said = tail.lock().map(|t| t.iter().cloned().collect::<Vec<_>>().join("\n")).unwrap_or_default();
            tracing::warn!(error = %e, chrome = %said, "browser: did not start");
            let said = if said.is_empty() { String::new() } else { format!(" Chrome said:\n{said}") };
            return Err(format!("The browser on the server did not start: {e}{said}"));
        }
        // Reports every page that exists now as created, then each new one.
        engine.cdp.send(None, "Target.setDiscoverTargets", json!({ "discover": true })).await?;
        tracing::info!(version = %install::version(), "browser: started");
        Ok(engine)
    }

    async fn stop(&mut self) {
        crate::sandbox::stop_unit(UNIT).await;
        self.running.kill().await;
    }

    /// Follow the targets and requests Chrome reported since the last read.
    /// Lost events mark the target list stale for [`Self::active`].
    fn follow_targets(&mut self) {
        loop {
            match self.events.try_recv() {
                Ok(ev) => {
                    let info = &ev["params"]["targetInfo"];
                    match ev["method"].as_str() {
                        Some("Network.requestWillBeSent") => {
                            if let (Some(hosts), Some(host)) = (self.page_hosts.as_mut(), ev["params"]["host"].as_str()) {
                                hosts.insert(host.to_string());
                            }
                        }
                        Some("Target.targetCreated") if info["type"] == "page" => {
                            if let Some(id) = info["targetId"].as_str() {
                                if !self.pages.iter().any(|p| p == id) && !self.is_side_tab(id) {
                                    self.pages.push(id.to_string());
                                }
                            }
                        }
                        Some("Target.targetDestroyed") => {
                            if let Some(id) = ev["params"]["targetId"].as_str() {
                                self.pages.retain(|p| p != id);
                                self.sessions.remove(id);
                                self.side_tabs.retain(|_, (t, _)| t != id);
                            }
                        }
                        Some("Target.detachedFromTarget") => {
                            if let Some(s) = ev["params"]["sessionId"].as_str() {
                                self.sessions.retain(|_, v| v != s);
                            }
                        }
                        _ => {}
                    }
                }
                Err(broadcast::error::TryRecvError::Lagged(_)) => {
                    self.targets_stale = true;
                    self.page_hosts = None;
                }
                Err(_) => return,
            }
        }
    }

    /// The active page and its session, attaching to it the first time and
    /// opening a blank one when every tab has closed.
    async fn active(&mut self) -> Result<(String, String), String> {
        self.follow_targets();
        if std::mem::take(&mut self.targets_stale) {
            // Events were lost: rebuild the list from Chrome, keeping the
            // order of the pages already known.
            let all = self.cdp.send(None, "Target.getTargets", json!({})).await?;
            let live: Vec<String> = all["targetInfos"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|t| t["type"] == "page")
                .filter_map(|t| t["targetId"].as_str().map(str::to_string))
                .filter(|id| !self.is_side_tab(id))
                .collect();
            self.pages.retain(|p| live.contains(p));
            for id in live {
                if !self.pages.contains(&id) {
                    self.pages.push(id);
                }
            }
            self.sessions.retain(|t, _| self.pages.contains(t));
        }
        if self.pages.is_empty() {
            let made = self.cdp.send(None, "Target.createTarget", json!({ "url": "about:blank" })).await?;
            let id = made["targetId"].as_str().ok_or("The browser opened no tab.")?.to_string();
            self.pages.push(id);
        }
        let target = self.pages.last().expect("not empty").clone();
        if let Some(session) = self.sessions.get(&target) {
            return Ok((target, session.clone()));
        }
        let attached = self
            .cdp
            .send(None, "Target.attachToTarget", json!({ "targetId": target, "flatten": true }))
            .await?;
        let session = attached["sessionId"].as_str().ok_or("The browser could not attach to its tab.")?.to_string();
        // Bring it forward, so the live view shows the tab the assistant uses.
        let _ = self.cdp.send(None, "Target.activateTarget", json!({ "targetId": target })).await;
        // Request events tell the page's own requests from Chrome's, and
        // page events carry the dialogs `answer_dialogs` answers.
        self.cdp.send(Some(&session), "Network.enable", json!({})).await?;
        self.cdp.send(Some(&session), "Page.enable", json!({})).await?;
        // A tab opened during a skill's task, such as a popup, does not
        // read the cache either (`Scope::new`).
        if websites().read().is_ok_and(|w| w.is_some()) {
            self.cdp.send(Some(&session), "Network.setCacheDisabled", json!({ "cacheDisabled": true })).await?;
        }
        self.sessions.insert(target.clone(), session.clone());
        Ok((target, session))
    }

    /// The active tab for the live view's input. Watching counts as use.
    async fn view_target(&mut self) -> Result<(Arc<Cdp>, String), String> {
        self.last_used = Instant::now();
        self.follow_targets();
        let (_, session) = self.active().await?;
        Ok((self.cdp.clone(), session))
    }

    fn is_side_tab(&self, id: &str) -> bool {
        self.side_tabs.values().any(|(t, _)| t == id)
    }

    /// Make a request from a side tab on `page`'s website, opening the
    /// tab or loading `page` in it first when it is not on that website.
    async fn fetch_in_side_tab(&mut self, page: &str, url: &str, headers: &Value) -> Result<Value, String> {
        let origin = url::Url::parse(page).map_err(|e| e.to_string())?.origin().ascii_serialization();
        let (target, session) = self.side_tab(&origin).await?;
        self.show_side_tab(&target).await;
        let tab = Page { cdp: &self.cdp, session: &session, frame: &target };
        let at = tab.url().await?;
        let on_site = url::Url::parse(&at).is_ok_and(|u| u.origin().ascii_serialization() == origin);
        if !on_site {
            tab.open(page).await?;
        }
        let mut out = tab.fetch(url, headers).await?;
        out["page_url"] = json!(tab.url().await?);
        Ok(out)
    }

    async fn read_in_side_tab(&mut self, page: &str, capture: Option<&str>, more: bool) -> Result<Value, String> {
        let origin = url::Url::parse(page).map_err(|e| e.to_string())?.origin().ascii_serialization();
        let (target, session) = self.side_tab(&origin).await?;
        self.show_side_tab(&target).await;
        // Listening starts before the page is touched, so its first
        // responses are not missed.
        let kept: Arc<Mutex<Captures>> = Arc::default();
        let listener = capture.map(|c| {
            tokio::spawn(capture_responses(self.cdp.events(), session.clone(), c.to_string(), kept.clone()))
        });
        let tab = Page { cdp: &self.cdp, session: &session, frame: &target };
        let acted = if more {
            tab.read_on().await
        } else {
            match tab.open(page).await {
                Ok(_) => tab.linger().await,
                Err(e) => Err(e),
            }
        };
        if let Some(listener) = listener {
            // A page often asks a moment after it settles: wait until the
            // responses have been quiet for a while, or a little longer when
            // none came.
            let waited = Instant::now();
            loop {
                let last = kept.lock().ok().and_then(|k| k.last);
                let settled = match last {
                    Some(at) => at.elapsed() >= Duration::from_millis(1_500),
                    None => waited.elapsed() >= Duration::from_secs(4),
                };
                if settled || waited.elapsed() >= CAPTURE_WAIT {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            listener.abort();
        }
        acted?;
        let seen = kept.lock().map(|mut k| std::mem::take(&mut k.seen)).unwrap_or_default();
        let mut responses = Vec::new();
        for (id, url, status) in seen {
            let (body, truncated) = tab.response_body(&id).await?;
            responses.push(json!({ "url": url, "status": status, "body": body, "truncated": truncated }));
        }
        Ok(json!({ "page_url": tab.url().await?, "responses": responses }))
    }

    /// Put a side tab in front while nobody watches the live view, so the
    /// website's page is visible, as a page a person reads is. While someone
    /// watches, the tab stays behind the one the viewer is using.
    async fn show_side_tab(&self, target: &str) {
        if view::VIEWERS.load(Ordering::Relaxed) > 0 {
            return;
        }
        if let Err(e) = self.cdp.send(None, "Target.activateTarget", json!({ "targetId": target })).await {
            tracing::debug!(error = %e, "browser: could not bring a side tab forward");
        }
    }

    /// The side tab for `origin`, opened behind the active tab when there is
    /// none.
    async fn side_tab(&mut self, origin: &str) -> Result<(String, String), String> {
        Ok(match self.side_tabs.get(origin) {
            Some(t) => t.clone(),
            None => {
                let made = self
                    .cdp
                    .send(None, "Target.createTarget", json!({ "url": "about:blank", "background": true }))
                    .await?;
                let target = made["targetId"].as_str().ok_or("The browser opened no tab.")?.to_string();
                self.pages.retain(|p| p != &target);
                match self.attach_side_tab(&target).await {
                    Ok(session) => {
                        self.side_tabs.insert(origin.to_string(), (target.clone(), session.clone()));
                        (target, session)
                    }
                    Err(e) => {
                        // Left open, the tab would be taken for the
                        // assistant's own when its creation is reported.
                        let _ = self.cdp.send(None, "Target.closeTarget", json!({ "targetId": target })).await;
                        return Err(e);
                    }
                }
            }
        })
    }

    async fn attach_side_tab(&self, target: &str) -> Result<String, String> {
        let attached = self
            .cdp
            .send(None, "Target.attachToTarget", json!({ "targetId": target, "flatten": true }))
            .await?;
        let session = attached["sessionId"].as_str().ok_or("The browser could not attach to its tab.")?.to_string();
        self.cdp.send(Some(&session), "Network.enable", json!({})).await?;
        self.cdp.send(Some(&session), "Page.enable", json!({})).await?;
        Ok(session)
    }

    /// One blank tab that does not read the cache, for a skill's task: what
    /// an earlier task left open or cached is not the run's to read.
    async fn fresh_start(&mut self) -> Result<(), String> {
        self.follow_targets();
        let made = self.cdp.send(None, "Target.createTarget", json!({ "url": "about:blank" })).await?;
        let fresh = made["targetId"].as_str().ok_or("The browser opened no tab.")?.to_string();
        // The new tab first: closing a window's last tab can end Chrome.
        let old: Vec<String> = self
            .pages
            .drain(..)
            .chain(self.side_tabs.drain().map(|(_, (t, _))| t))
            .filter(|t| t != &fresh)
            .collect();
        self.sessions.clear();
        self.pages.push(fresh);
        for target in old {
            if let Err(e) = self.cdp.send(None, "Target.closeTarget", json!({ "targetId": target })).await {
                tracing::debug!(error = %e, "browser: a tab was already gone");
            }
        }
        // Attached under the task's list, so it does not read the cache.
        self.active().await?;
        Ok(())
    }

    async fn perform(&mut self, op: &str, args: &Value) -> Result<Value, String> {
        let arg = |k: &str| args.get(k).and_then(|v| v.as_str()).map(str::to_string);
        let url = if op == "open" { Some(checked_url(&arg("url").ok_or("`url` is required")?)?) } else { None };
        // Refused here as well as at the proxy: a page in the cache would
        // load with no request to refuse.
        if let (Some(u), Some(list)) = (&url, websites().read().ok().and_then(|w| w.clone())) {
            let host = url::Url::parse(u).ok().and_then(|p| p.host_str().map(str::to_string)).unwrap_or_default();
            if !crate::egress::policy::website_allowed(&host, &list) {
                return Err(format!("{host} is not one of the websites this task may use ({}).", list.join(", ")));
            }
        }
        let (target, session) = self.active().await?;
        let page = Page { cdp: &self.cdp, session: &session, frame: &target };
        match op {
            "open" => {
                let out = page.open(url.as_deref().expect("checked above")).await;
                if out.is_err() {
                    // Chrome leaves its own error page in the tab, and the
                    // next snapshot would describe that page as the site.
                    let _ = page.open("about:blank").await;
                }
                out
            }
            "snapshot" => page.snapshot(arg("ref"), args.get("depth").and_then(|v| v.as_u64())).await,
            "click" => page.click(&arg("ref").ok_or("`ref` is required")?).await,
            "type" => {
                let text = arg("text").ok_or("`text` is required")?;
                let submit = args.get("submit").and_then(|v| v.as_bool()) == Some(true);
                page.type_text(&text, arg("ref").as_deref(), submit).await
            }
            "press" => {
                page.press(&arg("key").ok_or("`key` is required")?).await?;
                tokio::time::sleep(Duration::from_millis(500)).await;
                Ok(json!({ "pressed": true, "url": page.url().await? }))
            }
            "scroll" => {
                let up = arg("direction").as_deref() == Some("up");
                let px = args.get("pixels").and_then(|v| v.as_f64()).unwrap_or(800.0).clamp(100.0, 4000.0);
                page.scroll(if up { -px } else { px }).await
            }
            "screenshot" => page.screenshot().await,
            other => Err(format!("unknown browser operation `{other}`")),
        }
    }
}

/// An address the browser may be asked to open: http or https and a host
/// name the egress proxy accepts. The proxy checks where the name resolves.
fn checked_url(url: &str) -> Result<String, String> {
    let parsed = url::Url::parse(url).map_err(|_| format!("`{url}` is not a URL"))?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err("Only http and https pages can be opened.".into());
    }
    let host = parsed.host_str().ok_or_else(|| format!("`{url}` has no host"))?;
    let local = host.ends_with(".local") || host == "localhost" || host.ends_with(".localhost");
    if local {
        return Err("The browser on the server opens public websites only, not local addresses.".into());
    }
    crate::egress::policy::check_host(host).map_err(|why| format!("The browser on the server opens public websites by name only. {why}"))?;
    Ok(parsed.to_string())
}

/// The browser's unit: the sandbox's boundary with what Chrome's own sandbox
/// needs added (see the module comment), its profile in a state directory,
/// and the egress proxy as its only network.
/// The server's GPU, as the device node Chrome draws on and the group that
/// may open it. A browser without one has no WebGL, which a page reads as a
/// machine no person browses on.
#[derive(Debug, Clone, PartialEq)]
struct RenderNode {
    path: PathBuf,
    gid: u32,
}

/// The first render node under `/dev/dri`, or `None` on a server without a
/// GPU, where the browser runs as it did before.
fn render_node() -> Option<RenderNode> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let mut nodes: Vec<PathBuf> = std::fs::read_dir("/dev/dri")
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("renderD")))
            .collect();
        nodes.sort();
        let path = nodes.into_iter().next()?;
        let gid = std::fs::metadata(&path).ok()?.gid();
        Some(RenderNode { path, gid })
    }
    #[cfg(not(unix))]
    None
}

fn browser_unit(chrome_dir: &Path, policies: &Path, egress: &Path, gpu: Option<&RenderNode>) -> Unit {
    let mut binds = vec![
        Bind { host: chrome_dir.to_path_buf(), inside: CHROME_INSIDE.into(), writable: false },
        Bind { host: policies.to_path_buf(), inside: POLICIES_INSIDE.into(), writable: false },
    ];
    let mut extra = vec![
        format!("StateDirectory={UNIT}"),
        "RestrictNamespaces=user pid net".into(),
        "SystemCallFilter=chroot".into(),
        "TasksMax=512".into(),
        "MemoryHigh=1G".into(),
        "CPUWeight=50".into(),
        "Nice=5".into(),
    ];
    if let Some(gpu) = gpu {
        // `/dev` stays private: the one node is bound in, the device
        // allow-list lets it be opened, and the throwaway uid joins the
        // node's group.
        let node = gpu.path.display().to_string();
        binds.push(Bind { host: gpu.path.clone(), inside: node.clone(), writable: true });
        extra.push(format!("DeviceAllow={node} rw"));
        extra.push(format!("SupplementaryGroups={}", gpu.gid));
    }
    Unit {
        timeout_secs: 0,
        memory_max: "1200M",
        working_directory: "/tmp",
        binds,
        egress: Some(egress.to_path_buf()),
        name: Some(UNIT),
        cpu_percent: 200,
        extra,
        ..Unit::default()
    }
}

/// Start the virtual display, wait for its socket, and run Chrome on it with
/// the DevTools pipe on descriptors 3 and 4: the unit's stdin and stdout.
/// Chrome's own output goes to stderr. With `gpu`, Chrome draws through
/// Vulkan on the unit's render node. `CHROME_VERSION_EXTRA` is what the
/// package's own `google-chrome` script sets, and how Chrome knows it is the
/// stable channel.
fn launch_script(gpu: bool) -> String {
    let mut flags = vec![
        "--remote-debugging-pipe".to_string(),
        format!("--user-data-dir={STATE_INSIDE}/profile"),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--password-store=basic".into(),
        format!("--proxy-server=http://127.0.0.1:{}", crate::sandbox::BRIDGE_PORT),
        // Chrome sends loopback around a proxy unless told not to; through
        // the proxy it is refused.
        "--proxy-bypass-list=<-loopback>".into(),
        // Chrome's own traffic: field trials, translation, component and
        // Safe Browsing list updates. Through the proxy it would read as the
        // page's, and it is calls to Google the owner did not ask for.
        "--disable-background-networking".into(),
        "--disable-component-update".into(),
        "--disable-default-apps".into(),
        "--disable-features=OptimizationHints,OptimizationGuideModelDownloading,MediaRouter,Translate,AutofillServerCommunication".into(),
        "--disable-field-trial-config".into(),
        "--disable-sync".into(),
        "--metrics-recording-only".into(),
        "--disable-breakpad".into(),
        "--no-pings".into(),
        "--disable-dev-shm-usage".into(),
        // The DevTools pipe alone sets `navigator.webdriver`, which every
        // page can read as "a program drives this browser".
        "--disable-blink-features=AutomationControlled".into(),
        // An ordinary window filling the display: a kiosk window has no
        // tab strip or toolbar, so a page sees its window and its viewport
        // as one size, which no person's browser shows.
        "--window-position=0,0".into(),
        format!("--window-size={WIDTH},{HEIGHT}"),
    ];
    if gpu {
        flags.extend(["--use-angle=vulkan".into(), "--enable-features=Vulkan".into()]);
    }
    flags.push("about:blank".into());
    format!(
        "{XVFB} :0 -screen 0 {WIDTH}x{HEIGHT}x24 -nolisten tcp >/dev/null 2>&1 &\n\
         for i in $(seq 100); do [ -S /tmp/.X11-unix/X0 ] && break; sleep 0.05; done\n\
         export DISPLAY=:0\n\
         export CHROME_VERSION_EXTRA=stable\n\
         exec {CHROME_INSIDE}/chrome {} 3<&0 4>&1 1>&2",
        // Quoted, because `<-loopback>` would read as a redirection.
        flags.iter().map(|f| format!("'{f}'")).collect::<Vec<_>>().join(" ")
    )
}

/// One request to a skill program's socket and its answer, for `dev_check`.
#[cfg(debug_assertions)]
async fn socket_ask(path: &std::path::Path, req: &Value) -> Value {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let Ok(mut s) = tokio::net::UnixStream::connect(path).await else { return json!({ "error": "no socket" }) };
    let _ = s.write_all(format!("{req}\n").as_bytes()).await;
    let mut line = String::new();
    let _ = tokio::io::BufReader::new(s).read_line(&mut line).await;
    serde_json::from_str(&line).unwrap_or(Value::Null)
}

/// `virtues browser-check <url>`, in a debug build only: start the browser,
/// run every operation once against `url`, try a local address, and stop.
/// Prints each step's answer, with pictures shortened. For trying the engine
/// on a machine without the rest of a server.
#[cfg(debug_assertions)]
pub async fn dev_check(url: &str) -> i32 {
    let short = |v: &Value| {
        let mut v = v.clone();
        if let Some(j) = v.get("jpeg_base64").and_then(Value::as_str).map(str::len) {
            v["jpeg_base64"] = json!(format!("<{j} base64 chars>"));
        }
        if let Some(o) = v.get("outline").and_then(Value::as_str).map(str::to_string) {
            v["outline"] = json!(o.chars().take(600).collect::<String>());
        }
        v
    };
    let steps: Vec<(&str, Value)> = vec![
        ("open", json!({ "url": url })),
        ("snapshot", json!({})),
        ("scroll", json!({ "direction": "down" })),
        ("screenshot", json!({})),
        ("press", json!({ "key": "Tab" })),
        ("open", json!({ "url": "http://127.0.0.1:8000/" })),
        ("open", json!({ "url": "https://localtest.me/" })),
        // A public name that resolves to a LAN address.
        ("open", json!({ "url": "http://192-168-1-1.nip.io/" })),
        ("snapshot", json!({})),
        ("handoff", json!({ "reason": "test" })),
    ];
    let mut failed = 0;
    for (op, args) in steps {
        let started = Instant::now();
        // A handoff where a live view can be shown waits for a viewer; the
        // check moves on after a while.
        let out = tokio::time::timeout(Duration::from_secs(20), run_op(op, &args))
            .await
            .unwrap_or_else(|_| Err("no answer in 20 seconds".into()));
        let ms = started.elapsed().as_millis();
        match &out {
            Ok(v) => {
                if let (Some(path), Some(jpeg)) = (std::env::var_os("VIRTUES_BROWSER_CHECK_SHOT"), v["jpeg_base64"].as_str()) {
                    use base64::Engine as _;
                    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(jpeg) {
                        let _ = std::fs::write(path, bytes);
                    }
                }
                println!("{op} ({ms} ms): {}", short(v));
            }
            Err(e) => {
                failed += 1;
                println!("{op} ({ms} ms) refused: {e}");
            }
        }
    }
    // A page that opens a confirm dialog: the next step still answers.
    if run_op("open", &json!({ "url": url })).await.is_ok() {
        let fired = {
            let mut slot = ENGINE.lock().await;
            match slot.as_mut() {
                Some(engine) => match engine.active().await {
                    Ok((_, session)) => engine
                        .cdp
                        .send(Some(&session), "Runtime.evaluate", json!({ "expression": "setTimeout(() => confirm('Delete it?'), 0); 1" }))
                        .await
                        .map(|_| ()),
                    Err(e) => Err(e),
                },
                None => Err("no browser".into()),
            }
        };
        tokio::time::sleep(Duration::from_millis(500)).await;
        let started = Instant::now();
        match (fired, run_op("snapshot", &json!({})).await) {
            (Ok(()), Ok(v)) => println!("snapshot after a dialog ({} ms): {}", started.elapsed().as_millis(), short(&v)),
            (Err(e), _) => println!("could not open a dialog: {e}"),
            (_, Err(e)) => println!("snapshot after a dialog refused: {e}"),
        }
    }
    // The first link in the outline, if there is one, clicked.
    if let Ok(snap) = run_op("snapshot", &json!({})).await {
        let outline = snap["outline"].as_str().unwrap_or_default();
        if let Some(r) = outline.split("[ref=").nth(1).and_then(|rest| rest.split(']').next()) {
            match run_op("click", &json!({ "ref": r })).await {
                Ok(v) => println!("click {r}: {}", short(&v)),
                Err(e) => println!("click {r} refused: {e}"),
            }
        }
    }
    // A skill program's socket, held to the page's own website. The
    // invented cookie shows the seed, and the request to another website is
    // refused.
    let site = url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
    let jar = json!({ "secrets": { "jar": [{ "name": "virtues_check", "value": "x", "domain": site }] } });
    // `VIRTUES_CHECK_WEBSITES` adds websites the page loads from, and
    // `VIRTUES_CHECK_CAPTURE` / `VIRTUES_CHECK_CAPTURE_MORE` say what the two
    // reads keep: on opening the page, and further down it.
    let mut sites = vec![site.clone()];
    sites.extend(std::env::var("VIRTUES_CHECK_WEBSITES").unwrap_or_default().split_whitespace().map(str::to_string));
    let capture = std::env::var("VIRTUES_CHECK_CAPTURE").unwrap_or_else(|_| "/".into());
    let capture_more = std::env::var("VIRTUES_CHECK_CAPTURE_MORE").unwrap_or_else(|_| capture.clone());
    match run_socket::RunSocket::start(sites, Some(jar)) {
        Ok(sock) => {
            for req in [
                json!({ "op": "seed", "page": url, "replace": false }),
                json!({ "op": "fetch", "page": url, "url": url, "headers": { "accept": "text/html", "x-check": "{cookie:virtues_check}" } }),
                json!({ "op": "fetch", "page": url, "url": "https://www.iana.org/" }),
                json!({ "op": "read", "page": url, "capture": capture }),
                json!({ "op": "read", "page": url, "capture": capture_more, "more": true }),
            ] {
                let started = Instant::now();
                let answer = socket_ask(sock.path(), &req).await;
                let mut shown = answer.clone();
                if let Some(b) = shown["ok"]["body"].as_str().map(|b| b.chars().count()) {
                    shown["ok"]["body"] = json!(format!("<{b} chars>"));
                }
                if let Some(rs) = shown["ok"]["responses"].as_array_mut() {
                    let n = rs.len();
                    for r in rs.iter_mut() {
                        let b = r["body"].as_str().map_or(0, |b| b.chars().count());
                        r["body"] = json!(format!("<{b} chars>"));
                    }
                    rs.truncate(3);
                    shown["ok"]["kept"] = json!(n);
                }
                println!("socket {} ({} ms): {shown}", req["op"], started.elapsed().as_millis());
            }
            let sent = sock.finish().await;
            println!("socket run sent: {:?}", sent.iter().map(|r| (&r.host, r.refused.is_some())).collect::<Vec<_>>());
        }
        Err(e) => println!("socket did not start: {e}"),
    }
    if let Ok(ig) = std::env::var("VIRTUES_CHECK_INSTAGRAM") {
        // Signed out, on purpose: what the saves endpoint answers a tab
        // with no session.
        let list = vec!["instagram.com".to_string(), "cdninstagram.com".to_string(), "fbcdn.net".to_string()];
        let headers = json!({ "x-ig-app-id": "936619743392459", "x-csrftoken": "{cookie:csrftoken}", "x-ig-www-claim": "{sessionStorage:www-claim-v2}" });
        match fetch("https://www.instagram.com/", &ig, &headers, &list).await {
            Ok((mut v, sent)) => {
                if let Some(b) = v["body"].as_str().map(|b| b.chars().take(200).collect::<String>()) {
                    v["body"] = json!(b);
                }
                let refused: Vec<&String> = sent.iter().filter(|r| r.refused.is_some()).map(|r| &r.host).collect();
                println!("instagram signed out: {v}\n  {} requests, refused: {refused:?}", sent.len());
            }
            Err(e) => println!("instagram signed out refused: {e}"),
        }
        close_side_tabs().await;
    }
    if let Some(mut e) = ENGINE.lock().await.take() {
        e.stop().await;
    }
    println!("{failed} steps refused (four are meant to be)");
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_unit_keeps_the_sandbox_boundary() {
        let props = browser_unit(Path::new("/b/chrome"), Path::new("/b/policies"), Path::new("/e/browser.sock"), None).properties();
        for must in [
            "DynamicUser=yes",
            "PrivateNetwork=yes",
            "ProtectSystem=strict",
            "NoNewPrivileges=yes",
            "InaccessiblePaths=-/var/lib/virtues",
            "BindReadOnlyPaths=/b/chrome:/opt/chrome",
            "BindReadOnlyPaths=/b/policies:/etc/opt/chrome/policies",
            "StateDirectory=virtues-browser",
        ] {
            assert!(props.iter().any(|p| p == must), "missing {must}");
        }
        assert!(!props.iter().any(|p| p.starts_with("User=")), "a named user would replace the throwaway uid");
        assert!(!props.iter().any(|p| p.starts_with("RuntimeMaxSec")), "the browser stops when idle, not on a timer");
        assert!(!props.iter().any(|p| p.starts_with("DeviceAllow")), "no GPU, no device");
    }

    #[test]
    fn a_gpu_is_the_one_device_the_browser_gets() {
        let gpu = RenderNode { path: PathBuf::from("/dev/dri/renderD128"), gid: 993 };
        let props = browser_unit(Path::new("/b/chrome"), Path::new("/b/policies"), Path::new("/e/browser.sock"), Some(&gpu)).properties();
        for must in [
            "PrivateDevices=yes",
            "BindPaths=/dev/dri/renderD128:/dev/dri/renderD128",
            "DeviceAllow=/dev/dri/renderD128 rw",
            "SupplementaryGroups=993",
        ] {
            assert!(props.iter().any(|p| p == must), "missing {must}");
        }
        assert!(!props.iter().any(|p| p == "PrivateDevices=no"));
        assert!(launch_script(true).contains("--use-angle=vulkan"));
        assert!(!launch_script(false).contains("--use-angle"));
    }

    #[test]
    fn only_public_web_addresses_open() {
        assert!(checked_url("https://example.com/a?b=1").is_ok());
        for refused in [
            "file:///etc/passwd",
            "http://localhost:8000/",
            "http://127.0.0.1:8000/",
            "http://192.168.1.1/",
            "http://[::1]/",
            "http://printer.local/",
            "javascript:alert(1)",
        ] {
            assert!(checked_url(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_refused_request_is_the_answer_to_open_and_a_note_elsewhere() {
        let refused = vec![crate::egress::Request {
            host: "printer.example.com".into(),
            method: "CONNECT".into(),
            bytes_sent: 0,
            bytes_received: 0,
            refused: Some("192.168.1.9 is a private network address.".into()),
        }];
        let open = with_refusals("open", Err("The browser could not reach that address.".into()), &refused);
        assert!(open.unwrap_err().contains("printer.example.com"));
        let click = with_refusals("click", Ok(json!({ "clicked": "Print" })), &refused).unwrap();
        assert!(click["note"].as_str().unwrap().contains("private network"));
        let plain = with_refusals("click", Ok(json!({ "clicked": "Print" })), &[]).unwrap();
        assert!(plain.get("note").is_none());
    }

    #[test]
    fn only_the_pages_own_requests_count_as_refused() {
        let req = |host: &str, refused: Option<&str>| crate::egress::Request {
            host: host.into(),
            method: "CONNECT".into(),
            bytes_sent: 0,
            bytes_received: 0,
            refused: refused.map(str::to_string),
        };
        let seen = || {
            vec![
                req("printer.example.com", Some("192.168.1.9 is a private network address.")),
                req("updates.example.net", Some("The tunnel did not start with a TLS ClientHello.")),
                req("example.com", None),
            ]
        };
        let hosts: HashSet<String> = ["printer.example.com".into(), "example.com".into()].into();
        let page = page_refusals(seen(), Some(&hosts));
        assert_eq!(page.iter().map(|r| r.host.as_str()).collect::<Vec<_>>(), ["printer.example.com"]);
        // With events lost, every refusal may be the page's.
        assert_eq!(page_refusals(seen(), None).len(), 2);
    }

    #[test]
    fn the_launch_script_uses_the_pipe_and_the_proxy() {
        let s = launch_script(false);
        assert!(s.contains("--remote-debugging-pipe"));
        assert!(!s.contains("--remote-debugging-port"), "no port another process could drive");
        assert!(s.contains("--proxy-bypass-list=<-loopback>"));
        assert!(s.contains("--disable-blink-features=AutomationControlled"), "navigator.webdriver stays false");
        assert!(s.contains("3<&0 4>&1"));
        assert!(!s.contains("--kiosk"), "a kiosk window shows a page no tab strip or toolbar");
        assert_eq!(HEIGHT % 16, 0, "the hardware encoder needs a height divisible by 16");
    }

    #[test]
    fn chrome_does_not_offer_to_save_passwords() {
        assert_eq!(policies()["PasswordManagerEnabled"], json!(false));
    }
}
