//! Pair-only auth bootstrap.
//!
//! One primitive — a short-lived six-digit code in `app_pair_token` —
//! grants the right to enroll a device. The token never carries any
//! long-lived secret; the redeeming device generates its own iroh key and
//! submits its EndpointId (`device_node_id`) when consuming.
//!
//! Mint paths — one model: an authenticated mint is `authorized`.
//!   - CLI (`virtues pair`): minted on the box itself; trusted by physical
//!     access. Used for first-pair and recovery.
//!   - App ("+ Add Device", and the Mac's collector): minted by the
//!     already-authenticated owner with the app's owner proof
//!     (`api::owner_proof`), so it's authorized in the same call. The old
//!     `pending` → `/confirm` round-trip was friction with no security gain
//!     for a QR the owner scans on their own screen, so it was removed. Cancel
//!     an outstanding token via `POST /api/pair/deny/:id` (the modal fires it
//!     on close).
//!
//! Consume path (`POST /api/pair/consume`)
//!   - Accepts `{token, kind, label, device_info, device_node_id?}`.
//!   - For `kind = mobile_app | desktop_app | sensor | cli`: creates a device
//!     row and nothing else, recording the device's iroh `endpoint_id` so the
//!     reconciler can allowlist it. **No credential row, and no bearer** — the
//!     proven iroh key IS the device's credential (`middleware::auth`), which
//!     is why `api::devices` can revoke a device by clearing `revoked_at`
//!     alone. This paragraph used to promise a `credentials` row with a
//!     server-issued bearer; no such write has ever existed in this file, and
//!     believing it means reading the revoke path as leaving a live bearer
//!     behind. Reach is over iroh — no WG bundle.
//!
//! Status path (`GET /api/pair/status/:id`) — RFC 8628-shaped polling that the
//! "+ Add Device" modal hits to know when the new device has finished.
//!
//! Token storage: SHA-256(token) is persisted; the raw token only exists in
//! the response that goes back to the client + the QR URL. Atomic
//! single-use semantics via `UPDATE … WHERE status = 'authorized' RETURNING`.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use chrono::{Duration, Utc};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::api::owner_proof::OwnerProven;
use crate::middleware::auth::AuthUser;
use crate::middleware::{client_ip, is_secure_environment, rate_limit_ip, OWNER_USER_ID};

// ─── Constants ──────────────────────────────────────────────────────────────

/// Window during which an `authorized` token can be consumed.
const AUTHORIZED_REDEEM_TTL_MIN: i64 = 5;

/// CLI-minted tokens get a longer window — they're typed into the desktop app,
/// and the user may need a few minutes to download it the first time.
const CLI_REDEEM_TTL_MIN: i64 = 30;

// ─── Token helpers ──────────────────────────────────────────────────────────

/// Generate a short human-typeable pair code: 6 digits. Digits (not letters)
/// because the primary surface is someone reading a code off a screen and
/// typing it on a numeric pad — far less error-prone than a 24-letter
/// alphabet. 10^6 = 1M combinations, so two limits on /api/pair/consume
/// carry the defense, especially for the standing code, which is live for the
/// whole setup window:
///
/// - per address: 10 guesses per 30 minutes (`middleware::rate_limit`);
/// - per code: a code dies after `MAX_REFUSALS_PER_CODE` refused attempts
///   from anywhere since it was minted (`note_refused_code`), so many
///   addresses together still get at most that many guesses at one code.
///
/// A box-wide lockout was considered and rejected: it hands an attacker a
/// trivial DoS against the real owner. The per-code limit gives an attacker
/// a smaller lever: spending a code's guesses kills that code, and the person
/// runs `virtues pair` again for a new one. Displayed as "123 456".
fn random_pair_code() -> String {
    const DIGITS: &[u8] = b"0123456789";
    let mut code = String::with_capacity(6);
    let mut buf = [0u8; 1];
    let mut rng = rand::rng();
    while code.len() < 6 {
        rng.fill_bytes(&mut buf);
        // 250 = 10 * 25; reject 250–255 so every digit maps with equal probability.
        if buf[0] < 250 {
            code.push(DIGITS[(buf[0] % 10) as usize] as char);
        }
    }
    code
}

/// How many devices the owner has actually paired.
///
/// **Excludes agents.** An MCP bridge is paired from a device the owner
/// already has, and is not one a person carries.
///
/// **Excludes `local-console`.** Every box mints that row at first boot —
/// `middleware::auth::ensure_console_device` creates it so a browser running on
/// the box itself is authenticated — so a bare `count(*) FROM app_device` is
/// `1` on a box nobody has ever touched. Anything asking "has someone claimed
/// this box" and counting rows naively gets `true` from the moment it powers
/// on.
///
/// `api::box_status::compute_setup_state` still counts the console row, so its
/// `claimed` step is true on a server nobody has paired. The app no longer
/// gates on `setup_complete`, so nothing reads that as a claim today.
pub async fn paired_device_count(pool: &PgPool) -> i64 {
    try_paired_device_count(pool).await.unwrap_or(0)
}

pub(crate) async fn try_paired_device_count(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM app_device WHERE revoked_at IS NULL AND id <> $1 AND kind <> $2",
    )
    .bind(crate::middleware::auth::CONSOLE_DEVICE_ID)
    .bind(crate::middleware::auth::AGENT_KIND)
    .fetch_one(pool)
    .await
}

/// Whether this box can be CONFIRMED to have no paired device: the predicate
/// behind the standing pair code and the unclaimed server's identity.
///
/// It FAILS CLOSED: a DB error returns `false` (assume claimed), because the
/// cost of a wrong "unclaimed" is a claimed box handing out a standing pair
/// code, while the cost of a wrong "claimed" is only a delayed setup screen. `paired_device_count().unwrap_or(0)` — which every door used
/// to call — failed the opposite way: a transient blip read as "nobody has
/// paired, open everything." (Setup-runtime audit, 2026-08-19.)
pub async fn is_unclaimed(pool: &PgPool) -> bool {
    matches!(try_paired_device_count(pool).await, Ok(0))
}

pub(crate) fn hash_token(token: &str) -> String {
    let mut h = Sha256::new();
    h.update(token.as_bytes());
    hex::encode(h.finalize())
}

// ─── Public mint (used by CLI `virtues link` and by web "+ Add Device") ────

/// Mint a pair token. Every mint starts `authorized`, so the code can be
/// redeemed at once. `minted_by_device` is `None` for a CLI mint, which can be
/// redeemed for `CLI_REDEEM_TTL_MIN` minutes, and `Some(device_id)` for a web
/// mint by the owner's device, which can be redeemed for
/// `AUTHORIZED_REDEEM_TTL_MIN` minutes.
///
/// Returns the raw token string — the caller is responsible for delivering it
/// to the user (CLI prints the URL; web returns it in the modal payload).
/// Only SHA-256(token) is persisted.
pub async fn mint_pair_token(
    pool: &PgPool,
    minted_by_device: Option<&str>,
    intended_kind: Option<&str>,
) -> crate::Result<MintedToken> {
    let token = random_pair_code();
    let token_hash = hash_token(&token);
    let id = crate::ids::generate_id(
        crate::ids::PAIR_TOKEN_PREFIX,
        &[&token_hash[..16]],
    );

    // One model: an authenticated mint is authorized. The CLI mint is trusted by
    // physical access to the box; a web mint is trusted because the caller is the
    // already-authenticated owner (same justification as mint-collector). The old
    // web `pending` → `/confirm` round-trip added friction with no security gain
    // for a QR the owner scans on their own screen, so it's collapsed away.
    let (status, minted_via, ttl_min) = match minted_by_device {
        None => ("authorized", "cli", CLI_REDEEM_TTL_MIN),
        Some(_) => ("authorized", "web", AUTHORIZED_REDEEM_TTL_MIN),
    };
    let expires_at = Utc::now() + Duration::minutes(ttl_min);
    let authorized_at = if status == "authorized" { Some(Utc::now()) } else { None };

    sqlx::query(
        "INSERT INTO app_pair_token \
         (id, token_hash, minted_by_device, minted_via, intended_kind, \
          status, authorized_at, expires_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(&id)
    .bind(&token_hash)
    .bind(minted_by_device)
    .bind(minted_via)
    .bind(intended_kind)
    .bind(status)
    .bind(authorized_at)
    .bind(expires_at)
    .execute(pool)
    .await
    .map_err(|e| crate::Error::Database(format!("insert pair token: {e}")))?;

    Ok(MintedToken {
        id,
        token,
        expires_at,
        status: status.to_string(),
    })
}

pub struct MintedToken {
    pub id: String,
    pub token: String,
    pub expires_at: chrono::DateTime<Utc>,
    pub status: String,
}

impl MintedToken {
    /// Human-readable display of the pair code, grouped as "123 456".
    /// The raw token (no space) is used in URL fragments and API calls;
    /// the display form is what the user sees in the CLI and types in the app.
    pub fn display_code(&self) -> String {
        group_code(&self.token)
    }
}

/// Format a 6-char code as "123 456" for display (CLI / panel). The raw,
/// ungrouped code is what's typed and matched.
pub fn group_code(code: &str) -> String {
    if code.len() == 6 {
        format!("{} {}", &code[..3], &code[3..])
    } else {
        code.to_string()
    }
}

// ─── Standing rotating code (the universal box code) ─────────────────────────
//
// The code an unclaimed server shows (`virtues pair`, the install's last
// screen). Unlike a one-off token it is always live while the server is
// unclaimed: rotated on a timer (see maintenance::pair_rotator) with an
// overlap window, and replaced after it is used. Like a one-off token it
// pairs one device. The raw value is stored encrypted (display_secret) so the
// CLI can show it; it is never served over the LAN.

/// How often the rotator mints a fresh standing code.
pub const STANDING_ROTATE_INTERVAL_MIN: i64 = 15;
/// A rotated-out code stays valid this long after a newer one appears, so a
/// code read mid-rotation never dies under the user.
pub const STANDING_GRACE_MIN: i64 = 5;
/// Total validity of a standing code = interval + grace (~20 min).
const STANDING_TTL_MIN: i64 = STANDING_ROTATE_INTERVAL_MIN + STANDING_GRACE_MIN;

/// Mint a fresh standing code. Stores SHA-256(code) for matching AND the raw
/// code encrypted (for the CLI to show). Single-use; expires by time. Returns
/// the row as a `MintedToken` (raw code in `.token`).
pub async fn mint_standing_code(pool: &PgPool) -> crate::Result<MintedToken> {
    let token = random_pair_code();
    let token_hash = hash_token(&token);
    let id = crate::ids::generate_id(crate::ids::PAIR_TOKEN_PREFIX, &[&token_hash[..16]]);
    let display_secret = {
        let enc = crate::crypto::TokenEncryptor::from_env()
            .map_err(|e| crate::Error::Other(format!("encryptor: {e}")))?;
        enc.encrypt(&token)
            .map_err(|e| crate::Error::Other(format!("encrypt standing code: {e}")))?
    };
    let expires_at = Utc::now() + Duration::minutes(STANDING_TTL_MIN);
    sqlx::query(
        "INSERT INTO app_pair_token \
         (id, token_hash, minted_via, status, kind, display_secret, authorized_at, expires_at) \
         VALUES ($1, $2, 'cli', 'authorized', 'standing', $3, now(), $4)",
    )
    .bind(&id)
    .bind(&token_hash)
    .bind(&display_secret)
    .bind(expires_at)
    .execute(pool)
    .await
    .map_err(|e| crate::Error::Database(format!("insert standing code: {e}")))?;
    Ok(MintedToken {
        id,
        token,
        expires_at,
        status: "authorized".to_string(),
    })
}

/// The current valid standing code as a `MintedToken` (raw code decrypted), if
/// one exists. BOX-LOCAL ONLY — never expose the raw code over the network.
pub async fn current_standing(pool: &PgPool) -> crate::Result<Option<MintedToken>> {
    let row: Option<(String, String, chrono::DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, display_secret, expires_at FROM app_pair_token \
         WHERE kind = 'standing' AND status = 'authorized' AND expires_at > now() \
           AND display_secret IS NOT NULL \
         ORDER BY expires_at DESC LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(|e| crate::Error::Database(format!("read standing code: {e}")))?;
    match row {
        Some((id, ciphertext, expires_at)) => {
            let enc = crate::crypto::TokenEncryptor::from_env()
                .map_err(|e| crate::Error::Other(format!("encryptor: {e}")))?;
            let token = enc
                .decrypt(&ciphertext)
                .map_err(|e| crate::Error::Other(format!("decrypt standing code: {e}")))?;
            Ok(Some(MintedToken {
                id,
                token,
                expires_at,
                status: "authorized".to_string(),
            }))
        }
        None => Ok(None),
    }
}

/// Return the current standing code (minting one if none is valid). Used during
/// SETUP (unclaimed): the rotator keeps one fresh so `virtues pair` always has
/// a valid code.
/// Callers on a CLAIMED box must not use this: see `cli_pair_code`
/// and `expire_standing_codes` for why the standing code does not outlive claim.
pub async fn ensure_standing(pool: &PgPool) -> crate::Result<MintedToken> {
    if let Some(m) = current_standing(pool).await? {
        return Ok(m);
    }
    mint_standing_code(pool).await
}

/// Expire every live standing code, immediately.
///
/// Called at CLAIM. The standing code is the one setup surface that used to
/// outlive claim: an always-live 6-digit code is a permanent brute-forceable
/// pairing password once the server has an owner. Post-claim device adds mint a fresh ONE-TIME code on
/// demand (`cli_pair_code`). Sets `expires_at` rather than touching `status`, so
/// `current_standing`'s `expires_at > now()` filter drops them at once and the
/// sweeper reaps the rows. (Setup-runtime audit, 2026-08-19.)
pub async fn expire_standing_codes(pool: &PgPool) -> crate::Result<u64> {
    let r = sqlx::query(
        "UPDATE app_pair_token SET expires_at = now() \
         WHERE kind = 'standing' AND expires_at > now()",
    )
    .execute(pool)
    .await
    .map_err(|e| crate::Error::Database(format!("expire standing codes: {e}")))?;
    Ok(r.rows_affected())
}

/// The pair code the CLI (`virtues pair`, `device add`) and the init handoff
/// should show.
///
/// UNCLAIMED → the standing setup code. CLAIMED → a FRESH ONE-TIME code (kind defaults to `oneoff`, consumed
/// on first use, 30-min TTL). This is the "mint as needed, not everlasting"
/// rule: after the box has an owner, adding a device produces a code that dies
/// on use, and the always-live standing code is gone.
pub async fn cli_pair_code(pool: &PgPool) -> crate::Result<MintedToken> {
    if is_unclaimed(pool).await {
        ensure_standing(pool).await
    } else {
        mint_pair_token(pool, None, None).await
    }
}

/// Thin wrapper: the current standing code as a raw string, minting if needed.
/// For surfaces that only need the digits (e.g. the panel render).
pub async fn ensure_standing_code(pool: &PgPool) -> crate::Result<String> {
    Ok(ensure_standing(pool).await?.token)
}

// ─── Review code (App Store review boxes only) ──────────────────────────────

/// Env var holding the persistent review pair code. Absent = no review row is
/// ever created, which is the case on every customer box.
const REVIEW_CODE_ENV: &str = "VIRTUES_REVIEW_PAIR_CODE";

/// A review code must outlive the whole review process — submission, a
/// reviewer opening the app days later, and any resubmission rounds — so it
/// gets a nominal expiry far past any of that rather than a real TTL. It still
/// has one because `claim_pair_token` filters on `expires_at > now()`, and the
/// sweeper deletes expired tokens; a NULL would need both to grow a special
/// case for a code that only exists on throwaway boxes.
const REVIEW_TTL_DAYS: i64 = 3650;

/// Install the persistent review pair code from the environment, if set.
///
/// Called once at startup. Without `VIRTUES_REVIEW_PAIR_CODE` this is a no-op,
/// so a customer box never gains a non-expiring remote-pairing credential —
/// the env gate is the entire safety boundary here.
///
/// Idempotent: re-running with the same code leaves the existing row alone
/// (so a restart doesn't invalidate a code already sitting in App Review
/// notes), and changing the code retires the old row.
///
/// The raw code is NOT stored encrypted the way a standing code is: the
/// operator already knows it (they set it), and nothing needs to display it
/// on a box-local surface. Only SHA-256 is persisted, as with every other kind.
pub async fn ensure_review_code(pool: &PgPool) -> crate::Result<Option<String>> {
    let Ok(code) = std::env::var(REVIEW_CODE_ENV) else {
        return Ok(None);
    };
    let code = code.trim().to_string();
    if code.is_empty() {
        return Ok(None);
    }

    // Enforce the shape the app's pairing screen can actually accept: its
    // input is `inputmode="numeric"` with `maxlength="7"` and a 6-digit check
    // (src-tauri/ui/connect.html). A longer or non-numeric code would be
    // silently untypeable there — better to refuse to start the code than to
    // hand a reviewer something that cannot be entered.
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return Err(crate::Error::Other(format!(
            "{REVIEW_CODE_ENV} must be exactly 6 digits (the mobile pairing input accepts nothing else)"
        )));
    }

    let token_hash = hash_token(&code);

    // Retire any review code that is no longer the configured one, so rotating
    // the env var actually revokes the old credential.
    sqlx::query("DELETE FROM app_pair_token WHERE kind = 'review' AND token_hash <> $1")
        .bind(&token_hash)
        .execute(pool)
        .await
        .map_err(|e| crate::Error::Database(format!("retire stale review code: {e}")))?;

    let id = crate::ids::generate_id(crate::ids::PAIR_TOKEN_PREFIX, &[&token_hash[..16]]);
    let expires_at = Utc::now() + Duration::days(REVIEW_TTL_DAYS);
    // ON CONFLICT on the token_hash unique index: an unchanged code keeps its
    // original row (and its audit trail) across restarts.
    sqlx::query(
        "INSERT INTO app_pair_token \
         (id, token_hash, minted_via, status, kind, authorized_at, expires_at) \
         VALUES ($1, $2, 'cli', 'authorized', 'review', now(), $3) \
         ON CONFLICT (token_hash) DO NOTHING",
    )
    .bind(&id)
    .bind(&token_hash)
    .bind(expires_at)
    .execute(pool)
    .await
    .map_err(|e| crate::Error::Database(format!("insert review code: {e}")))?;

    Ok(Some(code))
}

// ─── HTTP handlers ──────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct MintRequest {
    /// Optional hint about what kind of device the QR is for — surfaces in
    /// the modal label so the user knows which token is which.
    pub intended_kind: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct MintResponse {
    pub id: String,
    pub token: String,
    pub pair_url: String,
    /// SVG QR of the line `virtues pair` prints: this server's LAN address,
    /// with its id as the user part, and the code. The iPhone app pairs from
    /// it by scanning, as from the installer's QR, on the server's network.
    /// Drawn here so the code never goes to a third-party service. Empty when
    /// the line could not be drawn. Named apart from the QR of `pair_url`
    /// that older servers sent as `qr_svg`, which nothing pairs from, so a
    /// page never shows that one as a code to scan.
    pub scan_qr_svg: String,
    pub expires_at: String,
    /// This server's fingerprint (`virtues_reach_client::pair::server_fingerprint`
    /// of its id). The Add-device sheet shows it beside the code, so the new
    /// device's person can compare it with the one that device shows after
    /// pairing. Absent before the server's key exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_fingerprint: Option<String>,
}

/// `POST /api/pair/reopen-onboarding` — revoke every paired device, keep
/// everything else. The `virtues reset --keep-data` path, reachable from the
/// app.
///
/// Deliberately NOT the full reset, which drops every table and belongs behind
/// the CLI's typed-hostname confirmation — a settings screen is the wrong place
/// for a screwdriver.
///
/// Two reasons it earns a button. Re-pairing was otherwise a shell on the box,
/// which an appliance owner does not have. And it is the ONLY way to reach a
/// box that is unclaimed with its phrase already frozen — the "your saved words
/// still work" panel state, which had no way to be produced and so had never
/// run on hardware (2026-08-13).
///
/// Requires the app's owner proof (`api::owner_proof`): whoever is revoking
/// every device has to already be one of them, and a program on a paired
/// computer must not lock the owner out through the app's loopback port.
pub async fn reopen_onboarding_handler(
    State(pool): State<PgPool>,
    OwnerProven(user): OwnerProven,
) -> impl IntoResponse {
    match revoke_all_devices(&pool).await {
        Ok(devices) => {
            tracing::info!(
                by_device = %user.device_id,
                devices,
                "onboarding re-opened from the app. Every device revoked"
            );
            // `credentials` stays in the reply for apps built before it went:
            // the API only grows. A device holds no credential rows.
            (StatusCode::OK, Json(json!({ "devices": devices, "credentials": 0 })))
        }
        Err(e) => {
            tracing::warn!("reopen onboarding: {e:#}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": "internal"})),
            )
        }
    }
}

/// Revoke every paired device, in one transaction.
///
/// Returns how many devices were revoked.
///
/// **This is the whole of "reset"** behind the app's
/// `/api/pair/reopen-onboarding`.
///
/// ## What it deliberately does NOT touch
///
/// The account link and the data. An owner who lost a device re-pairs, and
/// nothing about their server should be harder to reach afterwards.
///
/// Credentials go with the devices deliberately. Leaving them active would let a
/// revoked device keep talking, which is the whole thing being undone.
pub async fn revoke_all_devices(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let devices = sqlx::query("UPDATE app_device SET revoked_at = now(), push_address = NULL, push_address_at = NULL WHERE revoked_at IS NULL")
        .execute(&mut *tx)
        .await?
        .rows_affected();
    // There is no second statement here, and there never should have been one.
    // This used to also run `UPDATE credentials … WHERE device_id IS NOT NULL`,
    // against a column `credentials` HAS NEVER HAD — `0004` created that table
    // without it and no migration ever added it. `device_id` is real on
    // `app_auth_event`, `app_skills` and `link_session`; on `credentials` it
    // was only ever a wrong idea about the schema.
    //
    // The error propagated, so the transaction rolled back and NOTHING was
    // revoked. Both doors were dead: the app's start-over button and the case
    // button. Found by pressing the button on real hardware — the press was
    // detected correctly and then failed with `column "device_id" does not
    // exist`, which is a much better outcome than a partial revoke, and is why
    // the whole thing being in one transaction was worth having.
    //
    // A device is a row in `app_device`. Credentials belong to SOURCES.
    tx.commit().await?;
    // The server is unclaimed again, so the pair rotator mints a standing code
    // on its next tick.
    Ok(devices)
}

/// `POST /api/pair/mint` — auth'd. Paired user creates a token to add a new
/// device. The token is minted `authorized`, so the QR is immediately
/// redeemable; closing the modal cancels it via `/api/pair/deny/:id`.
///
/// A redeemed token is a full owner device, so minting one needs the app's
/// owner proof (`api::owner_proof`): a process on a paired Mac that can only
/// open the app's loopback port cannot mint a code for a device of its own.
pub async fn mint_handler(
    State(pool): State<PgPool>,
    OwnerProven(user): OwnerProven,
    Json(req): Json<MintRequest>,
) -> impl IntoResponse {
    let kind = req.intended_kind.as_deref();
    let minted = match mint_pair_token(&pool, Some(&user.device_id), kind).await {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!("pair mint failed: {e:#}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": "mint_failed"})),
            )
                .into_response();
        }
    };

    crate::api::audit::record(
        &pool,
        Some(&user.device_id),
        "pair_token_minted",
        json!({"intended_kind": kind, "token_id": &minted.id}),
        None,
        None,
    )
    .await;

    // Opening the Add-device sheet is also when a key it enrolled for an
    // earlier phone, which never arrived, stops being allowed.
    if let Err(e) = revoke_unarrived_peers(&pool).await {
        tracing::warn!("pair mint: could not revoke unarrived devices: {e:#}");
    }

    // The pair URL carries no server id, and nothing pairs from it (the
    // `/pair` page only says a browser cannot pair). The QR is the line
    // `virtues pair` prints instead (`print_link_output` in main.rs), which
    // pins this server's id, so a phone on this network pairs by scanning it
    // from any browser, not only from the Mac app's handoff code.
    let pair_url = format_pair_url(&minted.token);
    let qr_line = crate::cli::link::qr_pair_line(
        server_id(&pool).await.as_deref(),
        &crate::cli::link::forward_host(),
        crate::cli::link::INTERNAL_PORT,
        &minted.display_code(),
    );
    let scan_qr_svg = render_qr_svg(&qr_line);
    (
        StatusCode::OK,
        Json(MintResponse {
            id: minted.id,
            token: minted.token,
            pair_url,
            scan_qr_svg,
            expires_at: minted.expires_at.to_rfc3339(),
            server_fingerprint: crate::relay::box_endpoint_id()
                .as_deref()
                .and_then(virtues_reach_client::pair::server_fingerprint),
        }),
    )
        .into_response()
}

#[derive(Debug, Serialize)]
pub struct MintCollectorResponse {
    pub token: String,
    pub expires_at: String,
}

/// `POST /api/pair/mint-collector` — auth'd. Mints a one-time pair token for
/// installing the local data collector (`virtues-collector`), authorized like
/// every app mint. The raw token is handed straight to
/// `installCollector(token)` via the Tauri bridge; the collector redeems it at
/// `/api/pair/consume` declaring `source="mac"` to receive its `mac_ingest`
/// action fan-out.
///
/// Needs the app's owner proof, as `/api/pair/mint` does: the token redeems
/// into a device like any other, so leaving this open would let a local
/// process on the Mac add a device through it.
pub async fn mint_collector_handler(
    State(pool): State<PgPool>,
    OwnerProven(user): OwnerProven,
) -> impl IntoResponse {
    // `mint_pair_token` now mints authenticated tokens as `authorized` directly
    // (one model — see its body), so the collector token is immediately
    // redeemable with no separate self-authorize step.
    let minted = match mint_pair_token(&pool, Some(&user.device_id), Some("desktop_app")).await {
        Ok(m) => m,
        Err(e) => {
            tracing::warn!("collector mint failed: {e:#}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": "mint_failed"})),
            )
                .into_response();
        }
    };
    crate::api::audit::record(
        &pool,
        Some(&user.device_id),
        "collector_token_minted",
        json!({"token_id": &minted.id}),
        None,
        None,
    )
    .await;
    let expires_at = (Utc::now() + Duration::minutes(AUTHORIZED_REDEEM_TTL_MIN)).to_rfc3339();
    (
        StatusCode::OK,
        Json(MintCollectorResponse {
            token: minted.token,
            expires_at,
        }),
    )
        .into_response()
}

#[derive(Debug, Serialize)]
pub struct StatusResponse {
    pub status: String,
    pub consumed_by_device: Option<String>,
    pub consumed_by_label: Option<String>,
}

/// `GET /api/pair/status/:id` — auth'd. Polled by the "+ Add Device" modal
/// to know when the new device has redeemed (or the token expired/denied).
pub async fn status_handler(
    State(pool): State<PgPool>,
    user: AuthUser,
    Path(id): Path<String>,
) -> impl IntoResponse {
    // Limit visibility to the device that minted the token — prevents one
    // paired device from learning about another's pending pair.
    let row: Option<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT t.status, t.consumed_by_device, d.label \
         FROM app_pair_token t \
         LEFT JOIN app_device d ON d.id = t.consumed_by_device \
         WHERE t.id = $1 AND t.minted_by_device = $2",
    )
    .bind(&id)
    .bind(&user.device_id)
    .fetch_optional(&pool)
    .await
    .ok()
    .flatten();

    match row {
        Some((status, by_id, by_label)) => (
            StatusCode::OK,
            Json(StatusResponse {
                status,
                consumed_by_device: by_id,
                consumed_by_label: by_label,
            }),
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({"error": "not_found"}))).into_response(),
    }
}

/// `POST /api/pair/deny/:id` — auth'd. The minting device cancels an
/// outstanding (unconsumed) pair token — e.g. the user closes the Add-Device
/// modal before a device scanned the QR. Tokens are minted `authorized` now
/// (the `pending`/`confirm` step was collapsed away), so this cancels an
/// `authorized` token; `pending` is kept in the filter for forward-safety. A
/// no-op once the token has been consumed/expired.
pub async fn deny_handler(
    State(pool): State<PgPool>,
    user: AuthUser,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let _ = sqlx::query(
        "UPDATE app_pair_token \
         SET status = 'denied' \
         WHERE id = $1 AND minted_by_device = $2 \
           AND status IN ('pending', 'authorized')",
    )
    .bind(&id)
    .bind(&user.device_id)
    .execute(&pool)
    .await;

    crate::api::audit::record(
        &pool,
        Some(&user.device_id),
        "pair_token_denied",
        json!({"token_id": &id}),
        None,
        None,
    )
    .await;
    (StatusCode::OK, Json(json!({"ok": true}))).into_response()
}

// ─── Consume ────────────────────────────────────────────────────────────────

/// Resolve the credential `source_id` from a pair-consume `kind` + optional
/// explicit `source` (see [`ConsumeRequest::source`]).
///
/// - Explicit `source` present + non-blank: must resolve via the sources
///   catalog (`lookup_source`), else `Err(())` (caller → 400 `invalid_source`).
/// - Absent + `kind = "mobile_app"`: `"ios"` (mobile is unambiguously iOS today,
///   so collectors needn't change).
/// - Otherwise: `"__device__"` — a sentinel that matches no template, so NO
///   action fan-out. Correct for the desktop app (`kind=desktop_app`, no
///   source — a viewer, NOT a collector) and for `sensor` (no source defined
///   yet).
///
/// This is the fix for the `__device__`-matches-nothing bug: a collector that
/// declares its real source now gets `reconcile_templates` to create its
/// per-credential webhook actions.
pub(crate) fn resolve_source_id(kind: &str, source: Option<&str>) -> Result<String, ()> {
    match source.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => {
            if crate::skill_templates::lookup_source(s).is_none() {
                Err(())
            } else {
                Ok(s.to_string())
            }
        }
        None if kind == "mobile_app" => Ok("ios".to_string()),
        None => Ok("__device__".to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub struct ConsumeRequest {
    pub token: String,
    pub kind: String,                                 // 'mobile_app' | 'desktop_app' | 'sensor' | 'cli'
    pub label: Option<String>,                        // auto-generated if absent
    pub device_info: Option<Value>,                   // arbitrary JSON describing the device
    /// The data source this collector represents (`"mac"`, `"ios"`, …, from
    /// `skills/sources.toml`). REQUIRED for a collector to receive its
    /// per-device ingest skill fan-out — `app_device.source_id` is set from
    /// this so `reconcile_templates` matches the source's webhook skills.
    /// `kind="desktop_app"` is ambiguous, so collectors MUST declare `source`
    /// explicitly; `mobile_app` defaults to `"ios"`. Absent/`"__device__"` → no
    /// fan-out (correct for a non-collector device).
    pub source: Option<String>,
    /// The enrolling device's own iroh **EndpointId** (hex). The device
    /// generates its keypair locally and submits its EndpointId here; the box
    /// records it on `app_device` and allowlists it on its iroh transport so the
    /// device can dial the box by the box's EndpointId.
    pub device_node_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ConsumeResponse {
    pub device_id: String,
    pub redirect: String,
    /// Map of `binary-name → app_skills.id` for the per-device ingest fan-out,
    /// so the device knows which webhook id to POST each stream flush to. Empty
    /// for non-collector devices.
    #[serde(skip_serializing_if = "std::collections::HashMap::is_empty", default)]
    pub skill_ids: std::collections::HashMap<String, String>,
    /// The box's iroh **EndpointId** (hex) — the device dials this to reach the
    /// box. Present once the box's iroh endpoint is up; `None` otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub box_node_id: Option<String>,
    /// The relay URL to reach the box's EndpointId through (`https://relay…`).
    /// Paired with `box_node_id` as the reach ticket. An unclaimed box uses the
    /// built-in relay; `None` only when the owner turned the relay off, or in a
    /// dev checkout.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay_url: Option<String>,
    /// The box's iroh direct socket addresses (LAN/VPN `IP:port`). A device on
    /// the same network dials these directly — no relay, no discovery, no third
    /// party. This is how a box with its relay turned off is still reachable.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub box_direct_addrs: Vec<String>,
}

/// The box's iroh reach ticket. `node_id` is present once the endpoint is bound;
/// `relay_url` is `None` only when the relay is off; `direct_addrs` are the box's
/// LAN/VPN sockets for zero-third-party direct dialing. A device prefers direct
/// (same network) and falls back to the relay (remote). Refreshable from
/// `GET /api/devices/self/reach`.
pub(crate) struct BoxReach {
    pub node_id: String,
    pub relay_url: Option<String>,
    pub direct_addrs: Vec<String>,
}

pub(crate) fn box_reach() -> Option<BoxReach> {
    // The node id is the one hard requirement — it is published before the
    // endpoint binds, so a ticket exists even mid-rebind. The old code gated
    // everything on `is_relay_registered()` (the bind flag), which
    // contradicted this comment's own promise and handed out an ENTIRELY
    // ABSENT ticket during the post-link rebind window — the app then paired
    // against nothing and could never reach the box (audit, 2026-08-24).
    // Relay and direct addrs are each optional; the caller gets whatever
    // exists right now.
    let node_id = crate::relay::box_endpoint_id()?;
    Some(BoxReach {
        node_id,
        relay_url: crate::relay::box_relay_url(),
        direct_addrs: crate::relay::box_direct_addrs(),
    })
}

/// Reach as flat fields for splatting into a JSON response:
/// `(box_node_id?, relay_url?, box_direct_addrs)`.
pub(crate) fn box_reach_fields() -> (Option<String>, Option<String>, Vec<String>) {
    match box_reach() {
        Some(r) => (Some(r.node_id), r.relay_url, r.direct_addrs),
        None => (None, None, Vec::new()),
    }
}

/// The bucket a consume attempt counts against, or `None` for a request
/// with no socket peer (one that arrived over `virtues/http/1`, from a device
/// already on the allowlist, or the laptop pairing door, which caps its own
/// attempts). A request over `virtues/pair/1` never gets here: it counts
/// against the relay bucket instead (`consume_handler`).
///
/// KEY ON THE SOCKET PEER, not the header. A stock box has no reverse proxy
/// (the app answers `:8000` directly), so any `X-Forwarded-For` is entirely
/// client-supplied — trusting it let a LAN attacker mint a fresh budget per
/// request and brute-force the code at full speed, then enroll a PERMANENT
/// allowlisted device reachable from anywhere via the relay. `rate_limit_ip`
/// returns the header only when `VIRTUES_TRUSTED_PROXY` is set (the cloud
/// deployment behind Caddy); on a box it returns None and we fall to the real
/// socket peer, bucketed to a /64 for IPv6 (the box binds `[::]`, and one LAN
/// host owns a whole /64 it could otherwise rotate within).
///
/// Loopback is limited like any other address, and every loopback address
/// (all of 127.0.0.0/8, `::1`, and IPv4-mapped loopback) shares one bucket.
/// On a Mac, or any machine other people or programs share, every local
/// process connects from loopback, and a loopback request is not the owner's
/// (`middleware/auth.rs`). Keyed per address, a local process could take a
/// fresh budget from each of 127.0.0.2, 127.0.0.3, and so on. The one honest
/// loopback redeemer, the Virtues app pairing with a server on its own Mac,
/// needs one attempt.
fn consume_rate_key(headers: &axum::http::HeaderMap, peer: Option<&std::net::SocketAddr>) -> Option<String> {
    rate_limit_ip(headers).or_else(|| {
        peer.map(|addr| match crate::peer_addr::canonical_peer(addr) {
            ip if ip.is_loopback() => "loopback".to_string(),
            std::net::IpAddr::V6(v6) => {
                let s = v6.segments();
                format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
            }
            std::net::IpAddr::V4(v4) => v4.to_string(),
        })
    })
}

/// The largest consume body the pairing router reads. A real one is a few
/// hundred bytes of device info.
const PAIRING_BODY_LIMIT: usize = 16 * 1024;

/// The router served on `virtues/pair/1` (`virtues_iroh::serve_with_pairing`).
///
/// Any iroh key can reach it, so it holds `/api/pair/consume` and nothing
/// else, with its own body limit. Never add a route here that a stranger
/// should not reach.
pub fn pairing_router(pool: PgPool) -> axum::Router {
    axum::Router::new()
        .route("/api/pair/consume", axum::routing::post(consume_handler))
        .layer(axum::extract::DefaultBodyLimit::max(PAIRING_BODY_LIMIT))
        .with_state(pool)
}

/// Whether the key a consume request enrolls is the key its connection
/// proved. A device pairing over the relay must hold the key it enrolls, so
/// nobody can enroll a key for another device.
fn enrolls_own_key(device_node_id: Option<&str>, remote: virtues_iroh::EndpointId) -> bool {
    device_node_id
        .and_then(|id| id.trim().to_ascii_lowercase().parse::<virtues_iroh::EndpointId>().ok())
        .is_some_and(|id| id == remote)
}

/// The limiter and key a consume attempt counts against. Over the relay it is
/// always the one relay bucket, whatever headers the request carries.
fn consume_limit(
    via_relay: bool,
    headers: &axum::http::HeaderMap,
    peer: Option<&std::net::SocketAddr>,
) -> Option<(String, &'static crate::middleware::rate_limit::SlidingWindowLimiter)> {
    use crate::middleware::rate_limit::{pair_limiter, relay_pair_limiter, RELAY_PAIR_KEY};
    if via_relay {
        return Some((RELAY_PAIR_KEY.to_string(), relay_pair_limiter()));
    }
    consume_rate_key(headers, peer).map(|k| (k, pair_limiter()))
}

/// `POST /api/pair/consume` — anonymous, but valid token required.
///
/// It arrives three ways: plain HTTP on `:8000`, over `virtues/http/1` from a
/// device already paired, and over `virtues/pair/1` from a device pairing
/// through the relay. The last carries `PairingPeer`.
pub async fn consume_handler(
    State(pool): State<PgPool>,
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    pairing: Option<axum::Extension<virtues_iroh::PairingPeer>>,
    headers: axum::http::HeaderMap,
    Json(body): Json<ConsumeRequest>,
) -> axum::response::Response {
    let token = body.token.trim();
    if token.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "missing_token"})))
            .into_response();
    }
    let pairing_peer = pairing.map(|axum::Extension(virtues_iroh::PairingPeer(id))| id);

    // Rate limit, defending the 6-digit code space against enumeration: per
    // address for HTTP (see `consume_rate_key`), one shared bucket for the
    // relay, where there is no address and keys are free.
    let limited = consume_limit(
        pairing_peer.is_some(),
        &headers,
        peer.as_ref().map(|axum::extract::ConnectInfo(addr)| addr),
    );
    if let Some((ip_key, limiter)) = limited {
        if !limiter.check_and_record(&ip_key) {
            tracing::warn!(ip = %ip_key, "pair consume: rate-limited");
            return (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({"error": "too_many_attempts", "retry_after_secs": 1800})),
            )
                .into_response();
        }
    }

    if let Some(remote) = pairing_peer {
        if !enrolls_own_key(body.device_node_id.as_deref(), remote) {
            tracing::warn!(%remote, "pair consume: refused — the key to enroll is not the key that connected");
            return (StatusCode::BAD_REQUEST, Json(json!({"error": "device_key_mismatch"})))
                .into_response();
        }
    }

    let kind = match body.kind.as_str() {
        "mobile_app" | "desktop_app" | "sensor" | "cli" | "agent" => body.kind.as_str(),
        _ => {
            return (StatusCode::BAD_REQUEST, Json(json!({"error": "invalid_kind"})))
                .into_response()
        }
    };

    // Resolve the credential's source (see `resolve_source_id`). A bad explicit
    // source is a loud 400, not a silent no-fan-out.
    let source_id = match resolve_source_id(kind, body.source.as_deref()) {
        Ok(s) => s,
        Err(()) => {
            return (StatusCode::BAD_REQUEST, Json(json!({"error": "invalid_source"})))
                .into_response()
        }
    };

    let token_hash = hash_token(token);
    let ip = client_ip(&headers);
    let user_agent = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    // Build the device id + label outside the transaction (keeps the tx short:
    // only atomic DB writes, no JSON munging). No bearer — the device's proven
    // iroh key IS its credential; ingest actions anchor on its device_id.
    let device_id = crate::ids::generate_id(
        crate::ids::DEVICE_PREFIX,
        &[&token_hash[..16], &Utc::now().to_rfc3339()],
    );
    let label = body
        .label
        .as_deref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_label_for(kind, user_agent.as_deref(), &body.device_info));
    let mut device_info = body
        .device_info
        .clone()
        .unwrap_or_else(|| json!({}));

    // ─── Single transaction: claim token + create device + back-link the token.
    //     Any failure rolls everything back including the token claim — caller
    //     can retry with the same token. ──
    let mut tx = match pool.begin().await {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!("pair consume: tx begin failed: {e:#}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": "internal"})),
            )
                .into_response();
        }
    };

    // Atomic claim with kind-aware consumption:
    //   • `matched` locks the valid token row (FOR UPDATE) so concurrent
    //     redeems of the same one-off token serialize — the second sees no
    //     'authorized' row after the first commits.
    //   • `consumed` marks it 'consumed', a standing code as well as a one-off:
    //     each pairs one device, so two devices racing with one code cannot
    //     both pair. The rotator, or the next `virtues pair`, mints a new
    //     standing code if the server is still unclaimed.
    // `consumed_by_device` is back-filled after the device
    // INSERT below (the FK would reject it here). On error we surface the DB
    // message so a real bug doesn't masquerade as `invalid_or_expired_token`.
    let token_id = match claim_pair_token(&mut tx, &token_hash).await {
        Ok(Some(id)) => id,
        Ok(None) => {
            // Logged so a remote pairing that never lands can be told apart
            // from one that never arrived: the 2026-09-05 App Review
            // rejection left no trace here because the request timed out
            // on the wrong port, and a bad code would have looked the same.
            tracing::warn!(ip = ?ip, kind, "pair consume: refused — invalid or expired code");
            drop(tx);
            match note_refused_code(&pool, ip.clone(), user_agent.clone()).await {
                Ok(0) => {}
                Ok(n) => tracing::warn!(codes = n, "pair consume: retired codes that reached their limit of refused attempts"),
                Err(e) => tracing::warn!("pair consume: could not count the refused attempt: {e:#}"),
            }
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({"error": "invalid_or_expired_token"})),
            )
                .into_response();
        }
        Err(e) => {
            tracing::warn!("pair consume: token claim failed: {e:#}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": "internal"})),
            )
                .into_response();
        }
    };

    // Machine provenance: a collector redeems a token the owner's APP minted
    // on the same machine (`mint-collector` hands it straight to the local
    // daemon), so the token's minter IS the app this collector belongs to.
    // Recording it lets Devices fold the collector under its app instead of
    // presenting one Mac as two unrelated rows.
    //
    // Keyed on the daemon's own declaration (`device_info.client`), NOT merely
    // on "desktop_app with a collector source" — the desktop APP's BLE pair
    // also declares `source: "mac"` (reach commands.rs), and a BLE redeem of a
    // web-minted standing code would then fold one person's laptop under
    // another's. Self-declared, but this is presentational provenance on an
    // already-authenticated pairing, not a privilege. A CLI-minted collector
    // (minted_by_device NULL) correctly stays standalone. Recomputed on every
    // re-pair, so the `device_info = EXCLUDED.device_info` replace in
    // `insert_device_row` cannot lose it.
    let is_collector_daemon = kind == "desktop_app"
        && source_id != "__device__"
        && device_info.get("client").and_then(|v| v.as_str()) == Some("virtues-collector");
    // An agent is set up from the Mac app's "Connect an agent" button, so it
    // belongs under that Mac the same way.
    if is_collector_daemon || kind == crate::middleware::auth::AGENT_KIND {
        match sqlx::query_as::<_, (Option<String>,)>(
            "SELECT minted_by_device FROM app_pair_token WHERE id = $1",
        )
        .bind(&token_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok((Some(minter_id),)) => {
                if let Some(obj) = device_info.as_object_mut() {
                    obj.insert("installed_by".into(), json!(minter_id));
                }
            }
            // NULL minter = a CLI-minted token: standalone collector, no join.
            Ok((None,)) => {}
            // A failed read here means the tx is already unhealthy; the device
            // INSERT below will fail loudly. Provenance itself never blocks a
            // pair, so log rather than abort.
            Err(e) => tracing::warn!("pair consume: minter lookup failed: {e:#}"),
        }
    }

    // Idempotent on the device's iroh key: a re-pair of a device that kept its
    // endpoint_id UPDATEs the existing row and returns ITS id (so the token
    // back-link + action fan-out below wire to the allowlisted device, not a
    // fresh duplicate). Shadow `device_id` with the effective id.
    let device_id = match insert_device_row(
        &mut tx,
        &device_id,
        kind,
        &label,
        &device_info,
        ip.as_deref(),
        body.device_node_id.as_deref(),
        Some(source_id.as_str()),
        // The device is the other end of THIS request — it is connected now.
        true,
    )
    .await
    {
        Ok(id) => id,
        Err(e) => {
            tracing::warn!("pair consume: device insert failed: {e:#}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": "device_insert_failed"})),
            )
                .into_response();
        }
    };

    // The same install pairing again (after "Forget this server", say) brings
    // a new key, so it is a new row; the old one goes.
    let install_id = device_info.get("install_id").and_then(|v| v.as_str()).map(str::to_string);
    if let Some(install_id) = install_id.as_deref() {
        if let Err(e) = retire_earlier_rows(&mut tx, &device_id, kind, install_id).await {
            tracing::warn!("pair consume: could not retire the earlier row: {e:#}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": "internal"})),
            )
                .into_response();
        }
    }

    // Back-fill the token → device link now that the device row exists.
    if let Err(e) = sqlx::query(
        "UPDATE app_pair_token SET consumed_by_device = $1 WHERE id = $2",
    )
    .bind(&device_id)
    .bind(&token_id)
    .execute(&mut *tx)
    .await
    {
        tracing::warn!("pair consume: token backlink failed: {e:#}");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": "internal"})),
        )
            .into_response();
    }

    if let Err(e) = tx.commit().await {
        tracing::warn!("pair consume: tx commit failed: {e:#}");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": "internal"})),
        )
            .into_response();
    }

    // Post-commit cross-check for home_timezone (the box's location). The box
    // normally seeds this from its own system clock, but a datacenter box reads
    // "UTC", which is wrong — so when the current value is unset or UTC, fall back
    // to the pairing device's reported zone. A real appliance configured at home
    // keeps its server-detected zone. See agents/record/timezone-model.md.
    if let Some(dev_tz) = device_info
        .get("timezone")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "UTC")
    {
        // Seed home_timezone from the box's own system clock first — so a
        // correctly-configured appliance wins over a (possibly traveling) pairing
        // device; only a UTC/unset result defers to the device.
        let _ = crate::api::profile::ensure_home_timezone(&pool).await;
        let current = crate::api::profile::get_timezone(&pool)
            .await
            .ok()
            .flatten();
        if current.as_deref().map(|c| c == "UTC").unwrap_or(true) {
            let _ = crate::api::profile::update_profile(
                &pool,
                crate::api::profile::UpdateProfileRequest {
                    home_timezone: Some(dev_tz.to_string()),
                    ..Default::default()
                },
            )
            .await;
        }
    }

    // Post-commit: log the pairing event (best-effort) and assemble the bearer
    // response.
    crate::api::audit::record(
        &pool,
        Some(&device_id),
        "paired",
        json!({
            "kind": kind,
            "label": &label,
            "token_id": &token_id,
            "via": pairing_peer.map(|_| "relay"),
        }),
        ip,
        user_agent,
    )
    .await;

    // A key enrolled for a phone that never arrived stops being allowed here
    // too, before the allowlist below is rebuilt.
    if let Err(e) = revoke_unarrived_peers(&pool).await {
        tracing::warn!("pair consume: could not revoke unarrived devices: {e:#}");
    }

    // Newly-paired device carries its iroh EndpointId → allowlist it now, BEFORE
    // the fan-out, so its ingest action is created against an allowlisted device.
    crate::relay::after_pairing_change(pool.clone()).await;

    // The standing pair code does not outlive claim.
    // The box now has an owner, so any other live standing code is retired;
    // further devices are added with a one-time code minted on demand. The
    // rotator also stops once claimed, but expiring here kills the current one
    // promptly rather than waiting out its ~20-min TTL.
    if let Err(e) = expire_standing_codes(&pool).await {
        tracing::warn!(error = %e, "pair: could not expire the standing code after claim");
    }

    // Assemble the per-device action fan-out so the device knows which
    // `app_skills.id` to POST each stream flush to. Post-commit best-effort: a
    // failure here doesn't undo the pairing — the device shows up paired but with
    // no ingest actions until the next reconcile.
    let skill_ids = match assemble_skill_fanout(&pool, &device_id).await {
        Ok(map) => map,
        Err(e) => {
            tracing::warn!(
                "pair consume: action fanout failed for device {device_id}: {e:#}; \
                 device paired but actions not wired"
            );
            std::collections::HashMap::new()
        }
    };

    // Compute the reach ticket once so all fields are consistent.
    let (box_node_id, relay_url, box_direct_addrs) = box_reach_fields();
    (
        StatusCode::OK,
        Json(ConsumeResponse {
            device_id,
            redirect: "/".to_string(),
            skill_ids,
            box_node_id,
            relay_url,
            box_direct_addrs,
        }),
    )
        .into_response()
}

/// Refused attempts a code survives, counted from every address together
/// since it was minted. A person mistypes a few times; an attacker spread
/// over many addresses gets this many guesses at one code, a chance of
/// 20 in 10^6.
pub(crate) const MAX_REFUSALS_PER_CODE: i64 = 20;

/// The audit event a refused consume writes. Counting these rows is what
/// makes the per-code limit outlast a restart of the server, which clears the
/// per-address limiter.
const REFUSED_EVENT: &str = "pair_code_refused";

/// Record one refused consume, then retire every live code that has now seen
/// `MAX_REFUSALS_PER_CODE` refusals since it was minted. Returns how many
/// codes it retired.
///
/// A refused guess cannot say which code it aimed at, so it counts against
/// every code that was live when it came. The review code is left out: it
/// exists only on App Store review servers, which hold no one's data, and
/// retiring it would end a review.
pub(crate) async fn note_refused_code(
    pool: &PgPool,
    ip: Option<String>,
    user_agent: Option<String>,
) -> Result<u64, sqlx::Error> {
    sqlx::query(
        "INSERT INTO app_auth_event (user_id, event_type, detail, ip, user_agent) \
         VALUES ($1, $2, '{}'::jsonb, $3, $4)",
    )
    .bind(OWNER_USER_ID)
    .bind(REFUSED_EVENT)
    .bind(ip)
    .bind(user_agent)
    .execute(pool)
    .await?;
    let retired = sqlx::query(
        "UPDATE app_pair_token t SET expires_at = now() \
         WHERE t.status = 'authorized' AND t.expires_at > now() AND t.kind <> 'review' \
           AND (SELECT count(*) FROM app_auth_event e \
                WHERE e.event_type = $1 AND e.occurred_at >= t.created_at) >= $2",
    )
    .bind(REFUSED_EVENT)
    .bind(MAX_REFUSALS_PER_CODE)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(retired)
}

/// Revoke earlier device rows of the same install, the one `install_id`
/// names, other than `keep`. An app mints a new key each time it pairs, so
/// pairing again after "Forget this server" is a new row, and without this
/// the old row and its key stay allowed beside it. Same kind only, so a Mac's
/// app and its collector, which share a machine, never retire each other.
pub(crate) async fn retire_earlier_rows(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    keep: &str,
    kind: &str,
    install_id: &str,
) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query(
        "UPDATE app_device SET revoked_at = now(), push_address = NULL, push_address_at = NULL \
         WHERE revoked_at IS NULL AND id <> $1 AND kind = $2 AND device_info->>'install_id' = $3",
    )
    .bind(keep)
    .bind(kind)
    .bind(install_id)
    .execute(&mut **tx)
    .await?
    .rows_affected())
}

/// How long a key a paired computer enrolled for a phone (the handoff QR,
/// `api::devices::enroll_peer`) may wait for the phone's first connection.
/// The QR lasts five minutes; this leaves room for a slow first dial.
const UNARRIVED_PEER_MIN: i64 = 15;

/// Revoke every enrolled device that has never connected and is older than
/// `UNARRIVED_PEER_MIN`. The Add-device sheet revokes the key it enrolled
/// when it closes unused, but a sheet that never closes cleanly (the app
/// quit, the computer slept) leaves it allowed; this is the backstop. Runs
/// when a code is minted and when a device pairs. Returns how many it revoked.
pub(crate) async fn revoke_unarrived_peers(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let revoked = sqlx::query(
        "UPDATE app_device d SET revoked_at = now(), push_address = NULL, push_address_at = NULL \
         WHERE d.revoked_at IS NULL AND d.last_seen_at IS NULL AND d.endpoint_id IS NOT NULL \
           AND d.created_at < now() - make_interval(mins => $1::int) \
           AND EXISTS (SELECT 1 FROM app_auth_event e \
                       WHERE e.device_id = d.id AND e.event_type = 'peer_enrolled')",
    )
    .bind(UNARRIVED_PEER_MIN as i32)
    .execute(pool)
    .await?
    .rows_affected();
    if revoked > 0 {
        tracing::info!(revoked, "pair: revoked enrolled devices that never connected");
        crate::relay::after_pairing_change(pool.clone()).await;
    }
    Ok(revoked)
}

/// This server's id (its iroh EndpointId, hex), for `virtues pair` to put in
/// its QR and print as a fingerprint. In the server process it is known from
/// startup; the CLI, which never binds the endpoint, derives it from the
/// stored key. `None` before the server has first started and made its key.
pub async fn server_id(pool: &PgPool) -> Option<String> {
    match crate::relay::box_endpoint_id() {
        Some(id) => Some(id),
        None => crate::relay::reach_report(pool).await.endpoint_id,
    }
}

// ─── Post-commit fan-out ────────────────────────────────────────────────────
//
// Runs AFTER the consume transaction commits — failure logs but doesn't undo
// the pairing. Shaped as its own helper so the consume handler stays the
// easy-to-read top-level flow.

/// Reconcile action templates (so per-credential `app_skills` rows are
/// fanned out) and read back the binary-name → action-id map the device
/// uses to route stream flushes to `POST /webhook/<skill_id>`. Lifted
/// out of the legacy `pair_complete_handler` so the unified pair flow
/// produces identical device-side behavior.
pub(crate) async fn assemble_skill_fanout(
    pool: &PgPool,
    device_id: &str,
) -> Result<std::collections::HashMap<String, String>, crate::Error> {
    crate::skill_templates::reconcile_templates(pool).await?;
    virtues_helpers::auth::fanout_skill_ids(pool, device_id)
        .await
        .map_err(|e| crate::Error::Other(format!("fanout_skill_ids: {e}")))
}

/// Atomically claim a pair token by its hash: locks the valid 'authorized' row
/// `FOR UPDATE` (so concurrent redeems serialize), marks it 'consumed' (a
/// standing code as well as a one-off), and returns the token id. `Ok(None)` = no valid/unexpired token. Shared by the
/// HTTP consume handler and any other enrollment path.
pub(crate) async fn claim_pair_token(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    token_hash: &str,
) -> Result<Option<String>, sqlx::Error> {
    let row: Option<(String,)> = sqlx::query_as(
        "WITH matched AS ( \
             SELECT id, kind FROM app_pair_token \
             WHERE token_hash = $1 \
               AND status = 'authorized' \
               AND expires_at > now() \
             FOR UPDATE \
         ), \
         consumed AS ( \
             UPDATE app_pair_token t \
             SET status = 'consumed', consumed_at = now() \
             FROM matched m \
             WHERE t.id = m.id \
             RETURNING t.id \
         ) \
         SELECT id FROM matched",
    )
    .bind(token_hash)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.map(|(id,)| id))
}

/// Insert the `app_device` row for a freshly-paired device. Shared by
/// `consume_handler` and `enroll_peer`.
#[allow(clippy::too_many_arguments)]
/// `seen_now` = "this device is connected AS WE WRITE THE ROW". True for the
/// consume path (the device is on the other end of the request). FALSE for a
/// peer-vouched enrollment: the laptop enrolls a key on the phone's behalf and
/// the phone has never dialled, so stamping `last_seen_at` there records a
/// connection that did not happen — and any caller waiting for that column to
/// go non-NULL as proof of arrival gets its proof at birth. That is exactly
/// what made the Add-device sheet flash green with the phone untouched, and
/// enrolled a live device per sheet-open with nobody the wiser.
pub(crate) async fn insert_device_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    device_id: &str,
    kind: &str,
    label: &str,
    device_info: &Value,
    ip: Option<&str>,
    endpoint_id: Option<&str>,
    source_id: Option<&str>,
    seen_now: bool,
) -> Result<String, sqlx::Error> {
    // Re-pairing a device that kept its iroh key sends the SAME endpoint_id.
    // Treat that as idempotent: UPDATE the existing row in place and return ITS
    // id, so the caller wires the token back-link + action fan-out to the device
    // that's actually on the allowlist. A plain INSERT would 500 on the unique
    // `app_device_endpoint_id_key`. A NULL endpoint_id (e.g. a browser) never
    // conflicts — Postgres treats NULLs as distinct — so those always insert
    // fresh with the caller-supplied id.
    let row: (String,) = sqlx::query_as(
        "INSERT INTO app_device \
         (id, user_id, kind, label, device_info, paired_from_ip, endpoint_id, source_id, last_seen_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, CASE WHEN $9 THEN now() ELSE NULL END) \
         ON CONFLICT (endpoint_id) WHERE endpoint_id IS NOT NULL AND revoked_at IS NULL DO UPDATE SET \
           kind = EXCLUDED.kind, \
           label = EXCLUDED.label, \
           device_info = EXCLUDED.device_info, \
           paired_from_ip = EXCLUDED.paired_from_ip, \
           source_id = EXCLUDED.source_id, \
           last_seen_at = CASE WHEN $9 THEN now() ELSE app_device.last_seen_at END \
         RETURNING id",
    )
    .bind(device_id)
    .bind(OWNER_USER_ID)
    .bind(kind)
    .bind(label)
    .bind(device_info)
    .bind(ip)
    .bind(endpoint_id)
    .bind(source_id)
    .bind(seen_now)
    .fetch_one(&mut **tx)
    .await?;
    Ok(row.0)
}

pub(crate) fn render_qr_svg(data: &str) -> String {
    use qrcode::{render::svg, QrCode};
    match QrCode::new(data.as_bytes()) {
        Ok(code) => code
            .render::<svg::Color<'_>>()
            .min_dimensions(240, 240)
            .quiet_zone(true)
            .dark_color(svg::Color("#000000"))
            .light_color(svg::Color("#ffffff"))
            .build(),
        Err(e) => {
            tracing::warn!("qr render failed: {e}");
            // Empty, so the page shows the address and code to type instead
            // of a frame with no code in it.
            String::new()
        }
    }
}

fn format_pair_url(token: &str) -> String {
    // URL fragment (not query): fragments never leave the browser, so the
    // token doesn't end up in proxy logs or referer headers.
    //
    // `VIRTUES_PUBLIC_URL` is the canonical override for setups where the
    // box is reachable at a different mDNS/DNS name than `virtues.local`. In
    // its absence we fall back to the documented default. We *warn* (not
    // error) so an misconfigured box still mints a URL — it just may not be
    // the right one for the network.
    let base = match std::env::var("VIRTUES_PUBLIC_URL") {
        Ok(url) => url,
        Err(_) if is_secure_environment() => {
            // The box has no TLS surface; pair URLs land on plain HTTP at the
            // canonical port. Use the box's LAN address (not `localhost`) — this
            // URL is rendered into the QR a *phone* scans, and `localhost` on a
            // phone points at the phone itself. `forward_host()` is the same
            // LAN-IP-preferring helper the `virtues pair` CLI QR uses (it falls
            // back to the mDNS name only when no address is discoverable). If
            // your network reaches the box at a different hostname, set
            // VIRTUES_PUBLIC_URL in /var/lib/virtues/virtues.env.
            format!(
                "http://{}:{}",
                crate::cli::link::forward_host(),
                crate::cli::link::INTERNAL_PORT
            )
        }
        Err(_) => {
            let port = std::env::var("VIRTUES_WEB_PORT").unwrap_or_else(|_| "5173".to_string());
            format!("http://localhost:{port}")
        }
    };
    format!("{base}/pair#t={token}")
}

fn default_label_for(kind: &str, ua: Option<&str>, info: &Option<Value>) -> String {
    // Apps usually send a structured device_info — prefer those fields.
    if let Some(Value::Object(map)) = info {
        let name = map.get("device_name").and_then(|v| v.as_str());
        let model = map.get("device_model").and_then(|v| v.as_str());
        match (name, model) {
            (Some(n), _) if !n.is_empty() => return n.to_string(),
            (_, Some(m)) if !m.is_empty() => return m.to_string(),
            _ => {}
        }
    }
    // Bare browsers can't pair (no session cookie path anymore); kinds are
    // app/sensor/cli only.
    let _ = ua;
    match kind {
        "mobile_app" => "Mobile app".to_string(),
        "desktop_app" => "Desktop app".to_string(),
        "sensor" => "Sensor".to_string(),
        "agent" => "AI agent".to_string(),
        _ => "Device".to_string(),
    }
}

#[cfg(test)]
mod consume_rate_tests {
    use super::consume_rate_key;

    fn key(peer: &str) -> Option<String> {
        consume_rate_key(&axum::http::HeaderMap::new(), Some(&peer.parse().unwrap()))
    }

    /// Any local process on a Mac connects from loopback, so loopback counts
    /// against one budget like a LAN address, in whichever form it arrives.
    #[test]
    fn loopback_is_limited_like_any_other_address() {
        for peer in ["127.0.0.1:50000", "127.0.0.2:50000", "127.255.255.254:1", "[::1]:50000", "[::ffff:127.0.0.9]:50000"] {
            assert_eq!(key(peer).as_deref(), Some("loopback"), "{peer}");
        }
        assert_eq!(key("192.168.1.20:50000").as_deref(), Some("192.168.1.20"));
        assert_eq!(key("[fd00:1:2:3:aaaa::1]:50000").as_deref(), Some("fd00:1:2:3::/64"));

        // Rotating loopback addresses does not buy a fresh budget.
        let limiter = crate::middleware::rate_limit::pair_limiter();
        let allowed = (0..20u8)
            .take_while(|i| limiter.check_and_record(&key(&format!("127.0.0.{}:50001", i + 1)).unwrap()))
            .count();
        assert_eq!(allowed, 10, "the eleventh attempt from any loopback address is refused");
        assert!(!limiter.check_and_record(&key("[::1]:50002").unwrap()), "::1 shares the bucket");
    }

    #[test]
    fn a_request_with_no_socket_peer_has_no_bucket() {
        assert_eq!(consume_rate_key(&axum::http::HeaderMap::new(), None), None);
    }
}

#[cfg(test)]
mod relay_pairing_tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::Service;
    use virtues_iroh::{PairingPeer, SecretKey};

    fn key(byte: u8) -> virtues_iroh::EndpointId {
        SecretKey::from_bytes(&[byte; 32]).public()
    }

    /// A request as `virtues/pair/1` delivers it: no socket peer, the
    /// connection's key as `PairingPeer`.
    async fn send(pool: &PgPool, path: &str, remote: virtues_iroh::EndpointId, body: Value) -> (StatusCode, Value) {
        let mut req = Request::post(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        req.extensions_mut().insert(PairingPeer(remote));
        let resp = pairing_router(pool.clone()).call(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    #[test]
    fn the_enrolled_key_must_be_the_connected_key() {
        let me = key(1);
        assert!(enrolls_own_key(Some(&me.to_string()), me));
        assert!(enrolls_own_key(Some(&format!(" {} ", me.to_string().to_uppercase())), me));
        assert!(!enrolls_own_key(Some(&key(2).to_string()), me));
        assert!(!enrolls_own_key(Some("not a key"), me));
        assert!(!enrolls_own_key(None, me));
    }

    /// A relay attempt counts against the relay bucket even when it carries a
    /// forwarded-for header or a socket address, so neither buys a new budget.
    #[test]
    fn a_relay_attempt_always_counts_against_the_relay_bucket() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert("x-forwarded-for", "192.168.1.20".parse().unwrap());
        let peer: std::net::SocketAddr = "192.168.1.21:50000".parse().unwrap();
        let (k, _) = consume_limit(true, &headers, Some(&peer)).unwrap();
        assert_eq!(k, crate::middleware::rate_limit::RELAY_PAIR_KEY);
        let (k, _) = consume_limit(false, &headers, Some(&peer)).unwrap();
        assert_eq!(k, "192.168.1.21", "plain HTTP still counts by its socket address");
    }

    /// Over the relay, a device may enroll only the key it connected with.
    /// With its own key and a live code it pairs, and the audit row says the
    /// pairing came over the relay.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_device_pairs_over_the_relay_with_its_own_key(pool: PgPool) {
        let minted = mint_pair_token(&pool, None, Some("mobile_app")).await.unwrap();
        let me = key(3);
        let body = |id: String| json!({"token": minted.token, "kind": "mobile_app", "device_node_id": id});

        let (status, reply) = send(&pool, "/api/pair/consume", me, body(key(4).to_string())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{reply}");
        assert_eq!(reply["error"], "device_key_mismatch");

        let (status, reply) = send(&pool, "/api/pair/consume", me, body(me.to_string())).await;
        assert_eq!(status, StatusCode::OK, "{reply}");
        let device_id = reply["device_id"].as_str().unwrap().to_string();

        let stored: Option<String> = sqlx::query_scalar("SELECT endpoint_id FROM app_device WHERE id = $1")
            .bind(&device_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(stored.as_deref(), Some(me.to_string().as_str()));
        let via: Option<String> = sqlx::query_scalar(
            "SELECT detail->>'via' FROM app_auth_event WHERE device_id = $1 AND event_type = 'paired'",
        )
        .bind(&device_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(via.as_deref(), Some("relay"));
    }

    /// The pairing router serves the pair code exchange and nothing else.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_pairing_router_reaches_nothing_else(pool: PgPool) {
        for path in ["/api/session", "/api/devices", "/api/pair/mint", "/api/pair/status/x"] {
            let (status, _) = send(&pool, path, key(5), json!({})).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        }
    }
}

#[cfg(test)]
mod endpoint_id_conflict_tests {
    use super::insert_device_row;
    use serde_json::json;

    /// `insert_device_row` re-pairs idempotently by naming a partial unique
    /// index as its ON CONFLICT arbiter, and Postgres infers that arbiter by
    /// PREDICATE EQUIVALENCE, not by name. So the `WHERE endpoint_id IS NOT
    /// NULL AND revoked_at IS NULL` in the statement has to keep matching the
    /// one on `app_device_endpoint_id_key` — and nothing checks that at build
    /// time, because `sqlx::query` is untyped. Drift, and re-pairing a device
    /// that kept its iroh key stops being idempotent and starts being a 500 on
    /// a unique violation, which is the exact failure the index prevents.
    ///
    /// Migration 0032 renamed the column out from under both halves, which is
    /// why this test exists at all.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn re_pairing_the_same_endpoint_id_updates_in_place(pool: sqlx::PgPool) {
        let eid = "a".repeat(64);
        let info = json!({});

        let mut tx = pool.begin().await.expect("begin");
        let first = insert_device_row(
            &mut tx, "dev_first", "desktop_app", "First", &info, None, Some(&eid), None, true,
        )
        .await
        .expect("first pair inserts - if this is a unique violation the arbiter did not infer");
        tx.commit().await.expect("commit");

        // Same key, different caller-supplied id: must return the FIRST row's
        // id, not mint a second device holding the same allowlisted key.
        let mut tx = pool.begin().await.expect("begin");
        let second = insert_device_row(
            &mut tx, "dev_second", "desktop_app", "Renamed", &info, None, Some(&eid), None, true,
        )
        .await
        .expect("re-pair updates in place");
        tx.commit().await.expect("commit");

        assert_eq!(first, second, "a re-pair must return the existing device id");

        let (count,): (i64,) = sqlx::query_as("SELECT count(*) FROM app_device")
            .fetch_one(&pool)
            .await
            .expect("count");
        assert_eq!(count, 1, "one key, one device row");

        let (label,): (String,) =
            sqlx::query_as("SELECT label FROM app_device WHERE endpoint_id = $1")
                .bind(&eid)
                .fetch_one(&pool)
                .await
                .expect("the row is addressable by the renamed column");
        assert_eq!(label, "Renamed", "the conflicting insert updated the row");
    }

    /// The standing code pairs one device, like a one-off code: the second
    /// claim of the same code finds nothing, so two devices racing with one
    /// code cannot both pair.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_standing_code_pairs_one_device(pool: sqlx::PgPool) {
        let hash = crate::api::pair::hash_token("424242");
        sqlx::query(
            "INSERT INTO app_pair_token \
             (id, token_hash, minted_via, status, kind, display_secret, authorized_at, expires_at) \
             VALUES ('pt_standing_test', $1, 'cli', 'authorized', 'standing', 'x', now(), now() + interval '20 minutes')",
        )
        .bind(&hash)
        .execute(&pool)
        .await
        .expect("insert a standing code");

        let mut tx = pool.begin().await.expect("begin");
        assert_eq!(crate::api::pair::claim_pair_token(&mut tx, &hash).await.unwrap().as_deref(), Some("pt_standing_test"));
        tx.commit().await.expect("commit");

        let mut tx = pool.begin().await.expect("begin");
        assert_eq!(crate::api::pair::claim_pair_token(&mut tx, &hash).await.unwrap(), None);
    }

    /// A NULL endpoint_id (a browser device) is outside the partial index, so
    /// those always insert fresh — Postgres treats NULLs as distinct.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn keyless_devices_never_conflict(pool: sqlx::PgPool) {
        let info = json!({});
        for id in ["dev_a", "dev_b"] {
            let mut tx = pool.begin().await.expect("begin");
            insert_device_row(
                &mut tx, id, "desktop_app", "Browser", &info, None, None, None, false,
            )
            .await
            .expect("a keyless device inserts fresh");
            tx.commit().await.expect("commit");
        }
        let (count,): (i64,) = sqlx::query_as("SELECT count(*) FROM app_device")
            .fetch_one(&pool)
            .await
            .expect("count");
        assert_eq!(count, 2, "NULLs are distinct - keyless devices do not collide");
    }
}

#[cfg(test)]
mod pairing_trust_tests {
    use super::*;

    async fn code(pool: &PgPool, id: &str, kind: &str, minted_ago_min: i64) {
        sqlx::query(
            "INSERT INTO app_pair_token \
             (id, token_hash, minted_via, status, kind, authorized_at, expires_at, created_at) \
             VALUES ($1, $1, 'cli', 'authorized', $2, now(), now() + interval '20 minutes', \
                     now() - make_interval(mins => $3::int))",
        )
        .bind(id)
        .bind(kind)
        .bind(minted_ago_min as i32)
        .execute(pool)
        .await
        .expect("insert a code");
    }

    async fn live(pool: &PgPool, id: &str) -> bool {
        sqlx::query_scalar("SELECT expires_at > now() FROM app_pair_token WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .expect("read the code")
    }

    /// Guesses from many addresses together still reach a limit on one code,
    /// and the count lives in the database, so a restart does not reset it.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_code_dies_after_its_refusals_from_every_address(pool: PgPool) {
        code(&pool, "pt_standing", "standing", 0).await;
        code(&pool, "pt_review", "review", 0).await;
        for i in 0..MAX_REFUSALS_PER_CODE - 1 {
            let retired = note_refused_code(&pool, Some(format!("192.168.1.{i}")), None).await.unwrap();
            assert_eq!(retired, 0, "refusal {i} is under the limit");
        }
        assert!(live(&pool, "pt_standing").await);
        assert_eq!(note_refused_code(&pool, Some("10.0.0.9".into()), None).await.unwrap(), 1);
        assert!(!live(&pool, "pt_standing").await, "the limit counts every address together");
        assert!(live(&pool, "pt_review").await, "the review code is left alone");

        // A code minted after those refusals starts with its full budget.
        code(&pool, "pt_fresh", "oneoff", -1).await;
        assert_eq!(note_refused_code(&pool, None, None).await.unwrap(), 0);
        assert!(live(&pool, "pt_fresh").await);
    }

    async fn device(pool: &PgPool, id: &str, endpoint: &str, info: Value, seen: bool) {
        let mut tx = pool.begin().await.unwrap();
        insert_device_row(&mut tx, id, "desktop_app", "Mac", &info, None, Some(endpoint), None, seen).await.unwrap();
        tx.commit().await.unwrap();
    }

    async fn revoked(pool: &PgPool, id: &str) -> bool {
        sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM app_device WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    /// Pairing again from the same install retires the row the earlier
    /// pairing made, whose key would otherwise stay allowed.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn pairing_again_retires_the_earlier_row_of_that_install(pool: PgPool) {
        device(&pool, "dev_old", &"a".repeat(64), json!({"install_id": "i1"}), true).await;
        device(&pool, "dev_other", &"b".repeat(64), json!({"install_id": "i2"}), true).await;
        device(&pool, "dev_new", &"c".repeat(64), json!({"install_id": "i1"}), true).await;
        let mut tx = pool.begin().await.unwrap();
        assert_eq!(retire_earlier_rows(&mut tx, "dev_new", "desktop_app", "i1").await.unwrap(), 1);
        tx.commit().await.unwrap();
        assert!(revoked(&pool, "dev_old").await);
        assert!(!revoked(&pool, "dev_new").await);
        assert!(!revoked(&pool, "dev_other").await, "another install is untouched");
        let mut tx = pool.begin().await.unwrap();
        assert_eq!(
            retire_earlier_rows(&mut tx, "dev_x", "mobile_app", "i2").await.unwrap(),
            0,
            "another kind on the same install is untouched"
        );
    }

    /// A key enrolled for a phone that never connected stops being allowed
    /// once it is old enough. One that connected, or that is still new, stays.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_enrolled_key_that_never_connected_is_revoked(pool: PgPool) {
        for (id, endpoint, seen) in [("dev_gone", "d", false), ("dev_came", "e", true), ("dev_new", "f", false), ("dev_paired", "g", false)] {
            device(&pool, id, &endpoint.repeat(64), json!({}), seen).await;
            if id != "dev_paired" {
                crate::api::audit::record(&pool, Some(id), "peer_enrolled", json!({}), None, None).await;
            }
        }
        sqlx::query("UPDATE app_device SET created_at = now() - interval '1 hour' WHERE id <> 'dev_new'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(revoke_unarrived_peers(&pool).await.unwrap(), 1);
        assert!(revoked(&pool, "dev_gone").await);
        assert!(!revoked(&pool, "dev_came").await, "it connected");
        assert!(!revoked(&pool, "dev_new").await, "it may still arrive");
        assert!(!revoked(&pool, "dev_paired").await, "not an enrolled key");
    }
}

#[cfg(test)]
mod source_resolution_tests {
    use super::resolve_source_id;

    // The sources catalog is compiled in (`include_str!(sources.toml)`), so
    // `lookup_source` resolves real ids here without a DB.

    #[test]
    fn mobile_app_defaults_to_ios() {
        assert_eq!(resolve_source_id("mobile_app", None).unwrap(), "ios");
        // explicit ios works too
        assert_eq!(resolve_source_id("mobile_app", Some("ios")).unwrap(), "ios");
    }

    #[test]
    fn desktop_app_without_source_is_sentinel_no_fanout() {
        // The desktop app pairs as desktop_app with NO source — it must get
        // "__device__" so mac_ingest never fans out to it.
        assert_eq!(resolve_source_id("desktop_app", None).unwrap(), "__device__");
    }

    #[test]
    fn collector_declares_explicit_source() {
        // mac-source sends source="mac" → its credential matches the
        // mac_ingest template's source and fans out.
        assert_eq!(resolve_source_id("desktop_app", Some("mac")).unwrap(), "mac");
    }

    #[test]
    fn sensor_without_source_is_sentinel() {
        assert_eq!(resolve_source_id("sensor", None).unwrap(), "__device__");
    }

    #[test]
    fn invalid_source_is_rejected_not_silently_downgraded() {
        // A typo must be a loud 400 (Err), not a silent no-fan-out.
        assert!(resolve_source_id("desktop_app", Some("Mac")).is_err()); // wrong case
        assert!(resolve_source_id("desktop_app", Some("nope")).is_err());
    }

    #[test]
    fn blank_source_falls_through_to_kind_default() {
        assert_eq!(resolve_source_id("desktop_app", Some("   ")).unwrap(), "__device__");
        assert_eq!(resolve_source_id("mobile_app", Some("")).unwrap(), "ios");
    }
}
