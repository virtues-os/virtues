//! The browser tools' operations on one page of the server's Chromium.
//!
//! They do what the Mac app's pane does (`apps/web/src-tauri/src/browser_host.rs`)
//! and answer in the same shape, so the `browse` loop and its prompt do not
//! change with the browser under them:
//!
//! - Reading is Playwright's injected script (`virtues-core/vendor/playwright`),
//!   run in an isolated world the page cannot see (`Page.createIsolatedWorld`,
//!   named [`WORLD`]). Chrome keeps one world of a name per document, so the
//!   refs of the last outline survive between calls until the page navigates.
//! - Acting is the DevTools protocol's input (`Input.dispatchMouseEvent`,
//!   `Input.insertText`, `Input.dispatchKeyEvent`), which reaches the page as
//!   trusted events.
//! - Secret fields are refused before typing and hidden before a picture, with
//!   the vendored script's `virtuesSecretField`, as on the Mac.
//!
//! TODO(2026-12-08): the Mac pane's copies of these scripts go when the
//! assistant stops driving it (slice 2 of agents/plan/box-browser-plan.md).

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::cdp::Cdp;

const INJECTED: &str = include_str!("../../vendor/playwright/injected.js");

/// The isolated world the assistant's scripts run in.
const WORLD: &str = "virtues";

/// An outline longer than this is cut, with a note saying how to read the
/// rest. About 10k tokens; Hacker News's front page alone is 44k characters.
const MAX_OUTLINE_CHARS: usize = 40_000;

/// How wide a screenshot is, in CSS pixels. Enough to read, small enough to
/// send with every look.
const SCREENSHOT_WIDTH: f64 = 900.0;

/// The most of a response body [`Page::fetch`] returns.
const FETCH_MAX_CHARS: usize = 8 * 1024 * 1024;

/// Wait a random time between `from_ms` and `to_ms`.
async fn pause(from_ms: u64, to_ms: u64) {
    tokio::time::sleep(Duration::from_millis(rand::random_range(from_ms..to_ms))).await;
}

/// One page target and the flat session attached to it.
pub struct Page<'a> {
    pub cdp: &'a Cdp,
    pub session: &'a str,
    /// The page's main frame, whose id is the target's.
    pub frame: &'a str,
}

impl Page<'_> {
    async fn send(&self, method: &str, params: Value) -> Result<Value, String> {
        self.cdp.send(Some(self.session), method, params).await
    }

    /// Run `body` as an async function in the page's own world (`agent`
    /// false) or the assistant's isolated one, and return the string it
    /// returns.
    async fn eval(&self, body: &str, agent: bool) -> Result<String, String> {
        let mut params = json!({
            "expression": format!("(async () => {{\n{body}\n}})()"),
            "awaitPromise": true,
            "returnByValue": true,
        });
        if agent {
            let world = self
                .send("Page.createIsolatedWorld", json!({ "frameId": self.frame, "worldName": WORLD }))
                .await?;
            params["contextId"] = world["executionContextId"].clone();
        }
        let out = self.send("Runtime.evaluate", params).await?;
        if let Some(ex) = out.get("exceptionDetails") {
            let text = ex["exception"]["description"].as_str().or(ex["text"].as_str()).unwrap_or("the script failed");
            return Err(format!("The page's script failed: {}", text.lines().next().unwrap_or(text)));
        }
        Ok(match &out["result"]["value"] {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        })
    }

    /// The tab's address as Chrome reports it. Asked of the browser, not the
    /// page, so it answers while a click is navigating and a page cannot
    /// change it.
    pub async fn url(&self) -> Result<String, String> {
        let info = self.cdp.send(None, "Target.getTargetInfo", json!({ "targetId": self.frame })).await?;
        Ok(info["targetInfo"]["url"].as_str().unwrap_or_default().to_string())
    }

    /// Navigate to `url`, which the caller has checked, and wait for the new
    /// document to finish loading, for up to 40 seconds.
    pub async fn open(&self, url: &str) -> Result<Value, String> {
        let nav = self.send("Page.navigate", json!({ "url": url })).await?;
        if let Some(err) = nav.get("errorText").and_then(Value::as_str) {
            return Err(navigation_error(err));
        }
        let started = Instant::now();
        loop {
            // In the isolated world, where the page's own script cannot
            // change what JSON.stringify or document.title report. An error
            // here is usually the document being replaced mid-load; a
            // stopped browser is not.
            let state = match self
                .eval("return JSON.stringify({ ready: document.readyState, url: location.href, title: document.title });", true)
                .await
            {
                Ok(s) => serde_json::from_str::<Value>(&s).ok(),
                Err(e) if e == super::cdp::STOPPED => return Err(e),
                Err(_) => None,
            };
            let done = state.as_ref().is_some_and(|s| s["ready"] == "complete");
            if done || started.elapsed() > Duration::from_secs(40) {
                let s = state.unwrap_or(Value::Null);
                return Ok(json!({ "url": s["url"], "title": s["title"], "loaded": done }));
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }

    /// Stay on the page as a person reading it does: a pause of a few
    /// seconds, then two to four turns of the wheel down it with pauses
    /// between. A page that loads more as it is scrolled asks for it, as it
    /// would for a person.
    pub async fn linger(&self) -> Result<(), String> {
        pause(2_500, 6_000).await;
        for _ in 0..rand::random_range(2..5) {
            self.wheel(rand::random_range(300.0..800.0)).await?;
            pause(1_200, 3_500).await;
        }
        Ok(())
    }

    /// Read further down the page: a short pause, then three to six longer
    /// turns of the wheel, so a page that loads more near its end asks for
    /// the next part.
    pub async fn read_on(&self) -> Result<(), String> {
        pause(1_500, 4_000).await;
        for _ in 0..rand::random_range(3..7) {
            self.wheel(rand::random_range(500.0..1_100.0)).await?;
            pause(800, 2_500).await;
        }
        Ok(())
    }

    /// Scroll `dy` CSS pixels as a wheel does: the pointer moves to a point
    /// in the window, then a few wheel events arrive there, which the page
    /// sees as trusted input.
    async fn wheel(&self, dy: f64) -> Result<(), String> {
        let (x, y) = (rand::random_range(400.0..880.0), rand::random_range(250.0..550.0));
        self.send("Input.dispatchMouseEvent", json!({ "type": "mouseMoved", "x": x, "y": y })).await?;
        let steps = rand::random_range(3..7);
        for _ in 0..steps {
            let event = json!({ "type": "mouseWheel", "x": x, "y": y, "deltaX": 0, "deltaY": dy / f64::from(steps) });
            self.send("Input.dispatchMouseEvent", event).await?;
            tokio::time::sleep(Duration::from_millis(rand::random_range(40..120))).await;
        }
        Ok(())
    }

    /// The body of a response this page received, as text, cut at
    /// [`FETCH_MAX_CHARS`] and never inside a character. Answers the body and
    /// whether it was cut. A body still loading is asked for again, for up
    /// to five seconds.
    pub async fn response_body(&self, request_id: &str) -> Result<(String, bool), String> {
        let asked = Instant::now();
        let got = loop {
            match self.send("Network.getResponseBody", json!({ "requestId": request_id })).await {
                Ok(got) => break got,
                Err(e) if e != super::cdp::STOPPED && asked.elapsed() < Duration::from_secs(5) => {
                    tracing::debug!(error = %e, "browser: a response body is not ready yet");
                    tokio::time::sleep(Duration::from_millis(400)).await;
                }
                Err(e) => return Err(format!("The page's response could not be read: {e}")),
            }
        };
        let raw = got["body"].as_str().unwrap_or_default();
        let text = if got["base64Encoded"] == true {
            use base64::Engine;
            let bytes = base64::engine::general_purpose::STANDARD.decode(raw).map_err(|e| e.to_string())?;
            String::from_utf8_lossy(&bytes).into_owned()
        } else {
            raw.to_string()
        };
        if text.len() <= FETCH_MAX_CHARS {
            return Ok((text, false));
        }
        let mut end = FETCH_MAX_CHARS;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        Ok((text[..end].to_string(), true))
    }

    /// Make a GET request from this page with its cookies, in the isolated
    /// world so the page's script cannot change `fetch` or read the answer.
    /// A header value may be `{cookie:NAME}` or `{sessionStorage:KEY}`,
    /// with `|fallback` for when there is none; a header whose value is
    /// still missing is left out. A cookie fills only from those the browser
    /// would send to `url` itself ([`fillable_cookies`]), so a cookie of one
    /// website on a skill's list never goes in a header to another.
    /// `sessionStorage` is the page's own.
    /// Redirects are not followed, so a session the site ended shows as one.
    /// A body longer than [`FETCH_MAX_CHARS`] is cut, never inside a
    /// character.
    pub async fn fetch(&self, url: &str, headers: &Value) -> Result<Value, String> {
        let jar = self.send("Network.getCookies", json!({ "urls": [url] })).await?;
        let cookies = fillable_cookies(&jar["cookies"]);
        let args = json!({ "url": url, "headers": headers, "max": FETCH_MAX_CHARS, "cookies": cookies });
        let body = format!(
            "const a = {args};\n\
             const cookie = (n) => Object.hasOwn(a.cookies, n) ? a.cookies[n] : undefined;\n\
             const h = {{}};\n\
             for (const [k, v] of Object.entries(a.headers || {{}})) {{\n\
               const m = /^\\{{(cookie|sessionStorage):([^}}|]+)(?:\\|([^}}]*))?\\}}$/.exec(String(v));\n\
               const filled = !m ? String(v) : (m[1] === 'cookie' ? cookie(m[2]) : sessionStorage.getItem(m[2])) || m[3];\n\
               if (filled) h[k] = filled;\n\
             }}\n\
             const r = await fetch(a.url, {{ headers: h, credentials: 'include', redirect: 'manual' }});\n\
             const text = r.type === 'opaqueredirect' ? '' : await r.text();\n\
             let body = text.slice(0, a.max);\n\
             if (/[\\uD800-\\uDBFF]$/.test(body)) body = body.slice(0, -1);\n\
             return JSON.stringify({{ status: r.type === 'opaqueredirect' ? 302 : r.status, \
               redirected: r.type === 'opaqueredirect' || r.redirected, url: r.url, \
               truncated: text.length > a.max, body }});"
        );
        let out = self.eval(&body, true).await?;
        serde_json::from_str(&out).map_err(|e| format!("The page's answer could not be read: {e}"))
    }

    async fn ensure_agent(&self) -> Result<(), String> {
        if self.eval("return window.__virtuesAgent ? '1' : '';", true).await? == "1" {
            return Ok(());
        }
        // The vendored script's own test for a secret field is also what
        // `type` and `screenshot` ask, so the three never disagree about a field.
        let bootstrap = format!(
            "const module = {{}};\n{INJECTED}\nwindow.__virtuesSecretField = virtuesSecretField;\n\
             window.__virtuesAgent = new (module.exports.InjectedScript())(window, \
             {{ isUnderTest: false, sdkLanguage: 'javascript', frameSeq: 0, testIdAttributeName: 'data-testid', \
             stableRafCount: 1, browserName: 'chromium', shouldPrependErrorPrefix: true, isUtilityWorld: true, \
             customEngines: [] }});\nreturn '1';"
        );
        self.eval(&bootstrap, true).await.map(|_| ())
    }

    pub async fn snapshot(&self, scope: Option<String>, depth: Option<u64>) -> Result<Value, String> {
        self.ensure_agent().await?;
        // A scoped read starts from the element a ref names in the last
        // outline. Playwright keeps an element's ref across snapshots, so refs
        // read here still work, and refs outside the scope keep working too.
        let body = SNAPSHOT
            .replace("__SCOPE__", &serde_json::to_string(&scope).unwrap_or_else(|_| "null".into()))
            .replace("__DEPTH__", &depth.unwrap_or(0).to_string());
        let raw = self.eval(&body, true).await?;
        if raw.contains("\"error\":\"stale\"") {
            return Err("That ref is not on the page any more. Take a fresh browser_snapshot.".into());
        }
        let mut v: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        if let Some(outline) = v.get("outline").and_then(|o| o.as_str()).map(str::to_string) {
            let chars = outline.chars().count();
            if chars > MAX_OUTLINE_CHARS {
                let cut: String = outline.chars().take(MAX_OUTLINE_CHARS).collect();
                v["outline"] = json!(cut);
                v["truncated"] = json!(format!(
                    "The outline was cut at {MAX_OUTLINE_CHARS} characters of {chars}. Snapshot with `depth` for an overview, then with `ref` to read one part."
                ));
            }
        }
        Ok(v)
    }

    /// The assistant does not type a card number or a one-time code, and does
    /// not type into a field it cannot check. It does type a password the
    /// owner gave it. See `refuse_secret_field` in the Mac app for what each
    /// check catches.
    pub async fn refuse_secret_field(&self, r#ref: Option<&str>) -> Result<(), String> {
        self.ensure_agent().await?;
        let body = SECRET_FIELD.replace("__REF__", &serde_json::to_string(&r#ref).unwrap_or_else(|_| "null".into()));
        match self.eval(&body, true).await?.as_str() {
            "code" => Err("That field wants a one-time code, which only the owner has. Call browser_handoff and ask them to enter it.".into()),
            "card" => Err("That is a payment card field. Call browser_handoff and let the owner enter their card.".into()),
            "frame" => Err("That field is inside a frame from another site, such as a payment or sign-in form, which you cannot read. Call browser_handoff and ask the owner to fill it in.".into()),
            "closed" => Err("That field is inside a page component the browser cannot look into, so it cannot tell whether the field wants a card or a code. Call browser_handoff and ask the owner to fill it in.".into()),
            "unchecked" => Err("The browser could not check that field. Take a fresh browser_snapshot and try again.".into()),
            _ => Ok(()),
        }
    }

    pub async fn click(&self, r#ref: &str) -> Result<Value, String> {
        self.ensure_agent().await?;
        // Resolve the ref in the latest outline, bring it into view, and find
        // the point that really lands on it. A ref from an older outline on a
        // page that re-rendered can point at the wrong element, so refuse
        // rather than guess.
        let body = LOCATE.replace("__REF__", &serde_json::to_string(r#ref).unwrap_or_default());
        let at: Value = serde_json::from_str(&self.eval(&body, true).await?).map_err(|e| e.to_string())?;
        if at.get("error").is_some() {
            return Err(format!("`{}` is not on the page any more. Take a fresh browser_snapshot and use a ref from it.", r#ref));
        }
        if at["lands"] != true {
            let covering = at["covering"].as_str().unwrap_or("something");
            return Err(format!(
                "`{}` is covered by {covering} at the point it would be clicked (page {}x{}). \
                 Close or dismiss that first, or take a fresh browser_snapshot and pick another ref.",
                r#ref, at["width"], at["viewport"]
            ));
        }
        let (x, y) = (at["x"].as_f64().unwrap_or(0.0), at["y"].as_f64().unwrap_or(0.0));
        let _ = self.eval(&CURSOR.replace("__X__", &x.to_string()).replace("__Y__", &y.to_string()), true).await;
        tokio::time::sleep(Duration::from_millis(150)).await;
        self.mouse("mouseMoved", x, y).await?;
        tokio::time::sleep(Duration::from_millis(30)).await;
        self.mouse("mousePressed", x, y).await?;
        tokio::time::sleep(Duration::from_millis(40)).await;
        self.mouse("mouseReleased", x, y).await?;
        tokio::time::sleep(Duration::from_millis(350)).await;
        Ok(json!({ "clicked": at["name"], "url": self.url().await? }))
    }

    async fn mouse(&self, kind: &str, x: f64, y: f64) -> Result<(), String> {
        let mut params = json!({ "type": kind, "x": x, "y": y });
        if kind != "mouseMoved" {
            params["button"] = json!("left");
            params["clickCount"] = json!(1);
            params["buttons"] = json!(if kind == "mousePressed" { 1 } else { 0 });
        }
        self.send("Input.dispatchMouseEvent", params).await.map(|_| ())
    }

    pub async fn type_text(&self, text: &str, r#ref: Option<&str>, submit: bool) -> Result<Value, String> {
        if let Some(r) = r#ref {
            self.refuse_secret_field(Some(r)).await?;
            self.click(r).await?;
        }
        // Checked again where the text will land. Clicking a label focuses
        // its input, and a page can move focus on its own.
        self.refuse_secret_field(None).await?;
        self.send("Input.insertText", json!({ "text": text })).await?;
        if submit {
            tokio::time::sleep(Duration::from_millis(100)).await;
            self.press("Enter").await?;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        Ok(json!({ "typed": true, "url": self.url().await? }))
    }

    pub async fn press(&self, name: &str) -> Result<(), String> {
        let (code, key_code, text) = key(name).ok_or_else(|| format!("unknown key `{name}`"))?;
        let mut down = json!({
            "type": if text.is_some() { "keyDown" } else { "rawKeyDown" },
            "key": name,
            "code": code,
            "windowsVirtualKeyCode": key_code,
            "nativeVirtualKeyCode": key_code,
        });
        if let Some(t) = text {
            down["text"] = json!(t);
            down["unmodifiedText"] = json!(t);
        }
        self.send("Input.dispatchKeyEvent", down).await?;
        self.send(
            "Input.dispatchKeyEvent",
            json!({ "type": "keyUp", "key": name, "code": code, "windowsVirtualKeyCode": key_code, "nativeVirtualKeyCode": key_code }),
        )
        .await
        .map(|_| ())
    }

    /// Scroll whatever scrolls at the middle of the viewport: the page itself
    /// on most sites, a pane in app-like ones.
    pub async fn scroll(&self, dy: f64) -> Result<Value, String> {
        let raw = self.eval(&SCROLL.replace("__DY__", &dy.to_string()), false).await?;
        serde_json::from_str(&raw).map_err(|e| e.to_string())
    }

    pub async fn screenshot(&self) -> Result<Value, String> {
        self.ensure_agent().await?;
        let blanked = match self.eval(&SCREENSHOT_SHADE.replace("HIDE", "true"), true).await {
            Ok(frames) if frames != "unchecked" => frames.parse::<u32>().unwrap_or(0),
            failed => {
                let _ = self.eval(&SCREENSHOT_SHADE.replace("HIDE", "false"), true).await;
                return Err(failed.err().unwrap_or_else(|| {
                    "The browser could not hide the page's secret fields, so it took no picture. \
                     Try browser_screenshot again."
                        .into()
                }));
            }
        };
        let jpeg = self.jpeg().await;
        let _ = self.eval(&SCREENSHOT_SHADE.replace("HIDE", "false"), true).await;
        let jpeg = jpeg?;
        let mut out = json!({ "url": self.url().await?, "jpeg_base64": jpeg });
        if blanked > 0 {
            out["note"] = json!(
                "Frames from another site that look like payment or code forms are blank in this picture. \
                 Their fields are for the owner to fill in."
            );
        }
        Ok(out)
    }

    /// The visible page as a base64 JPEG, [`SCREENSHOT_WIDTH`] wide.
    async fn jpeg(&self) -> Result<String, String> {
        let metrics = self.send("Page.getLayoutMetrics", json!({})).await?;
        let vv = &metrics["cssVisualViewport"];
        let (w, h) = (vv["clientWidth"].as_f64().unwrap_or(1280.0), vv["clientHeight"].as_f64().unwrap_or(800.0));
        let clip = json!({
            "x": vv["pageX"].as_f64().unwrap_or(0.0),
            "y": vv["pageY"].as_f64().unwrap_or(0.0),
            "width": w,
            "height": h,
            "scale": (SCREENSHOT_WIDTH / w).min(1.0),
        });
        let shot = self
            .send("Page.captureScreenshot", json!({ "format": "jpeg", "quality": 60, "clip": clip }))
            .await?;
        shot["data"].as_str().map(str::to_string).ok_or_else(|| "The browser returned no image.".to_string())
    }
}

/// What the model is told when Chrome could not load a page. The proxy's
/// refusal of a local address shows here as a failed tunnel; the caller adds
/// the proxy's own reason when it has one.
fn navigation_error(err: &str) -> String {
    match err {
        "net::ERR_TUNNEL_CONNECTION_FAILED" => "The browser could not reach that address.".into(),
        "net::ERR_NAME_NOT_RESOLVED" => "That address does not exist: its name did not resolve.".into(),
        "net::ERR_ABORTED" => "The page stopped loading before it opened. It may have started a download, which the browser does not keep.".into(),
        other => format!("The page did not open ({other})."),
    }
}

/// (code, Windows key code, text) for the keys the tool offers.
fn key(name: &str) -> Option<(&'static str, u32, Option<&'static str>)> {
    Some(match name {
        "Enter" => ("Enter", 13, Some("\r")),
        "Tab" => ("Tab", 9, None),
        "Escape" => ("Escape", 27, None),
        "Backspace" => ("Backspace", 8, None),
        "ArrowLeft" => ("ArrowLeft", 37, None),
        "ArrowUp" => ("ArrowUp", 38, None),
        "ArrowRight" => ("ArrowRight", 39, None),
        "ArrowDown" => ("ArrowDown", 40, None),
        "PageUp" => ("PageUp", 33, None),
        "PageDown" => ("PageDown", 34, None),
        _ => return None,
    })
}

const SNAPSHOT: &str = r#"const scope = __SCOPE__;
const agent = window.__virtuesAgent;
const root = scope ? agent._lastAriaSnapshotForQuery?.info?.get(scope)?.element : document.body;
if (!root || !root.isConnected) return JSON.stringify({ error: 'stale' });
const options = { mode: 'ai' };
if (__DEPTH__ > 0) options.depth = __DEPTH__;
return JSON.stringify({ url: location.href, title: document.title, outline: agent.ariaSnapshot(root, options) });"#;

/// Which kind of secret field the target is: the field `ref` names, or with
/// no ref the element that has focus, followed down through open shadow
/// roots and frames from the same site.
const SECRET_FIELD: &str = r#"const ref = __REF__;
const kind = window.__virtuesSecretField;
if (typeof kind !== 'function') return 'unchecked';
let e = ref ? window.__virtuesAgent._lastAriaSnapshotForQuery?.info?.get(ref)?.element : document.activeElement;
for (let hops = 0; e && hops < 32; hops++) {
  if (e.shadowRoot && e.shadowRoot.activeElement) { e = e.shadowRoot.activeElement; continue; }
  const tag = (e.tagName || '').toUpperCase();
  if (tag !== 'IFRAME' && tag !== 'FRAME') break;
  let doc = null;
  try { doc = e.contentDocument; } catch (_) {}
  if (!doc) return 'frame';
  const inner = doc.activeElement;
  if (!inner || inner === doc.body || inner === doc.documentElement) return '';
  e = inner;
}
if (!ref && e && (e.localName || '').includes('-') && !e.shadowRoot && !e.isContentEditable && !e.hasAttribute('tabindex')) return 'closed';
return e && e.getAttribute ? kind(e) : '';"#;

/// Where a ref's element is on screen and whether a click there lands on it.
const LOCATE: &str = r#"const ref = __REF__;
const info = window.__virtuesAgent._lastAriaSnapshotForQuery?.info?.get(ref);
const e = info?.element;
if (!e || !e.isConnected) return JSON.stringify({ error: 'stale' });
e.scrollIntoView({ block: 'center', inline: 'center' });
await new Promise(r => setTimeout(r, 80));
const rect = [...e.getClientRects()].find(r => r.width > 0 && r.height > 0) || e.getBoundingClientRect();
const x = rect.left + rect.width / 2, y = rect.top + rect.height / 2;
const hit = document.elementFromPoint(x, y);
const lands = !!hit && (hit === e || e.contains(hit) || hit.contains(e));
const said = n => { const t = n.closest('[role=dialog],dialog,[aria-modal=true]') || n; const name = (t.getAttribute('aria-label') || t.innerText || '').trim().replace(/\s+/g, ' ').slice(0, 80); return (t.getAttribute('role') || t.tagName.toLowerCase()) + (name ? ' "' + name + '"' : ''); };
return JSON.stringify({ x, y, lands, viewport: innerHeight, width: innerWidth, covering: hit && !lands ? said(hit) : null, name: (e.getAttribute('aria-label') || e.innerText || '').trim().slice(0, 60) });"#;

/// A cursor at the point the assistant is about to click, and a pulse around
/// it, for whoever watches the live view. Pointer-events none, in a closed
/// shadow root the page's styles cannot reach.
const CURSOR: &str = r##"const x = __X__, y = __Y__;
let s = window.__virtuesCursor;
if (!s || !s.host.isConnected) {
  const host = document.createElement('div');
  host.style.cssText = 'all:initial;position:fixed;inset:0;pointer-events:none;z-index:2147483647';
  const root = host.attachShadow({ mode: 'closed' });
  root.innerHTML = `<style>
    .c{position:fixed;left:0;top:0;width:22px;height:22px;transition:opacity .3s;opacity:0;filter:drop-shadow(0 1px 2px rgba(0,0,0,.35))}
    .r{position:fixed;left:0;top:0;width:28px;height:28px;margin:-14px 0 0 -14px;border-radius:50%;border:2px solid #4f7cff;opacity:0}
    .r.go{animation:p .6s ease-out}
    @keyframes p{from{opacity:.9;transform:var(--at) scale(.4)}to{opacity:0;transform:var(--at) scale(1.6)}}
  </style><div class=r></div><svg class=c viewBox="0 0 22 22"><path d="M3 2l15 8.5-6.6 1.5L8.2 18z" fill="#4f7cff" stroke="#fff" stroke-width="1.5" stroke-linejoin="round"/></svg>`;
  document.documentElement.appendChild(host);
  s = window.__virtuesCursor = { host, c: root.querySelector('.c'), r: root.querySelector('.r') };
}
const at = `translate(${x}px, ${y}px)`;
s.c.style.opacity = '1';
s.c.style.transform = `translate(${x - 3}px, ${y - 2}px)`;
s.r.style.setProperty('--at', at);
s.r.classList.remove('go'); void s.r.offsetWidth; s.r.classList.add('go');
clearTimeout(s.t); s.t = setTimeout(() => { s.c.style.opacity = '0'; }, 2500);
return '';"##;

const SCROLL: &str = r#"const dy = __DY__;
let el = document.elementFromPoint(innerWidth / 2, innerHeight / 2);
const scrolls = n => n && n.scrollHeight > n.clientHeight + 1 && /(auto|scroll)/.test(getComputedStyle(n).overflowY);
while (el && el !== document.body && !scrolls(el)) el = el.parentElement;
const target = scrolls(el) ? el : (document.scrollingElement || document.documentElement);
const before = target.scrollTop;
target.scrollBy({ top: dy, behavior: 'instant' });
await new Promise(r => setTimeout(r, 600));
return JSON.stringify({ moved: Math.round(target.scrollTop - before), atEnd: target.scrollTop + target.clientHeight >= target.scrollHeight - 2 });"#;

/// Hides, or shows again, what the model's picture of the page must not have:
/// the click cursor, and the text of every filled secret field, drawn as dots
/// while the picture is taken. A frame from another site that looks like a
/// payment or code form is blanked. Returns how many frames it blanked, or
/// `unchecked` when the field test is missing.
const SCREENSHOT_SHADE: &str = r#"const hide = HIDE;
const s = window.__virtuesCursor; if (s) s.host.style.display = hide ? 'none' : '';
if (!hide) {
  for (const [e, name, value, priority] of window.__virtuesShaded || []) {
    if (value) e.style.setProperty(name, value, priority); else e.style.removeProperty(name);
  }
  window.__virtuesShaded = null;
  return '';
}
const kind = window.__virtuesSecretField;
if (typeof kind !== 'function') return 'unchecked';
const payment = /card|payment|checkout|secure|cvc|cvv|stripe|braintree|adyen|hosted[-_ ]?field|one[-_ ]?time|otp/i;
const fields = [], frames = [];
const visit = root => { for (const e of root.querySelectorAll('*')) {
  if (e.shadowRoot) visit(e.shadowRoot);
  if (e.tagName === 'IFRAME' || e.tagName === 'FRAME') {
    let doc = null;
    try { doc = e.contentDocument; } catch (_) {}
    if (doc) visit(doc);
    else if (payment.test([e.title, e.name, e.id, e.src, e.getAttribute('aria-label')].join(' '))) frames.push(e);
  } else if (e.value && kind(e)) fields.push(e);
} };
visit(document);
const shade = [...fields.map(e => [e, '-webkit-text-security', 'disc']), ...frames.map(e => [e, 'visibility', 'hidden'])];
window.__virtuesShaded = shade.map(([e, name]) => [e, name, e.style.getPropertyValue(name), e.style.getPropertyPriority(name)]);
for (const [e, name, value] of shade) e.style.setProperty(name, value, 'important');
return String(frames.length);"#;

/// The cookies a `{cookie:NAME}` header may fill from: `cookies` as Chrome's
/// `Network.getCookies` lists them for the request's URL, leaving out the
/// HttpOnly ones that a page's script could not read either. Where one name
/// has several cookies, the one with the longest path wins, which is the
/// one Chrome sends first.
fn fillable_cookies(cookies: &Value) -> serde_json::Map<String, Value> {
    let mut best: std::collections::HashMap<&str, (usize, &str)> = std::collections::HashMap::new();
    for c in cookies.as_array().into_iter().flatten() {
        if c["httpOnly"].as_bool() == Some(true) {
            continue;
        }
        let (Some(name), Some(value)) = (c["name"].as_str(), c["value"].as_str()) else { continue };
        let path = c["path"].as_str().map_or(0, str::len);
        if best.get(name).is_none_or(|(p, _)| path > *p) {
            best.insert(name, (path, value));
        }
    }
    best.into_iter().map(|(n, (_, v))| (n.to_string(), json!(v))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_fills_only_from_readable_cookies_and_prefers_the_longest_path() {
        let listed = json!([
            { "name": "csrf", "value": "root", "path": "/", "httpOnly": false },
            { "name": "csrf", "value": "deeper", "path": "/api", "httpOnly": false },
            { "name": "session", "value": "hidden", "path": "/", "httpOnly": true },
            { "name": "plain", "value": "x", "path": "/" },
        ]);
        let got = fillable_cookies(&listed);
        assert_eq!(got.get("csrf"), Some(&json!("deeper")));
        assert_eq!(got.get("plain"), Some(&json!("x")));
        assert!(!got.contains_key("session"));
        assert!(fillable_cookies(&Value::Null).is_empty());
    }

    /// The vendored script must still carry the change that hides secret
    /// values from the outline. A re-sync from Playwright drops it.
    #[test]
    fn the_vendored_script_hides_secret_values() {
        assert!(INJECTED.contains("function virtuesSecretField("), "re-apply the Virtues: change to injected.js");
        assert!(INJECTED.contains("(filled, value hidden)"), "re-apply the Virtues: change to injected.js");
    }

    #[test]
    fn every_offered_key_has_a_code() {
        for k in ["Enter", "Tab", "Escape", "Backspace", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "PageUp", "PageDown"] {
            assert!(key(k).is_some(), "{k}");
        }
        assert!(key("F13").is_none());
    }
}
