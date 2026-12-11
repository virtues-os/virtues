//! Subscription status — two facts, not one.
//!
//! `linked` (does this box hold an api_key) and `subscribed` (does an active
//! subscription stand behind it) were the same bit until 2026-08-31. Migration
//! 0017 decoupled atlas's account identity from Stripe so that relay access and
//! second-box pairing would stop depending on payment; linking became identity,
//! and an api_key stopped implying a subscription.
//!
//! Nothing downstream was told. This endpoint kept reporting `active` for
//! anyone holding a key, so a free account read as subscribed on its owner's
//! screen — and the Stripe portal, the one control that would have corrected
//! them, answered "couldn't open it, try again" because there was no portal to
//! open. The box now asks atlas (`/account/entitlement`) rather than inferring.
//!
//! The box still does NOT gate anything on this: enforcement is server-side, in
//! the wallet. A lapsed subscription stops renewing it, the balance runs down,
//! and every metered call — hosted AI, web search, Places, Plaid — 402s. This
//! is what the UI reads to tell the owner where they stand.

use crate::error::Result;
use sqlx::PgPool;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::virtues_api::renew::{AccountLabels, Entitlement};

/// How long an answer from atlas is reused. The store polls this endpoint every
/// 60s from every open tab; entitlement changes at most a few times in a box's
/// life, so this is a cache with a heartbeat, not a poll.
const TTL: Duration = Duration::from_secs(300);

/// Last answer atlas gave, and when. Held across the TTL, and held INDEFINITELY
/// when atlas is unreachable — an outage must not read as "your subscription
/// ended". Process-local by design: a restart re-asks, which costs one request.
static CACHE: OnceLock<Mutex<Option<(Instant, Entitlement)>>> = OnceLock::new();

fn cache() -> &'static Mutex<Option<(Instant, Entitlement)>> {
    CACHE.get_or_init(|| Mutex::new(None))
}

/// The account's email and renewal date from atlas's last answer. Written with
/// `CACHE` and kept through an outage the same way.
static LABELS: Mutex<Option<AccountLabels>> = Mutex::new(None);

fn last_known_labels() -> AccountLabels {
    LABELS.lock().ok().and_then(|l| l.clone()).unwrap_or_default()
}

/// Drop the cached answer. Called when the box links or re-links, so the UI
/// reflects a fresh subscription immediately instead of up to `TTL` later.
pub fn invalidate() {
    if let Ok(mut c) = cache().lock() {
        *c = None;
    }
    if let Ok(mut l) = LABELS.lock() {
        *l = None;
    }
}

/// The last answer atlas gave, whatever its age — for callers that need a
/// sentence right now (a metered 402 deciding between "subscribe" and "top
/// up") and cannot wait on a network round-trip. `None` = never asked.
pub fn last_known_entitlement() -> Option<Entitlement> {
    cache().lock().ok().and_then(|c| c.map(|(_, e)| e))
}

/// Ask atlas, or reuse a recent answer. `None` means we have never had one and
/// could not get one now — the caller reports "unknown", never "unsubscribed".
/// `fresh` skips the cache: the UI passes it while it waits on a checkout the
/// owner just opened, so a new subscription shows the moment it exists.
async fn entitlement(api_key: &str, fresh: bool) -> Option<Entitlement> {
    if !fresh {
        if let Ok(c) = cache().lock() {
            if let Some((at, e)) = *c {
                if at.elapsed() < TTL {
                    return Some(e);
                }
            }
        }
    }

    let http = crate::http_client::virtues_api_client();
    let atlas_url = crate::virtues_api::atlas_url();
    match crate::virtues_api::renew::fetch_entitlement(&http, &atlas_url, api_key).await {
        Ok((e, labels)) => {
            if let Ok(mut c) = cache().lock() {
                *c = Some((Instant::now(), e));
            }
            if let Ok(mut l) = LABELS.lock() {
                *l = Some(labels);
            }
            Some(e)
        }
        Err(e) => {
            tracing::warn!("entitlement check failed (holding last known): {e}");
            // Stale beats wrong. If we have never had an answer this is None,
            // and the UI says so rather than picking a side.
            cache().lock().ok().and_then(|c| c.map(|(_, e)| e))
        }
    }
}

/// The box's billing standing, as the UI reads it.
///
/// `status` is three-valued: `none` (no api_key, or one atlas refuses),
/// `linked` (key, no subscription) and `active` (subscribed). It was two-valued and the middle
/// case reported `active`, which is the bug this file exists to close.
/// `entitlement_known` is false when atlas could not be reached and we have no
/// cached answer — the UI shows neither standing in that case. `key_refused`
/// is true when the box holds a key that atlas refused. `email` is the
/// account's sign-in email and `renews_at` is when Stripe bills next; each is
/// null when atlas has not sent one or rejected the key.
///
/// Fully-local dev (`ENVIRONMENT=dev` + a verbatim `VIRTUES_API_KEY`, i.e. the
/// seeded local virtues-api) reports subscribed unconditionally: billing is
/// bypassed locally, so the box never claims a key, and without this the
/// frontend would nag despite AI working. Pointed at staging/prod (no verbatim
/// key) we fall through to the real signal so the genuine flow is exercised.
pub async fn get_subscription_status(pool: &PgPool, fresh: bool) -> Result<serde_json::Value> {
    if crate::middleware::auth::is_dev()
        && std::env::var("VIRTUES_API_KEY").is_ok_and(|b| !b.is_empty())
    {
        return Ok(payload("active", true, true, true, false, AccountLabels::default()));
    }

    // `?`, not `unwrap_or(false)`: a vault read error is not "no api_key", and
    // reporting it as one used to send a linked box back to the connect flow.
    let api_key = crate::virtues_api::renew::read_api_key(pool).await?;
    let Some(api_key) = api_key else {
        // Not linked. Nothing to ask atlas about, and the answer is certain.
        return Ok(payload("none", false, false, true, false, AccountLabels::default()));
    };

    let standing = entitlement(&api_key, fresh).await;
    Ok(linked_payload(standing, last_known_labels()))
}

/// The standing of a box that holds a key, from what atlas last said.
fn linked_payload(standing: Option<Entitlement>, labels: AccountLabels) -> serde_json::Value {
    match standing {
        Some(Entitlement::Subscribed) => payload("active", true, true, true, false, labels),
        Some(Entitlement::Free) => payload("linked", true, false, true, false, labels),
        // Atlas answered and refused the key: its account was deleted, or this
        // box was removed from it. The box is not linked to anything, so it
        // reports `none` and the UI offers to connect again. Linking replaces
        // the stored key. `key_refused` lets the UI say why. This is not an
        // outage, so it must not read as "couldn't reach billing".
        Some(Entitlement::KeyUnknown) => payload("none", false, false, true, true, AccountLabels::default()),
        None => payload("linked", true, false, false, false, labels),
    }
}

/// What stands behind this box's link, for Setup's Subscription step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Payment {
    Paid,
    /// Signed in, no subscription (free, or lapsed).
    Free,
    /// atlas refuses the key: signing in again is the fix, not paying.
    DeadKey,
    /// atlas can't be asked and nothing is cached. Never read as "unpaid".
    Unknown,
}

/// When `pays` last went to atlas, answered or not. It throttles on the
/// attempt, not the answer: throttling on a cached answer's age meant an
/// outage (no fresh answer, so always stale) went to the network on every
/// call, and the getting-started state is read by every open tab's poll and
/// two or three times per chat turn.
static LAST_ASKED: Mutex<Option<Instant>> = Mutex::new(None);
/// Short, because a person is waiting on a page or a chat turn.
const PAYS_TIMEOUT: Duration = Duration::from_secs(3);
/// A cached "free" is rechecked this often: the person on the step is about
/// to pay, and the step should see it within a refresh or two, not the full
/// `TTL` later.
const RECHECK_FREE: Duration = Duration::from_secs(10);

pub async fn pays(pool: &PgPool) -> Payment {
    if crate::middleware::auth::is_dev()
        && std::env::var("VIRTUES_API_KEY").is_ok_and(|b| !b.is_empty())
    {
        return Payment::Paid;
    }
    let api_key = match crate::virtues_api::renew::read_api_key(pool).await {
        Ok(Some(k)) => k,
        // No key: nothing is linked, and the step says so on its own.
        Ok(None) => return Payment::Unknown,
        Err(e) => {
            tracing::warn!("subscription: vault read failed, entitlement unknown: {e}");
            return Payment::Unknown;
        }
    };
    let from = |e: Option<Entitlement>| match e {
        Some(Entitlement::Subscribed) => Payment::Paid,
        Some(Entitlement::Free) => Payment::Free,
        Some(Entitlement::KeyUnknown) => Payment::DeadKey,
        None => Payment::Unknown,
    };
    let cached = last_known_entitlement();
    let fresh_enough = cache().lock().ok().and_then(|c| *c).is_some_and(|(at, e)| {
        at.elapsed() < if e == Entitlement::Subscribed { TTL } else { RECHECK_FREE }
    });
    let may_ask = LAST_ASKED
        .lock()
        .map(|mut last| {
            let ok = last.is_none_or(|t| t.elapsed() >= RECHECK_FREE);
            if ok {
                *last = Some(Instant::now());
            }
            ok
        })
        .unwrap_or(false);
    if fresh_enough || !may_ask {
        return from(cached);
    }
    match tokio::time::timeout(PAYS_TIMEOUT, entitlement(&api_key, true)).await {
        Ok(e) => from(e),
        Err(_) => {
            tracing::warn!("subscription: atlas slower than {PAYS_TIMEOUT:?}, using last known");
            from(cached)
        }
    }
}

fn payload(
    status: &str,
    linked: bool,
    subscribed: bool,
    known: bool,
    key_refused: bool,
    labels: AccountLabels,
) -> serde_json::Value {
    serde_json::json!({
        "status": status,
        "linked": linked,
        "subscribed": subscribed,
        "entitlement_known": known,
        "key_refused": key_refused,
        // The Virtues account this box is linked to, as atlas last reported it.
        "email": labels.email,
        // When Stripe bills next.
        "renews_at": labels.renews_at,
        // Kept for older clients (the iOS bundle ships its own SPA build).
        // Means subscribed, which is what every consumer used it for.
        "is_active": subscribed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_key_reads_as_not_linked_and_says_why() {
        let p = linked_payload(Some(Entitlement::KeyUnknown), AccountLabels::default());
        assert_eq!(p["status"], "none");
        assert_eq!(p["linked"], false);
        assert_eq!(p["subscribed"], false);
        // Atlas answered, so the standing is known: not the outage message.
        assert_eq!(p["entitlement_known"], true);
        assert_eq!(p["key_refused"], true);
    }

    #[test]
    fn no_answer_is_unknown_and_not_refused() {
        let p = linked_payload(None, AccountLabels::default());
        assert_eq!(p["linked"], true);
        assert_eq!(p["entitlement_known"], false);
        assert_eq!(p["key_refused"], false);
    }

    #[test]
    fn a_free_account_stays_linked() {
        let p = linked_payload(Some(Entitlement::Free), AccountLabels::default());
        assert_eq!(p["status"], "linked");
        assert_eq!(p["linked"], true);
        assert_eq!(p["key_refused"], false);
    }
}
