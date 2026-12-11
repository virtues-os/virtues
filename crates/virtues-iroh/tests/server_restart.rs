//! A client reaches its server again soon after the server restarts.
//!
//! The server runs as a child process (this test binary, re-run as
//! `child_server`) so it can be killed the way a stopped box dies: no QUIC
//! close is sent, and the restarted process has the same key and port but
//! none of the old connection state.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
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
    let posts = Arc::new(AtomicU64::new(0));
    let counted = posts.clone();
    let app = axum::Router::new()
        .route("/auth/session", axum::routing::get(|| async { "{\"user\":{\"id\":\"u_1\"}}" }))
        .route(
            "/slow",
            axum::routing::get(|| async {
                tokio::time::sleep(Duration::from_secs(12)).await;
                "done"
            }),
        )
        .route(
            "/posts",
            axum::routing::get(move || {
                let posts = posts.clone();
                async move { posts.load(Ordering::SeqCst).to_string() }
            })
            .post(move || {
                let posts = counted.clone();
                async move { posts.fetch_add(1, Ordering::SeqCst).to_string() }
            }),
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

async fn client(port: u16) -> Arc<VirtuesIrohClient> {
    let endpoint = build_endpoint(key(CLIENT_SEED), None, None).await.expect("client bind");
    let addr = EndpointAddr::new(key(SERVER_SEED).public())
        .with_ip_addr(format!("127.0.0.1:{port}").parse().unwrap());
    Arc::new(VirtuesIrohClient::new(endpoint, addr))
}

/// A server with a client that holds a connection to it, then the server
/// killed and started again: the client's connection is now dead but open.
async fn restarted() -> (Arc<VirtuesIrohClient>, Server) {
    let port = free_udp_port();
    let server = Server::start(port);
    let client = client(port).await;
    let body = client.request(PROBE).await.expect("request before the restart");
    assert!(String::from_utf8_lossy(&body).contains("\"user\":{"));
    server.kill();
    (client, Server::start(port))
}

/// One request through the loopback splice, the way a page asks: written to
/// a local stream that `proxy_stream` carries to the box.
async fn through_loopback(client: &Arc<VirtuesIrohClient>, request: &[u8]) -> (Vec<u8>, anyhow::Result<()>) {
    let (mut local, mut proxied) = tokio::io::duplex(64 * 1024);
    let splice = {
        let client = client.clone();
        tokio::spawn(async move { client.proxy_stream(&mut proxied).await })
    };
    local.write_all(request).await.expect("write local request");
    let mut answer = Vec::new();
    local.read_to_end(&mut answer).await.expect("read local answer");
    drop(local);
    (answer, splice.await.expect("splice task"))
}

/// The connection the client cached before the restart takes a plain
/// `request` and never answers it, until QUIC's idle timeout closes it about
/// 30 s later. The probe has to get past it within its own 6 s.
#[tokio::test(flavor = "multi_thread")]
async fn the_first_probe_after_a_restart_reaches_the_server() {
    let (client, _server) = restarted().await;
    let started = Instant::now();
    let body = tokio::time::timeout(Duration::from_secs(6), client.request_idempotent(PROBE))
        .await
        .expect("no answer in 6 s")
        .expect("first probe after the restart");
    assert!(String::from_utf8_lossy(&body).contains("\"user\":{"));
    assert!(started.elapsed() < Duration::from_secs(6), "took {:?}", started.elapsed());
}

/// A page open in the app when its server restarts asks through the loopback.
/// The page gets its answer, sent again on a fresh connection.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_asked_for_after_a_restart_gets_its_answer() {
    let (client, _server) = restarted().await;
    let started = Instant::now();
    let (answer, splice) = tokio::time::timeout(Duration::from_secs(10), through_loopback(&client, PROBE))
        .await
        .expect("no answer in 10 s");
    splice.expect("splice");
    let answer = String::from_utf8_lossy(&answer);
    assert!(answer.starts_with("HTTP/1.1 200"), "unexpected answer: {answer}");
    assert!(answer.contains("\"user\":{"), "missing body: {answer}");
    assert!(started.elapsed() < Duration::from_secs(8), "took {:?}", started.elapsed());
}

/// Reads one whole HTTP/1 answer (headers and a Content-Length body) from a
/// local connection that stays open.
async fn read_one_answer(local: &mut tokio::io::DuplexStream) -> String {
    let mut got = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = local.read(&mut chunk).await.expect("read local answer");
        assert!(n > 0, "the local connection closed before a whole answer");
        got.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&got).into_owned();
        let Some(head_end) = text.find("\r\n\r\n") else { continue };
        let length = text[..head_end].lines().find_map(|line| {
            let line = line.to_ascii_lowercase();
            line.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().expect("length"))
        });
        if got.len() >= head_end + 4 + length.expect("a Content-Length header") {
            return text;
        }
    }
}

/// A browser sends a later request on a local connection it already used.
/// That request can't be sent again, but it fails in seconds instead of
/// waiting out QUIC's idle timeout, and the next local connection works.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_on_a_reused_local_connection_fails_soon() {
    let port = free_udp_port();
    let server = Server::start(port);
    let client = client(port).await;
    let (mut local, mut proxied) = tokio::io::duplex(64 * 1024);
    let splice = {
        let client = client.clone();
        tokio::spawn(async move { client.proxy_stream(&mut proxied).await })
    };
    let ask = b"GET /auth/session HTTP/1.1\r\nHost: box\r\n\r\n";
    local.write_all(ask).await.expect("first request");
    let answer = read_one_answer(&mut local).await;
    assert!(answer.starts_with("HTTP/1.1 200"), "unexpected answer: {answer}");

    server.kill();
    let _server = Server::start(port);
    let started = Instant::now();
    local.write_all(ask).await.expect("second request");
    let mut rest = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), local.read_to_end(&mut rest))
        .await
        .expect("the reused connection did not end in 10 s")
        .expect("read after the restart");
    assert!(rest.is_empty(), "answered: {}", String::from_utf8_lossy(&rest));
    let err = splice.await.expect("splice task").expect_err("the splice should fail");
    assert!(format!("{err:#}").contains("stopped answering"), "{err:#}");
    assert!(started.elapsed() < Duration::from_secs(8), "took {:?}", started.elapsed());

    let (answer, splice) = through_loopback(&client, PROBE).await;
    splice.expect("next local connection");
    assert!(String::from_utf8_lossy(&answer).contains("\"user\":{"));
}

/// A request that could change something is not sent twice: it fails soon,
/// and the restarted server never saw it.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_on_a_dead_connection_fails_soon_and_is_not_sent_again() {
    let (client, _server) = restarted().await;
    let post = b"POST /posts HTTP/1.1\r\nHost: box\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let started = Instant::now();
    let (answer, splice) = tokio::time::timeout(Duration::from_secs(10), through_loopback(&client, post))
        .await
        .expect("the splice did not end in 10 s");
    assert!(answer.is_empty(), "a POST was answered: {}", String::from_utf8_lossy(&answer));
    let err = splice.expect_err("the splice should fail");
    assert!(format!("{err:#}").contains("stopped answering"), "{err:#}");
    assert!(started.elapsed() < Duration::from_secs(8), "took {:?}", started.elapsed());

    let count = b"GET /posts HTTP/1.1\r\nHost: box\r\nConnection: close\r\n\r\n";
    let body = client.request(count).await.expect("count posts");
    assert!(String::from_utf8_lossy(&body).ends_with("\r\n\r\n0"), "{}", String::from_utf8_lossy(&body));
}

/// A live server that takes longer than any silence limit to answer is not
/// mistaken for a gone one: its acknowledgements and keep-alives keep arriving
/// while the answer is written.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_answer_from_a_live_server_is_not_cut_off() {
    let port = free_udp_port();
    let _server = Server::start(port);
    let client = client(port).await;
    client.request(PROBE).await.expect("warm the connection");
    let slow = b"GET /slow HTTP/1.1\r\nHost: box\r\nConnection: close\r\n\r\n";
    let started = Instant::now();
    let body = client.request(slow).await.expect("slow request");
    assert!(String::from_utf8_lossy(&body).ends_with("done"), "{}", String::from_utf8_lossy(&body));
    assert!(started.elapsed() >= Duration::from_secs(12), "took {:?}", started.elapsed());
}
