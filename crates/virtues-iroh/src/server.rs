use std::collections::HashSet;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use hyper::server::conn::http1;
use hyper_util::rt::TokioIo;
use hyper_util::service::TowerToHyperService;
use iroh::endpoint::Connection;
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, EndpointId};
use tokio::sync::Semaphore;
use tower::ServiceExt; // for Router::oneshot

use crate::endpoint::{PAIR_ALPN, VIRTUES_ALPN};

/// QUIC application close code the box sends a peer whose key is not on its
/// allowlist: a revoked device, or one paired to a box that was since reset
/// or restored. Clients read it back (`client::NotAllowlisted`) to tell "your
/// server doesn't recognize this device" from "can't reach your server".
pub const CLOSE_NOT_ALLOWLISTED: u32 = 1;

/// Decides whether a remote `EndpointId` may connect. On the box this is the set
/// of non-revoked paired-device EndpointIds — a transport-level ACL below the
/// app-layer bearer/cookie authorization.
pub trait AllowPolicy: Send + Sync + 'static {
    fn is_allowed(&self, remote: EndpointId) -> bool;
}

/// The cryptographically-proven remote `EndpointId` the current request arrived
/// on, injected into each request's extensions by [`serve`]. The box's auth layer
/// reads this to authenticate the peer by its allowlisted key. It is set ONLY here
/// — after the QUIC raw-public-key handshake proved the peer — and is a typed
/// request extension, never an HTTP header, so a client cannot forge it (the
/// plain `:8000` listener never sets it).
#[derive(Clone, Copy, Debug)]
pub struct ProvenPeer(pub EndpointId);

/// A simple in-memory allowlist that the box can hot-swap as devices pair/revoke.
#[derive(Clone, Default)]
pub struct StaticAllow(Arc<RwLock<HashSet<EndpointId>>>);

impl StaticAllow {
    pub fn new(ids: impl IntoIterator<Item = EndpointId>) -> Self {
        Self(Arc::new(RwLock::new(ids.into_iter().collect())))
    }
    /// Replace the whole allowlist (called after a pairing/revocation change).
    pub fn replace(&self, ids: impl IntoIterator<Item = EndpointId>) {
        *self.0.write().unwrap() = ids.into_iter().collect();
    }
}

impl AllowPolicy for StaticAllow {
    fn is_allowed(&self, remote: EndpointId) -> bool {
        self.0.read().unwrap().contains(&remote)
    }
}

/// QUIC application close code the box sends a pairing connection when
/// [`PAIR_MAX_CONNECTIONS`] are already open.
pub const CLOSE_PAIRING_BUSY: u32 = 2;

/// The remote `EndpointId` a [`PAIR_ALPN`] request arrived on, injected into
/// its extensions by [`serve_with_pairing`]. The key is proven by the QUIC
/// handshake but NOT allowlisted: it belongs to a device that is pairing. A
/// separate type from [`ProvenPeer`], so nothing that authenticates by
/// `ProvenPeer` can mistake a pairing device for a paired one.
#[derive(Clone, Copy, Debug)]
pub struct PairingPeer(pub EndpointId);

/// Pairing connections open at once. A real pairing holds one for under a
/// second; the cap bounds what keys the box has never seen can cost it.
pub const PAIR_MAX_CONNECTIONS: usize = 16;

/// How long a pairing connection may take from accept to response.
const PAIR_TIMEOUT: Duration = Duration::from_secs(15);

/// The most a pairing request's head may buffer. hyper's floor is 8 KiB; a
/// consume request is a few hundred bytes. The body is capped by the app.
const PAIR_MAX_BUF: usize = 16 * 1024;

/// Serve `app` (the box's existing axum `Router`) over iroh. Returns the iroh
/// `Router` handle — call `.shutdown().await` to stop gracefully.
pub fn serve(endpoint: Endpoint, app: axum::Router, allow: Arc<dyn AllowPolicy>) -> Router {
    serve_with_pairing(endpoint, app, allow, None)
}

/// [`serve`], plus `pairing` on [`PAIR_ALPN`] when given.
///
/// The pairing protocol accepts a connection from ANY key, because a device
/// that is pairing has no allowlisted key yet. That is why `pairing` must be a
/// router holding only the pair code exchange, never the full app: whatever it
/// routes, a stranger reaches. Each connection gets one request, under
/// [`PAIR_TIMEOUT`], with at most [`PAIR_MAX_CONNECTIONS`] open at once. Each
/// request carries [`PairingPeer`], so the handler can require that the key it
/// enrolls is the key that connected.
pub fn serve_with_pairing(
    endpoint: Endpoint,
    app: axum::Router,
    allow: Arc<dyn AllowPolicy>,
    pairing: Option<axum::Router>,
) -> Router {
    let builder = Router::builder(endpoint).accept(VIRTUES_ALPN, HttpHandler { app, allow });
    match pairing {
        Some(app) => builder
            .accept(PAIR_ALPN, PairHandler { app, slots: Arc::new(Semaphore::new(PAIR_MAX_CONNECTIONS)) })
            .spawn(),
        None => builder.spawn(),
    }
}

#[derive(Clone)]
struct PairHandler {
    app: axum::Router,
    slots: Arc<Semaphore>,
}

impl std::fmt::Debug for PairHandler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PairHandler")
    }
}

impl ProtocolHandler for PairHandler {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let remote = conn.remote_id();
        let Ok(_slot) = self.slots.clone().try_acquire_owned() else {
            tracing::warn!(%remote, "iroh: refusing a pairing connection — too many open");
            conn.close(CLOSE_PAIRING_BUSY.into(), b"pairing busy");
            return Ok(());
        };
        let app = self.app.clone();
        let served = tokio::time::timeout(PAIR_TIMEOUT, async move {
            let (send, recv) = conn.accept_bi().await.ok()?;
            let io = TokioIo::new(tokio::io::join(recv, send));
            let svc = TowerToHyperService::new(tower::service_fn(
                move |req: hyper::Request<hyper::body::Incoming>| {
                    let app = app.clone();
                    async move {
                        let mut req = req.map(axum::body::Body::new);
                        req.extensions_mut().insert(PairingPeer(remote));
                        app.oneshot(req).await
                    }
                },
            ));
            if let Err(e) = http1::Builder::new()
                .keep_alive(false)
                .max_buf_size(PAIR_MAX_BUF)
                .serve_connection(io, svc)
                .await
            {
                tracing::debug!(%remote, error = %e, "iroh pairing connection ended");
            }
            // The response is written; the device closes once it has read it.
            // Returning first would drop the connection under the reply.
            conn.closed().await;
            Some(())
        })
        .await;
        if served.is_err() {
            tracing::debug!(%remote, "iroh: pairing connection timed out");
        }
        Ok(())
    }
}

#[derive(Clone)]
struct HttpHandler {
    app: axum::Router,
    allow: Arc<dyn AllowPolicy>,
}

impl std::fmt::Debug for HttpHandler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HttpHandler")
    }
}

impl ProtocolHandler for HttpHandler {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let remote = conn.remote_id();
        if !self.allow.is_allowed(remote) {
            tracing::warn!(%remote, "iroh: rejecting connection — not allowlisted");
            conn.close(CLOSE_NOT_ALLOWLISTED.into(), b"not allowlisted");
            return Ok(());
        }
        // One HTTP/1 connection per bi-stream; the client opens a stream per
        // request. QUIC streams are cheap and independent.
        loop {
            let (send, recv) = match conn.accept_bi().await {
                Ok(pair) => pair,
                Err(_) => break, // peer closed the connection
            };
            let app = self.app.clone();
            tokio::spawn(async move {
                let io = TokioIo::new(tokio::io::join(recv, send));
                // Map hyper's Incoming body → axum's Body, then run the router.
                let svc = TowerToHyperService::new(tower::service_fn(
                    move |req: hyper::Request<hyper::body::Incoming>| {
                        let app = app.clone();
                        async move {
                            let mut req = req.map(axum::body::Body::new);
                            // Stamp the proven peer id so the app's auth layer can
                            // authenticate by the allowlisted key (unspoofable —
                            // typed extension set post-handshake, not a header).
                            req.extensions_mut().insert(ProvenPeer(remote));
                            app.oneshot(req).await // Router error is Infallible
                        }
                    },
                ));
                if let Err(e) = http1::Builder::new()
                    .serve_connection(io, svc)
                    .with_upgrades() // WebSocket/SSE upgrades ride the same stream
                    .await
                {
                    tracing::debug!(error = %e, "iroh http connection ended");
                }
            });
        }
        Ok(())
    }
}
