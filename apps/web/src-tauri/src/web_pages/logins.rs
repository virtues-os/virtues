//! Saved logins in the web pages (agents/plan/mac-browser-plan.md, slice 3).
//!
//! The logins are your server's (`credentials`, Drive → Passwords). This
//! module asks your server through the app's own loopback, as the app's page
//! does, and is the only place a password passes through on the Mac:
//!
//! - A page with a sign-in form (`login_form`) gets the logins saved for
//!   its exact origin, which the core offers in a popover at the field.
//! - Picking one asks for Touch ID in the core (`fill_wanted`). The password
//!   is then fetched through the reveal route with the app's owner proof,
//!   which writes a `password_revealed` row, and handed to the core's `fill`.
//!   Nothing keeps it after that.
//! - A sent form (`login_submitted`) is kept in memory here until you answer
//!   the offer to save it. The app's page hears the site and the username.
//!
//! The app's page never receives a password, and its `web_page` command
//! cannot send `fill` or `logins_offer` (`from_page_allowed`).

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};
use tauri_plugin_reach::ReachExt;

/// A sent sign-in waiting for your answer.
struct Pending {
    id: String,
    origin: String,
    username: String,
    password: String,
    /// The saved login this would update, when one has that username.
    existing: Option<String>,
    at: Instant,
}

/// How long an unanswered offer keeps its password.
const PENDING_FOR: Duration = Duration::from_secs(10 * 60);

static PENDING: LazyLock<Mutex<HashMap<String, Pending>>> = LazyLock::new(Default::default);
/// The logins offered on pages, by id: their site and username.
static OFFERED: LazyLock<Mutex<HashMap<String, (String, String)>>> = LazyLock::new(Default::default);
/// What was last filled for a site and username, hashed, so sending the
/// form it filled does not offer to save it again.
static FILLED: LazyLock<Mutex<HashMap<(String, String), u64>>> = LazyLock::new(Default::default);

#[derive(Deserialize)]
struct Login {
    id: String,
    site: String,
    username: String,
    #[serde(default)]
    unreadable: bool,
}

/// Commands the app's page may not send: only this module sends them.
pub fn from_page_allowed(cmd: &str) -> bool {
    !matches!(cmd, "fill" | "logins_offer")
}

/// Handle a core event about logins. True when it was one, so it does not
/// go on to the app's page.
pub fn on_event(app: &AppHandle, e: &Value) -> bool {
    let s = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    match e.get("type").and_then(Value::as_str) {
        Some("login_form") => {
            let app = app.clone();
            let (id, origin) = (s("id"), s("origin"));
            tauri::async_runtime::spawn(async move { offer(&app, id, origin).await });
            true
        }
        Some("login_submitted") => {
            let app = app.clone();
            let (id, origin, username, password) = (s("id"), s("origin"), s("username"), s("password"));
            tauri::async_runtime::spawn(async move { submitted(&app, id, origin, username, password).await });
            true
        }
        Some("fill_wanted") => {
            let app = app.clone();
            let (id, origin, lid) = (s("id"), s("origin"), s("lid"));
            tauri::async_runtime::spawn(async move {
                if let Err(why) = fill(&app, &id, &origin, &lid).await {
                    eprintln!("[web_page] fill failed: {why}");
                    tell(&app, &id, "Your server did not send the password, so nothing was filled. Try again.");
                }
            });
            true
        }
        _ => false,
    }
}

/// Answer an offer to save: `login_save` or `login_dismiss`, with its `rid`.
pub async fn answer(app: &AppHandle, cmd: &str, rid: &str) -> Result<Value, String> {
    let Some(p) = PENDING.lock().map_err(|e| e.to_string())?.remove(rid) else {
        return Ok(Value::Null);
    };
    if cmd != "login_save" {
        return Ok(Value::Null);
    }
    let body = json!({ "site": p.origin, "username": p.username, "password": p.password });
    let req = match &p.existing {
        Some(lid) => client().put(format!("{}/api/passwords/{}", base(app), lid)),
        None => client().post(format!("{}/api/passwords", base(app))),
    };
    let res = req.json(&body).send().await.map_err(|e| e.to_string());
    match res {
        Ok(r) if r.status().is_success() => Ok(json!({ "saved": true })),
        Ok(r) => {
            let why = error_text(r).await;
            tell(app, &p.id, &format!("Your password was not saved. {why}"));
            Ok(json!({ "saved": false }))
        }
        Err(e) => {
            eprintln!("[web_page] save login: {e}");
            tell(app, &p.id, "Your server did not answer, so your password was not saved. Try again.");
            Ok(json!({ "saved": false }))
        }
    }
}

async fn offer(app: &AppHandle, id: String, origin: String) {
    let logins = match saved_for(app, &origin).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("[web_page] logins for {origin}: {e}");
            return;
        }
    };
    if logins.is_empty() {
        return;
    }
    if let Ok(mut offered) = OFFERED.lock() {
        for l in &logins {
            offered.insert(l.id.clone(), (l.site.clone(), l.username.clone()));
        }
    }
    let list: Vec<Value> = logins.iter().map(|l| json!({ "lid": l.id, "username": l.username })).collect();
    if let Err(e) = super::to_core(app, json!({ "cmd": "logins_offer", "id": id, "origin": origin, "logins": list })) {
        eprintln!("[web_page] offer logins: {e}");
    }
}

async fn submitted(app: &AppHandle, id: String, origin: String, username: String, password: String) {
    let key = (origin.clone(), username.clone());
    if FILLED.lock().map(|f| f.get(&key) == Some(&hash(&password))).unwrap_or(false) {
        return;
    }
    // A saved login with this username is offered as an update. When your
    // server cannot be asked, the offer is to save a new one.
    let existing = match saved_for(app, &origin).await {
        Ok(logins) => logins.into_iter().find(|l| l.username == username).map(|l| l.id),
        Err(e) => {
            eprintln!("[web_page] logins for {origin}: {e}");
            None
        }
    };
    let rid = format!("r{:x}", hash(&format!("{id}{origin}{username}{:?}", Instant::now())));
    {
        let Ok(mut pending) = PENDING.lock() else { return };
        pending.retain(|_, p| p.at.elapsed() < PENDING_FOR && !(p.id == id && p.origin == origin));
        pending.insert(
            rid.clone(),
            Pending { id: id.clone(), origin: origin.clone(), username: username.clone(), password, existing: existing.clone(), at: Instant::now() },
        );
    }
    let _ = app.emit_to(
        super::MAIN,
        "web-page",
        json!({
            "type": "login_offer", "rid": rid, "id": id, "site": host_of(&origin),
            "username": username, "update": existing.is_some(),
        }),
    );
}

async fn fill(app: &AppHandle, id: &str, origin: &str, lid: &str) -> Result<(), String> {
    let (site, username) = OFFERED.lock().map_err(|e| e.to_string())?.get(lid).cloned().ok_or("not offered")?;
    if site != origin {
        return Err("the login is for another site".into());
    }
    let path = format!("/api/passwords/{lid}/secret");
    let nonce: Value = client()
        .post(format!("{}/api/owner-proof/nonce", base(app)))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let nonce = nonce.get("nonce").and_then(Value::as_str).ok_or("no nonce")?;
    let proof = app.reach().sign_http_owner_proof("GET", &path, nonce).map_err(|e| format!("{e:#}"))?;
    let secret: Value = client()
        .get(format!("{}{path}", base(app)))
        .header("X-Virtues-Owner-Proof", proof)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let password = secret.get("password").and_then(Value::as_str).unwrap_or("").to_string();
    if let Ok(mut f) = FILLED.lock() {
        f.insert((site.clone(), username.clone()), hash(&password));
    }
    super::to_core(app, json!({ "cmd": "fill", "id": id, "origin": site, "username": username, "password": password }))
}

/// The readable logins saved for exactly this origin.
async fn saved_for(app: &AppHandle, origin: &str) -> Result<Vec<Login>, String> {
    let all: Vec<Login> = client()
        .get(format!("{}/api/passwords", base(app)))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    Ok(all.into_iter().filter(|l| l.site == origin && !l.unreadable).collect())
}

/// A message for the page's row (`fill_failed`, which the core also sends).
fn tell(app: &AppHandle, id: &str, message: &str) {
    let _ = app.emit_to(super::MAIN, "web-page", json!({ "type": "fill_failed", "id": id, "message": message }));
}

async fn error_text(r: reqwest::Response) -> String {
    let v: Value = r.json().await.unwrap_or(Value::Null);
    v.get("error").and_then(Value::as_str).unwrap_or("Try again.").to_string()
}

fn base(app: &AppHandle) -> String {
    app.reach().loopback_url()
}

fn client() -> &'static reqwest::Client {
    static C: LazyLock<reqwest::Client> =
        LazyLock::new(|| reqwest::Client::builder().timeout(Duration::from_secs(20)).build().unwrap_or_default());
    &C
}

fn host_of(origin: &str) -> String {
    origin.split("://").nth(1).unwrap_or(origin).to_string()
}

fn hash(s: &str) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}
