//! A client reaches its server again soon after the server restarts.
//!
//! The server runs as a child process (this test binary, re-run as
//! `child_server`) so it can be killed the way a stopped box dies: no QUIC
//! close is sent, and the restarted process has the same key and port but
//! none of the old connection state.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use virtues_iroh::{
    build_endpoint, serve, AllowPolicy, EndpointAddr, SecretKey, StaticAllow, VirtuesIrohClient,
};

const PROBE: &[u8] = b"GET /auth/session HTTP/1.1\r\nHost: box\r\nConnection: close\r\n\r\n";
const SERVER_SEED: u8 = 11;
const CLIENT_SEED: u8 = 21;

fn key(seed: u8) -> SecretKey {
    SecretKey::from_bytes(&[seed; 32])
}

/// The child server's body. Does nothing unless `VIRTUES_TEST_CHILD_PORT` is set.
#[tokio::test]
#[ignore = "run by server_restart's tests as their server process"]
async fn child_server() {
    let Ok(port) = std::env::var("VIRTUES_TEST_CHILD_PORT") else { return };
    let port: u16 = port.parse().expect("port");
    let endpoint = build_endpoint(key(SERVER_SEED), None, Some(port)).await.expect("bind");
    let allow: Arc<dyn AllowPolicy> = Arc::new(StaticAllow::new([key(CLIENT_SEED).public()]));
    let app = axum::Router::new().route(
        "/auth/session",
        axum::routing::get(|| async { "{\"user\":{\"id\":\"u_1\"}}" }),
    );
    let _router = serve(endpoint, app, allow);
    println!("READY");
    tokio::time::sleep(Duration::from_secs(120)).await;
}

/// A running child server, killed when dropped.
struct Server(Child);

impl Server {
    fn start(port: u16) -> Self {
        let mut child = Command::new(std::env::current_exe().expect("test binary"))
            .args(["--exact", "child_server", "--ignored", "--nocapture"])
            .env("VIRTUES_TEST_CHILD_PORT", port.to_string())
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn child server");
        let out = child.stdout.take().expect("child stdout");
        let ready = BufReader::new(out).lines().map_while(Result::ok).any(|l| l.contains("READY"));
        assert!(ready, "child server exited before it was ready");
        Server(child)
    }

    /// SIGKILL: the process ends without closing its connections.
    fn kill(mut self) {
        self.0.kill().expect("kill child server");
        self.0.wait().expect("reap child server");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_udp_port() -> u16 {
    std::net::UdpSocket::bind("127.0.0.1:0").expect("bind").local_addr().expect("addr").port()
}

/// One status probe the way the phone runs it: `/auth/session`, the whole
/// thing bounded at 6 s.
async fn probe(client: &VirtuesIrohClient) -> Result<(), String> {
    match tokio::time::timeout(
        Duration::from_secs(6),
        client.request_idempotent(PROBE, Duration::from_secs(3)),
    )
    .await
    {
        Ok(Ok(body)) if String::from_utf8_lossy(&body).contains("\"user\":{") => Ok(()),
        Ok(Ok(body)) => Err(format!("unexpected answer: {}", String::from_utf8_lossy(&body))),
        Ok(Err(e)) => Err(format!("{e:#}")),
        Err(_) => Err("no answer in 6 s".into()),
    }
}

/// The connection the client held from before the restart takes a plain
/// `request` and never answers it, until QUIC's idle timeout closes it about
/// 30 s later. The probe has to get past it within its own 6 s.
#[tokio::test]
async fn the_first_probe_after_a_restart_reaches_the_server() {
    let port = free_udp_port();
    let server = Server::start(port);

    let endpoint = build_endpoint(key(CLIENT_SEED), None, None).await.expect("client bind");
    let addr = EndpointAddr::new(key(SERVER_SEED).public())
        .with_ip_addr(format!("127.0.0.1:{port}").parse().unwrap());
    let client = VirtuesIrohClient::new(endpoint, addr);
    probe(&client).await.expect("probe before the restart");

    server.kill();
    let _server = Server::start(port);

    let started = Instant::now();
    probe(&client).await.expect("first probe after the restart");
    assert!(started.elapsed() < Duration::from_secs(6), "took {:?}", started.elapsed());
}
