//! `path_kind` reports the path the client's connection actually uses.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use virtues_iroh::{build_endpoint, serve, AllowPolicy, PathKind, SecretKey, StaticAllow, VirtuesIrohClient};

const PROBE: &[u8] = b"GET /hello HTTP/1.1\r\nHost: box\r\nConnection: close\r\n\r\n";

fn key(seed: u8) -> SecretKey {
    SecretKey::from_bytes(&[seed; 32])
}

fn free_udp_port() -> u16 {
    std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind").local_addr().expect("addr").port()
}

#[tokio::test]
async fn offline_before_a_dial_and_direct_after_a_lan_request() {
    let port = free_udp_port();
    let server = build_endpoint(key(31), None, Some(port)).await.expect("bind server");
    let allow: Arc<dyn AllowPolicy> = Arc::new(StaticAllow::new([key(32).public()]));
    let app = axum::Router::new().route("/hello", axum::routing::get(|| async { "hi" }));
    let _router = serve(server, app, allow);

    let endpoint = build_endpoint(key(32), None, None).await.expect("bind client");
    let client = VirtuesIrohClient::from_direct(
        endpoint,
        key(31).public(),
        [SocketAddr::from((Ipv4Addr::LOCALHOST, port))],
    );

    assert_eq!(client.path_kind().await, PathKind::Offline);
    let resp = client.request(PROBE).await.expect("request");
    assert!(String::from_utf8_lossy(&resp).ends_with("hi"), "unexpected response");
    assert_eq!(client.path_kind().await, PathKind::Direct);
    client.shutdown().await;
}
