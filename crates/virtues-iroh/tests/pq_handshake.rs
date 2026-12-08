//! The hybrid group (src/pqkx.rs) in real handshakes.
//!
//! Each test restricts a side to ONE key-exchange group, so a handshake that
//! completes can only have used that group. That is how the iroh tests prove
//! X25519MLKEM768 was negotiated without iroh exposing the TLS session.

use std::sync::Arc;

use axum::{routing::get, Router};
use iroh::endpoint::presets;
use iroh::{Endpoint, EndpointAddr, RelayMode};
use rustls::crypto::{CryptoProvider, SupportedKxGroup};
use virtues_iroh::{pqkx, serve, AllowPolicy, StaticAllow, VirtuesIrohClient};

fn only(group: &'static dyn SupportedKxGroup) -> Arc<CryptoProvider> {
    let mut p = pqkx::provider();
    p.kx_groups = vec![group];
    Arc::new(p)
}

#[allow(deprecated)]
fn x25519_only() -> Arc<CryptoProvider> {
    only(rustls::crypto::ring::kx_group::X25519)
}

async fn endpoint(provider: Arc<CryptoProvider>) -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .crypto_provider(provider)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .expect("bind")
}

/// Serve `/hello` on a server endpoint, fetch it from a client endpoint.
async fn roundtrip(server: Arc<CryptoProvider>, client: Arc<CryptoProvider>) -> anyhow::Result<String> {
    let server_ep = endpoint(server).await;
    let client_ep = endpoint(client).await;
    let port = server_ep
        .bound_sockets()
        .iter()
        .find(|s| s.is_ipv4())
        .map(|s| s.port())
        .expect("server port");
    let addr = EndpointAddr::new(server_ep.id())
        .with_ip_addr(format!("127.0.0.1:{port}").parse().unwrap());
    let allow: Arc<dyn AllowPolicy> = Arc::new(StaticAllow::new([client_ep.id()]));
    let _router = serve(server_ep, Router::new().route("/hello", get(|| async { "world" })), allow);

    let client = VirtuesIrohClient::new(client_ep, addr);
    let req = b"GET /hello HTTP/1.1\r\nHost: box\r\nConnection: close\r\n\r\n";
    let resp = tokio::time::timeout(std::time::Duration::from_secs(10), client.request(req)).await??;
    Ok(String::from_utf8_lossy(&resp).into_owned())
}

#[tokio::test]
async fn iroh_connects_on_the_hybrid_alone() {
    let text = roundtrip(only(pqkx::X25519MLKEM768), only(pqkx::X25519MLKEM768))
        .await
        .expect("hybrid-only handshake");
    assert!(text.starts_with("HTTP/1.1 200") && text.contains("world"), "{text}");
}

/// The default provider on both ends: what a box and a phone will run.
#[tokio::test]
async fn iroh_connects_with_the_default_provider() {
    let text = roundtrip(pqkx::provider_arc(), pqkx::provider_arc()).await.expect("handshake");
    assert!(text.contains("world"), "{text}");
}

/// A peer on the old build (ring, X25519 only) still connects to a new one:
/// the upgrade can roll out one device at a time.
#[tokio::test]
async fn an_old_peer_still_connects() {
    let text = roundtrip(pqkx::provider_arc(), x25519_only()).await.expect("old client");
    assert!(text.contains("world"), "{text}");
    let text = roundtrip(x25519_only(), pqkx::provider_arc()).await.expect("old server");
    assert!(text.contains("world"), "{text}");
}

/// The control: without a group in common the handshake fails, so the
/// hybrid-only test above is not passing by accident.
#[tokio::test]
async fn no_common_group_fails() {
    assert!(roundtrip(only(pqkx::X25519MLKEM768), x25519_only()).await.is_err());
}

/// Interop with other implementations (BoringSSL at Cloudflare and Google),
/// which is what catches a wrong byte order: our own client and server would
/// agree with each other even if both had it backwards. Needs the network.
#[test]
#[ignore = "network: cargo test -p virtues-iroh --test pq_handshake -- --ignored"]
fn interop_with_public_servers() {
    use std::io::{Read, Write};
    for host in ["cloudflare.com", "www.google.com", "pq.cloudflareresearch.com"] {
        let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let config = rustls::ClientConfig::builder_with_provider(only(pqkx::X25519MLKEM768))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let name = host.try_into().unwrap();
        let mut conn = rustls::ClientConnection::new(Arc::new(config), name).unwrap();
        let mut sock = std::net::TcpStream::connect((host, 443)).unwrap();
        let mut tls = rustls::Stream::new(&mut conn, &mut sock);
        write!(tls, "HEAD / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").unwrap();
        let mut buf = [0u8; 12];
        tls.read_exact(&mut buf).unwrap_or_else(|e| panic!("{host}: {e}"));
        assert!(buf.starts_with(b"HTTP/1.1"), "{host}: {:?}", String::from_utf8_lossy(&buf));
        let group = conn.negotiated_key_exchange_group().unwrap().name();
        assert_eq!(group, rustls::NamedGroup::X25519MLKEM768, "{host}");
        eprintln!("{host}: {group:?}");
    }
}

/// Dial `b"nobody/serves/this"` at a server that serves only VIRTUES_ALPN,
/// and return how long the refusal took and what it said.
async fn refuse(server: Arc<CryptoProvider>, client: Arc<CryptoProvider>) -> (std::time::Duration, String) {
    let server_ep = Endpoint::builder(presets::Minimal)
        .crypto_provider(server)
        .relay_mode(RelayMode::Disabled)
        .alpns(vec![virtues_iroh::VIRTUES_ALPN.to_vec()])
        .bind()
        .await
        .unwrap();
    let client_ep = endpoint(client).await;
    let port = server_ep.bound_sockets().iter().find(|s| s.is_ipv4()).unwrap().port();
    let addr = EndpointAddr::new(server_ep.id()).with_ip_addr(format!("127.0.0.1:{port}").parse().unwrap());
    let accept = tokio::spawn(async move {
        while let Some(inc) = server_ep.accept().await {
            let _ = inc.await;
        }
    });
    let t = std::time::Instant::now();
    let r = tokio::time::timeout(std::time::Duration::from_secs(5), client_ep.connect(addr, b"nobody/serves/this")).await;
    accept.abort();
    let msg = match r {
        Err(_) => "timed out".to_string(),
        Ok(Ok(_)) => "connected".to_string(),
        Ok(Err(e)) => format!("{e:#}"),
    };
    (t.elapsed(), msg)
}

/// A small ClientHello fits one QUIC Initial packet, and a server without the
/// ALPN refuses it before any connection exists: the client hears at once.
#[tokio::test]
async fn an_unknown_alpn_is_refused_at_once_from_an_x25519_client() {
    for server in [x25519_only(), pqkx::provider_arc()] {
        let (t, m) = refuse(server, x25519_only()).await;
        assert!(m.contains("peer doesn't support any known protocol"), "{m}");
        assert!(t < std::time::Duration::from_secs(1), "{t:?}");
    }
}

/// The same refusal to a hybrid client never arrives (noq-proto 1.6.0). The
/// ClientHello carries a 1184-byte ML-KEM key, so it spans two Initial
/// packets; the server makes a connection on the first, fails the TLS
/// handshake on the second, and closes that connection without sending
/// CONNECTION_CLOSE, then drops every retransmission. The client only ever
/// times out. Successful handshakes are unaffected. Un-ignore once noq sends
/// the close; until then a hybrid dial on an ALPN the server may lack needs a
/// classical probe beside it to hear the refusal (`build_classical_probe`,
/// which reach-client's relay pairing runs).
#[tokio::test]
#[ignore = "noq-proto 1.6.0 sends no CONNECTION_CLOSE when a multi-packet handshake fails"]
async fn an_unknown_alpn_is_refused_at_once_from_a_hybrid_client() {
    let (t, m) = refuse(x25519_only(), pqkx::provider_arc()).await;
    assert!(m.contains("peer doesn't support any known protocol"), "{t:?} {m}");
}
