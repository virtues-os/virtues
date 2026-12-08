//! The shared iroh 1.x reach layer for Virtues.
//!
//! - [`build_endpoint`] constructs the node's iroh `Endpoint` (box or client),
//!   pinned to the `ring` crypto provider.
//! - [`serve`] runs the box's **existing** axum `Router` over iroh: a
//!   `ProtocolHandler` for [`VIRTUES_ALPN`] accepts bi-streams and drives each
//!   through hyper against the axum service (iroh streams implement tokio
//!   `AsyncRead`/`AsyncWrite`, so no HTTP re-framing is needed).
//! - [`VirtuesIrohClient`] dials the box by `EndpointId` + relay URL and holds a
//!   warm connection, opening a cheap bi-stream per HTTP request.
//!
//! Identity is the node's Ed25519 `EndpointId` (mutual-key auth, no CA). The box
//! enforces an [`AllowPolicy`] over paired-device EndpointIds; app-layer
//! bearer/cookie auth remains the authorization keystone on top.

mod client;
mod endpoint;
mod server;

pub mod owner_proof;
/// The hybrid post-quantum key exchange; lives in its own crate so the
/// services can use it without iroh.
pub use virtues_pqkx as pqkx;

pub use client::{is_not_allowlisted, NotAllowlisted, PathKind, VirtuesIrohClient};
pub use endpoint::{
    build_classical_probe, build_endpoint, install_crypto_provider, iroh_port, DEFAULT_IROH_PORT, DEFAULT_RELAY_URL, PAIR_ALPN,
    VIRTUES_ALPN,
};
pub use server::{
    serve, serve_with_pairing, AllowPolicy, PairingPeer, ProvenPeer, StaticAllow, CLOSE_NOT_ALLOWLISTED,
    CLOSE_PAIRING_BUSY,
};

// Re-export the iroh types callers need so they don't depend on iroh directly.
// `Watcher` is the trait behind `Endpoint::home_relay_status()`; a consumer
// that wants to know whether the relay leg is actually UP (rather than
// whether bind returned) needs it in scope to call `.get()`/`.updated()`.
// `Signature` is for proofs made with a device's own iroh key away from any
// iroh connection — the HTTP owner proof (`owner_proof`).
pub use iroh::{Endpoint, EndpointAddr, EndpointId, RelayUrl, SecretKey, Signature, Watcher};

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Router as AxumRouter};
    use iroh::endpoint::presets;
    use iroh::{Endpoint, EndpointAddr, RelayMode};
    use std::sync::Arc;

    /// Serve a real axum route over iroh and fetch it through the client — no
    /// relay, no discovery, no network (two in-process endpoints connect over a
    /// direct localhost QUIC path). Proves the serve()+client() HTTP path.
    #[tokio::test]
    async fn axum_over_iroh_roundtrip() {
        let _ = tracing_subscriber::fmt()
            .with_env_filter("virtues_iroh=debug,iroh=warn")
            .try_init();
        let server_ep = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .expect("bind server");
        let client_ep = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .expect("bind client");

        let server_id = server_ep.id();
        let client_id = client_ep.id();
        let socks = server_ep.bound_sockets();
        let port = socks
            .iter()
            .find(|s| s.is_ipv4())
            .or_else(|| socks.first())
            .map(|s| s.port())
            .expect("server bound port");

        let allow: Arc<dyn AllowPolicy> = Arc::new(StaticAllow::new([client_id]));
        let app = AxumRouter::new().route("/hello", get(|| async { "world" }));
        let _iroh_router = serve(server_ep, app, allow);

        let addr = EndpointAddr::new(server_id)
            .with_ip_addr(format!("127.0.0.1:{port}").parse().unwrap());
        let client = VirtuesIrohClient::new(client_ep, addr);

        let req = b"GET /hello HTTP/1.1\r\nHost: box\r\nConnection: close\r\n\r\n";
        let resp = client.request(req).await.expect("request");
        let text = String::from_utf8_lossy(&resp);
        assert!(text.starts_with("HTTP/1.1 200"), "unexpected status: {text}");
        assert!(text.contains("world"), "missing body: {text}");
    }

    /// A key the box has never seen is served on the pairing protocol, the
    /// request carries that key as `PairingPeer`, the connection takes one
    /// request, and the same key is still refused on the main protocol.
    #[tokio::test]
    async fn a_stranger_reaches_only_the_pairing_router() {
        use axum::{extract::Extension, routing::post};
        use tokio::io::AsyncWriteExt;

        let server_ep = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .expect("bind server");
        let client_ep = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .expect("bind client");
        let server_id = server_ep.id();
        let client_id = client_ep.id();
        let port = server_ep
            .bound_sockets()
            .iter()
            .find(|s| s.is_ipv4())
            .map(|s| s.port())
            .expect("server bound port");

        let allow: Arc<dyn AllowPolicy> = Arc::new(StaticAllow::new([]));
        let app = AxumRouter::new().route("/hello", get(|| async { "world" }));
        let pairing = AxumRouter::new().route(
            "/pair",
            post(|Extension(PairingPeer(peer)): Extension<PairingPeer>| async move { peer.to_string() }),
        );
        let _iroh_router = serve_with_pairing(server_ep, app, allow, Some(pairing));
        let addr = EndpointAddr::new(server_id).with_ip_addr(format!("127.0.0.1:{port}").parse().unwrap());

        let conn = client_ep.connect(addr.clone(), PAIR_ALPN).await.expect("pairing connect");
        let (mut send, mut recv) = conn.open_bi().await.expect("open stream");
        // Two requests, each with a body, and the send half left open until
        // the reply is in: a FIN before reading makes hyper abort
        // (`VirtuesIrohClient::request`).
        let two = b"POST /pair HTTP/1.1\r\nHost: box\r\nContent-Length: 2\r\n\r\n{}\
                    POST /pair HTTP/1.1\r\nHost: box\r\nContent-Length: 2\r\n\r\n{}";
        send.write_all(two).await.unwrap();
        let resp = recv.read_to_end(64 * 1024).await.expect("read reply");
        let _ = send.finish();
        conn.close(0u32.into(), b"done");
        let text = String::from_utf8_lossy(&resp);
        assert!(text.starts_with("HTTP/1.1 200"), "unexpected reply: {text}");
        assert!(text.contains(&client_id.to_string()), "the handler saw another key: {text}");
        assert_eq!(text.matches("HTTP/1.1").count(), 1, "one request per connection: {text}");

        let client = VirtuesIrohClient::new(client_ep, addr);
        let req = b"GET /hello HTTP/1.1\r\nHost: box\r\nConnection: close\r\n\r\n";
        let err = client.request(req).await.expect_err("the main protocol still refuses the key");
        assert!(is_not_allowlisted(&err), "refusal not recognized: {err:#}");
    }

    /// A device the box doesn't have on its allowlist gets a request error
    /// that says so (`is_not_allowlisted`), not a bare connection failure that
    /// reads the same as "the box is off".
    #[tokio::test]
    async fn a_device_off_the_allowlist_is_told_so() {
        let server_ep = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .expect("bind server");
        let client_ep = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .expect("bind client");
        let server_id = server_ep.id();
        let port = server_ep
            .bound_sockets()
            .iter()
            .find(|s| s.is_ipv4())
            .map(|s| s.port())
            .expect("server bound port");

        // Allowlist someone else entirely.
        let stranger = SecretKey::from_bytes(&[7u8; 32]).public();
        let allow: Arc<dyn AllowPolicy> = Arc::new(StaticAllow::new([stranger]));
        let app = AxumRouter::new().route("/hello", get(|| async { "world" }));
        let _iroh_router = serve(server_ep, app, allow);

        let addr = EndpointAddr::new(server_id)
            .with_ip_addr(format!("127.0.0.1:{port}").parse().unwrap());
        let client = VirtuesIrohClient::new(client_ep, addr);

        let req = b"GET /hello HTTP/1.1\r\nHost: box\r\nConnection: close\r\n\r\n";
        let err = client.request(req).await.expect_err("an unknown device must be refused");
        assert!(is_not_allowlisted(&err), "refusal not recognized: {err:#}");
    }
}
