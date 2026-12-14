//! `GET /api/web-bundle/version` + `GET /api/web-bundle/tarball`.
//!
//! The box already serves the web UI from disk (`STATIC_DIR`, wired in
//! `server/mod.rs`). These two endpoints let a *client* fetch that same build
//! instead of only rendering it live, which is what turns the box into the
//! update server for every paired client — no CDN, no cloud, over whatever
//! transport already reaches the box.
//!
//! **Why the box is the only source.** Because it is the only source certain to
//! have the API the UI calls. On 2026-08-05 a TestFlight build shipped UI
//! calling `/api/wiki/day/{date}/heart-rate?tz=…` against a box with no `tz`
//! handler, and the box silently ignored the unknown parameter — wrong
//! midnight, no error, unfindable from the UI. A bundle carrying that call can
//! only be served by a box that also has the handler.
//!
//! A client runs whatever bundle this box serves whenever its shell can run
//! it, so the UI it shows is the one built against this box's API. The
//! exception is a box that serves no bundle, where the client keeps the build
//! baked into its app. See "The box's bundle wins" in
//! `apps/web/src-tauri/src/web_bundle.rs`.
//!
//! **What is NOT here.** Applying a bundle — unpack, atomic flip, rollback —
//! is the client's job, and the `minShellVersion` in the manifest is what stops
//! a client applying a bundle its native shell cannot run. See
//! `agents/record/spa-delivery.md`. Reading the manifest and packing the
//! tarball are in `crates/virtues-web-bundle`.

use axum::{
    body::Body,
    extract::State,
    http::{header, StatusCode},
    response::IntoResponse,
    Json,
};
use serde_json::json;
use std::path::PathBuf;
use virtues_web_bundle::{read_manifest, ManifestRead, TarballCache};

use crate::server::webhook::AppState;

/// Resolve the directory the box serves the web UI from.
///
/// THE one definition. It used to be two — this and an identical literal in
/// `server/mod.rs` — under a comment saying "the two must agree, or the box
/// would hand out a manifest describing a build it is not serving". That is
/// the right requirement and a convention is the wrong way to hold it: the
/// consequence of a drift is a client told the box serves a build it does not.
/// `server/mod.rs` calls this now, so agreement is structural.
///
/// The default is relative to the process's working directory, which is what
/// makes `make dev` work from a checkout. A box sets `STATIC_DIR` outright
/// (`/usr/local/share/virtues/web`; see `cli/update.rs`).
pub fn static_dir() -> PathBuf {
    PathBuf::from(
        std::env::var("STATIC_DIR").unwrap_or_else(|_| "../../apps/web/build".to_string()),
    )
}

/// `GET /api/web-bundle/version` — what build this box is serving.
///
/// Returns the manifest verbatim: `{version, sha, channel, minShellVersion,
/// contentHash}`. A client compares `contentHash`, not `version`: dev and local
/// builds all report `dev`, and two builds of one tag can legitimately differ.
pub async fn version_handler(State(_state): State<AppState>) -> impl IntoResponse {
    match read_manifest(&static_dir()) {
        ManifestRead::Found(v) => (StatusCode::OK, Json(v)).into_response(),
        ManifestRead::Malformed => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "manifest_unreadable" })),
        )
            .into_response(),
        ManifestRead::Absent => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "no_bundle", "static_dir": static_dir().display().to_string() })),
        )
            .into_response(),
    }
}

/// `GET /api/web-bundle/tarball` — the served build as a gzipped tar.
///
/// Built in memory and kept: the build is tens of MB of tar, and every client
/// that sees a new `contentHash` asks for the same bytes. One entry, keyed by
/// that hash, is enough — a box serves one build at a time.
///
/// The manifest rides inside the archive, so an unpacked bundle carries its own
/// identity and a client never has to remember what it downloaded.
pub async fn tarball_handler(State(_state): State<AppState>) -> impl IntoResponse {
    // Blocking IO (resolve + walk + read + deflate) off the async runtime.
    let built = tokio::task::spawn_blocking(|| TARBALL_CACHE.get_or_build(&static_dir())).await;

    match built {
        Ok(Ok(Some(bytes))) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/gzip"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"virtues-web-bundle.tar.gz\"",
                ),
            ],
            Body::from(bytes),
        )
            .into_response(),
        Ok(Ok(None)) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "no_bundle" })),
        )
            .into_response(),
        Ok(Err(e)) => {
            tracing::warn!("web-bundle tarball failed: {e:#}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "tarball_failed" })),
            )
                .into_response()
        }
        Err(e) => {
            tracing::warn!("web-bundle tarball task panicked: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "tarball_failed" })),
            )
                .into_response()
        }
    }
}

static TARBALL_CACHE: TarballCache = TarballCache::new();
