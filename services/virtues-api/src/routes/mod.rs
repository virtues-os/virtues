//! Route handlers for virtues-api API proxy
//!
//! Every request that costs Virtues money is proxied through virtues-api. AI
//! (`/v1/ai/*`, including web search) settles against the wallet through
//! `entitlement::settle`. Everything else is included in the subscription and
//! needs only a live wallet (`BearerAuth`), with fair-use limits on Places
//! (per day) and Plaid (banks per account, `crate::banks`).
//!
//! Routes:
//! - /v1/ai/*            - LLM chat / completions / models
//! - /v1/ai/search       - Web search (gateway-executed)
//! - /v1/dictation/token - A single-use token for live dictation (dictation.rs)
//! - /v1/voice/token     - A single-use token for one voice agent session (voice.rs)
//! - /v1/voice/speech    - One short line spoken, for the voice agent's greetings (speech.rs)
//! - /v1/places/*        - Location autocomplete
//! - /v1/unsplash/*      - Image search
//! - /v1/services/plaid/* - Bank data (keeps the master Plaid secret off the box)
//! - /v1/maps/*          - Map files for the boxes (bearer-gated, never logged)
//! - /v1/push/*          - Calendar change signals a box collects (push.rs)
//! - /v1/apns            - Apple push to an owner's phone, signed here (apns.rs)
//! - /v1/google/*, /v1/outlook/* - mail and calendar through verified apps we do not run yet (vendor.rs)
//! - /byo/spotify/callback - bounces a sign-in made with the person's own Spotify app to their box (byo.rs)
//!
//! Bank connections (Plaid) start through the OAuth proxy (`oauth.rs`,
//! via_proxy); the per-user data syncs run through the `plaid.rs` proxy so the
//! box never holds the master Plaid credential.

pub mod ai;
pub mod apns;
pub mod backgrounds;
pub mod bearer_test;
pub mod byo;
pub mod client_secret;
pub mod connections;
pub mod dictation;
pub mod search;
pub mod speech;
pub mod vendor;
pub mod voice;
pub mod health;
pub mod internal;
pub mod maps;
pub mod feedback;
pub mod oauth;
pub mod places;
pub mod plaid;
pub mod push;
pub mod streaming;
pub mod unsplash;