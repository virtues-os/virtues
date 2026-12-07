use std::pin::Pin;
use std::sync::Arc;
use std::task::Poll;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use iroh::endpoint::{Connection, ConnectionError, RecvStream, SendStream, VarInt};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayUrl};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::sync::{Mutex, Notify};
use tokio::time::{Interval, MissedTickBehavior};

use crate::endpoint::VIRTUES_ALPN;
use crate::server::CLOSE_NOT_ALLOWLISTED;

/// The longest one dial may take. `connection()` holds its lock across the
/// dial so concurrent requests share it, which made an unbounded dial (a box
/// that is off, a path that never forms) a stall for EVERY request behind it,
/// each then dialing again in turn. A relay path legitimately takes 10-15s to
/// form, so this leaves room for that and no more.
const DIAL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

/// The box closed the connection because this device's key is not on its
/// allowlist: the device was removed, or the box was reset or restored from
/// an older backup. The box answered; it just doesn't know this device, so
/// the fix is pairing again, not waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotAllowlisted;

impl std::fmt::Display for NotAllowlisted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the server doesn't recognize this device")
    }
}

impl std::error::Error for NotAllowlisted {}

/// True when `err` (from [`VirtuesIrohClient::request`]) is the box refusing
/// this device rather than failing to answer.
pub fn is_not_allowlisted(err: &anyhow::Error) -> bool {
    err.chain().any(|e| e.is::<NotAllowlisted>())
}

/// `err`, or [`NotAllowlisted`] when the box closed `conn` for that reason.
/// The close usually lands after the request is written, so a failure at any
/// step is checked against the connection's recorded close reason.
fn explain(conn: &Connection, err: anyhow::Error) -> anyhow::Error {
    match conn.close_reason() {
        Some(ConnectionError::ApplicationClosed(close))
            if close.error_code == VarInt::from_u32(CLOSE_NOT_ALLOWLISTED) =>
        {
            anyhow::Error::new(NotAllowlisted)
        }
        _ => err,
    }
}

/// Max response body we'll buffer from a single request stream (64 MiB).
const MAX_RESPONSE: usize = 64 * 1024 * 1024;

/// How long a connection gets to hear anything at all from the box after this
/// side sends it data. A live box acknowledges data within a round trip, and
/// the acknowledgements keep arriving while a slow answer is being written.
/// Silence this long means the box behind the connection is gone: it
/// restarted, or the path to it broke.
///
/// QUIC's own idle timeout says so only after about 30 s. A restarted box
/// can't end the old connection sooner either: it keeps its identity and port
/// but loses its QUIC state, and iroh signs stateless resets with a key it
/// draws fresh in each process, so this side discards the restarted box's
/// resets. Until something closes it, the old connection takes new streams
/// and bytes and answers none of them.
const QUIET: Duration = Duration::from_secs(4);

/// The longest a live box goes without sending this side anything, with a
/// margin. Both sides send a keep-alive after 5 s without traffic, and the
/// other side acknowledges it. Silence this long at any point of a wait means
/// the box is gone even when something arrived after the request went out:
/// packets the box sent just before it died can land after that.
const SILENT: Duration = Duration::from_secs(10);

/// How often a waiting request looks at the connection's counters.
const WATCH_TICK: Duration = Duration::from_millis(250);

/// The QUIC close code this side sends when it gives up on a connection whose
/// box went quiet.
const CLOSE_BOX_QUIET: u32 = 2;

/// The largest first request on a loopback connection that
/// [`VirtuesIrohClient::proxy_stream`] keeps so it can send it again.
const RESEND_LIMIT: usize = 64 * 1024;

/// The box went quiet while this side waited on it (see [`QuietWatch`]), and
/// its connection was closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BoxQuiet;

impl std::fmt::Display for BoxQuiet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the server stopped answering on this connection")
    }
}

impl std::error::Error for BoxQuiet {}

/// Frames received on `conn` so far that show the box is alive:
/// acknowledgements (ACK, and PATH_ACK on a multipath connection), keep-alive
/// pings and stream data. They come only from packets that decrypt. The raw
/// datagram count is no use here: a restarted box answers this side's packets
/// with stateless resets this side can't use, and those count as received
/// datagrams.
fn received(conn: &Connection) -> u64 {
    let frames = conn.stats().frame_rx;
    frames.acks + frames.path_acks + frames.ping + frames.stream
}

/// Watches one connection while this side waits on it, from the moment this
/// side sends.
#[derive(Default)]
struct QuietWatch {
    armed: Option<Heard>,
    /// When the watch last looked at the connection.
    looked: Option<Instant>,
}

struct Heard {
    /// When the watch was armed, or when the box was last heard after that.
    at: Instant,
    /// [`received`] at that moment.
    frames: u64,
    /// Whether the box has been heard since the watch was armed.
    since_armed: bool,
}

/// A gap this long between two looks means this process wasn't running, as
/// when iOS suspends the app in the middle of a request. The silence across
/// the gap is the app's own, so the watch starts counting again.
const SUSPENDED: Duration = Duration::from_secs(2);

impl QuietWatch {
    /// Arm the watch when this side sends. True if it was not armed before.
    fn arm(&mut self, conn: &Connection) -> bool {
        self.arm_at(received(conn), Instant::now())
    }

    fn arm_at(&mut self, frames: u64, now: Instant) -> bool {
        if self.armed.is_some() {
            return false;
        }
        self.armed = Some(Heard { at: now, frames, since_armed: false });
        self.looked = Some(now);
        true
    }

    /// Stop watching: the box answered.
    fn disarm(&mut self) {
        self.armed = None;
    }

    fn is_armed(&self) -> bool {
        self.armed.is_some()
    }

    /// True once the box has sent nothing for [`QUIET`] since the watch was
    /// armed, or nothing for [`SILENT`] since it was last heard.
    fn box_gone(&mut self, conn: &Connection) -> bool {
        self.box_gone_at(received(conn), Instant::now())
    }

    fn box_gone_at(&mut self, frames: u64, now: Instant) -> bool {
        let looked = self.looked.replace(now);
        let Some(heard) = self.armed.as_mut() else {
            return false;
        };
        if looked.is_some_and(|t| now.duration_since(t) >= SUSPENDED) {
            heard.at = now;
            heard.frames = frames;
            return false;
        }
        if frames != heard.frames {
            *heard = Heard { at: now, frames, since_armed: true };
            return false;
        }
        now.duration_since(heard.at) >= if heard.since_armed { SILENT } else { QUIET }
    }
}

/// The box side of a loopback splice after the first answer. Each write from
/// the local side arms the watch and the box's next bytes disarm it, so a
/// request sent on a reused local connection is watched like the first one.
struct Watched<T> {
    inner: T,
    conn: Connection,
    watch: Arc<std::sync::Mutex<QuietWatch>>,
    /// Rung when a write arms the watch, so the splice's ticker runs only
    /// while a request waits.
    armed: Arc<Notify>,
}

impl<T: AsyncRead + Unpin> AsyncRead for Watched<T> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        let before = buf.filled().len();
        let polled = Pin::new(&mut this.inner).poll_read(cx, buf);
        if matches!(polled, Poll::Ready(Ok(()))) && buf.filled().len() > before {
            if let Ok(mut watch) = this.watch.lock() {
                watch.disarm();
            }
        }
        polled
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Watched<T> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let this = self.get_mut();
        // Armed before the write is accepted: a write that waits on the box's
        // flow control is a request waiting too.
        if !data.is_empty() {
            let newly = this.watch.lock().map(|mut w| w.arm(&this.conn)).unwrap_or(false);
            if newly {
                this.armed.notify_one();
            }
        }
        Pin::new(&mut this.inner).poll_write(cx, data)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

/// A ticker for a [`QuietWatch`]. After a gap it ticks once and carries on
/// from there, instead of firing every tick it missed.
fn watch_ticker() -> Interval {
    let mut tick = tokio::time::interval(WATCH_TICK);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    tick
}

/// How the box first responded to a loopback connection's first request.
enum FirstAnswer {
    /// The box's first bytes.
    Bytes(Vec<u8>),
    /// The box ended the stream without a byte, or the local client left
    /// without asking anything.
    Ended,
    /// The box side failed before answering: it went quiet, or its stream or
    /// connection broke.
    BoxFailed(anyhow::Error),
}

/// Whether [`VirtuesIrohClient::proxy_stream`] may send a first request again
/// on a fresh connection: a GET or HEAD it kept whole. Any other method could
/// change something on the box, and the box might have run it before it went
/// quiet.
fn may_resend(first: &[u8]) -> bool {
    first.len() <= RESEND_LIMIT && (first.starts_with(b"GET ") || first.starts_with(b"HEAD "))
}

/// Which network path the connection to the box is using right now — for a
/// live "Direct · LAN / Relay / Offline" status readout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathKind {
    /// Direct peer-to-peer (LAN or hole-punched) — an IP transport addr is live.
    Direct,
    /// Reached via the relay — only a relay addr is live.
    Relay,
    /// No live path (nothing connected / box unreachable).
    Offline,
}

impl PathKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            PathKind::Direct => "direct",
            PathKind::Relay => "relay",
            PathKind::Offline => "offline",
        }
    }
}

/// A client holding a warm iroh `Endpoint` + reconnecting `Connection` to the
/// box. Dials an [`EndpointAddr`] — which may carry a relay URL (remote reach),
/// direct IP addresses (LAN-direct), or both; iroh negotiates the best path and
/// upgrades to hole-punched direct when possible. Used by the desktop `:7117`
/// helper and, via C-FFI, iOS `BoxTransport`.
pub struct VirtuesIrohClient {
    endpoint: Endpoint,
    addr: EndpointAddr,
    conn: Mutex<Option<Connection>>,
}

impl VirtuesIrohClient {
    /// Dial an explicit [`EndpointAddr`] (relay and/or direct addrs).
    pub fn new(endpoint: Endpoint, addr: EndpointAddr) -> Self {
        Self { endpoint, addr, conn: Mutex::new(None) }
    }

    /// Convenience: reach the box by `EndpointId` via our relay (the common
    /// remote case; direct paths get discovered + upgraded after connecting).
    pub fn from_relay(endpoint: Endpoint, box_id: EndpointId, relay_url: RelayUrl) -> Self {
        Self::new(endpoint, EndpointAddr::new(box_id).with_relay_url(relay_url))
    }

    /// Convenience: reach the box by `EndpointId` at explicit direct addresses
    /// (LAN-direct). No relay — pure peer-to-peer on the local network. Pair
    /// this with [`build_endpoint`](crate::build_endpoint)`(secret, None, None)`
    /// for a zero-third-party dial to an unclaimed box on the same network.
    pub fn from_direct(
        endpoint: Endpoint,
        box_id: EndpointId,
        direct_addrs: impl IntoIterator<Item = std::net::SocketAddr>,
    ) -> Self {
        let mut addr = EndpointAddr::new(box_id);
        for a in direct_addrs {
            addr = addr.with_ip_addr(a);
        }
        Self::new(endpoint, addr)
    }

    async fn dial(&self) -> Result<Connection> {
        tokio::time::timeout(DIAL_TIMEOUT, self.endpoint.connect(self.addr.clone(), VIRTUES_ALPN))
            .await
            .map_err(|_| anyhow::anyhow!("dial box over iroh: no answer in {}s", DIAL_TIMEOUT.as_secs()))?
            .context("dial box over iroh")
    }

    async fn connection(&self) -> Result<Connection> {
        let mut guard = self.conn.lock().await;
        if let Some(c) = guard.clone() {
            return Ok(c);
        }
        let c = self.dial().await?;
        *guard = Some(c.clone());
        Ok(c)
    }

    async fn drop_connection(&self) {
        *self.conn.lock().await = None;
    }

    /// Drop the cached connection so the next request re-dials fresh. Call on a
    /// network change (LTE↔Wi-Fi/LAN) to recover promptly instead of waiting for
    /// a request to fail on the stale connection first.
    pub async fn drop_conn(&self) {
        self.drop_connection().await;
    }

    /// Poke iroh to re-check the network — rebind UDP sockets, re-run net-report,
    /// reconnect the relay. iroh detects most changes itself, but on iOS the
    /// socket can silently die on suspend/network-switch and iroh's one-shot
    /// rebind can fail (iroh#4289); calling this on every NWPathMonitor / foreground
    /// event heals the common case. Idempotent — safe to call liberally.
    pub async fn network_change(&self) {
        self.endpoint.network_change().await;
    }

    /// Snapshot which path the connection to the box is using *right now*, from
    /// live iroh state. `Offline` if nothing is connected — call after a request
    /// (which dials) for a fresh reading.
    ///
    /// With a cached connection this is the path iroh selected for its data. A
    /// connection keeps its relay path open beside a hole-punched one, and a
    /// direct path can be open before iroh switches to it, so "some IP
    /// address is in use" overstates Direct. Without one, it falls back to the
    /// endpoint's per-address usage, preferring `Direct` when both are live.
    /// That fallback also answers while a dial holds the connection lock, so
    /// a status readout never waits out a dial.
    pub async fn path_kind(&self) -> PathKind {
        use iroh::endpoint::TransportAddrUsage;
        let cached = self.conn.try_lock().ok().and_then(|guard| guard.clone());
        if let Some(conn) = cached.filter(|c| c.close_reason().is_none()) {
            let paths = conn.paths();
            if let Some(path) = paths.iter().find(|p| p.is_selected()) {
                return if path.is_ip() {
                    PathKind::Direct
                } else if path.is_relay() {
                    PathKind::Relay
                } else {
                    PathKind::Offline
                };
            }
        }
        let Some(info) = self.endpoint.remote_info(self.addr.id).await else {
            return PathKind::Offline;
        };
        let mut relay = false;
        for a in info.addrs() {
            if !matches!(a.usage(), TransportAddrUsage::Active) {
                continue;
            }
            if a.addr().is_ip() {
                return PathKind::Direct;
            }
            if a.addr().is_relay() {
                relay = true;
            }
        }
        if relay {
            PathKind::Relay
        } else {
            PathKind::Offline
        }
    }

    /// Send a raw HTTP/1 request over a fresh bi-stream and return the raw
    /// HTTP/1 response bytes. Transparently redials once if the warm connection
    /// has gone stale (network change, box restart, relay hiccup).
    pub async fn request(&self, raw_http: &[u8]) -> Result<Vec<u8>> {
        // Open a bi-stream on the warm connection; if that fails (stale/dead
        // cached connection), drop it, redial ONCE, and reopen. The retry covers
        // ONLY stream setup — never after the request bytes are written — so a
        // non-idempotent request is never executed twice on the box.
        let mut conn = self.connection().await?;
        let opened = match conn.open_bi().await {
            Ok(streams) => Ok(streams),
            Err(e) => {
                // A refusal is the box's answer; redialing would only be
                // refused again.
                let e = explain(&conn, anyhow::Error::new(e));
                if e.is::<NotAllowlisted>() {
                    self.drop_connection().await;
                    return Err(e);
                }
                self.drop_connection().await;
                conn = self.connection().await?;
                conn.open_bi().await
            }
        };
        let (mut send, mut recv) = match opened.context("open_bi") {
            Ok(streams) => streams,
            Err(e) => return Err(explain(&conn, e)),
        };
        // Do NOT finish() the send half before reading: on a bidirectional QUIC
        // stream that FIN reads as "peer closed" to the server's hyper, which
        // then aborts before responding. hyper completes the request from its
        // headers (Content-Length / no body) and, with `Connection: close`,
        // finishes its own send half after the response — the EOF we read to.
        let exchange = async {
            send.write_all(raw_http).await.context("write request")?;
            recv.read_to_end(MAX_RESPONSE).await.context("read response")
        };
        let resp = match self.unless_quiet(&conn, exchange).await {
            Ok(Ok(resp)) => resp,
            Ok(Err(e)) => return Err(explain(&conn, e)),
            Err(quiet) => return Err(quiet),
        };
        let _ = send.finish(); // now safe: response is in hand
        Ok(resp)
    }

    /// [`request`](Self::request), for a request the box may receive twice,
    /// such as a GET: when the box behind the cached connection went quiet,
    /// the request goes out once more on a fresh dial.
    pub async fn request_idempotent(&self, raw_http: &[u8]) -> Result<Vec<u8>> {
        match self.request(raw_http).await {
            Err(e) if e.is::<BoxQuiet>() => {
                tracing::debug!("the box stopped answering on its connection; asking again on a fresh one");
                self.request(raw_http).await
            }
            other => other,
        }
    }

    /// Await `exchange`, which sends `conn` data and waits for the answer. If
    /// the box goes quiet (see [`QuietWatch`]), give up on `conn` and return
    /// [`BoxQuiet`].
    async fn unless_quiet<T>(
        &self,
        conn: &Connection,
        exchange: impl std::future::Future<Output = T>,
    ) -> Result<T> {
        tokio::pin!(exchange);
        let mut watch = QuietWatch::default();
        watch.arm(conn);
        let mut tick = watch_ticker();
        loop {
            tokio::select! {
                out = &mut exchange => return Ok(out),
                _ = tick.tick() => {
                    if watch.box_gone(conn) {
                        self.give_up(conn).await;
                        return Err(anyhow::Error::new(BoxQuiet));
                    }
                }
            }
        }
    }

    /// Close `conn` and stop caching it, so every stream still waiting on it
    /// fails now and the next request dials again. A newer cached connection
    /// is left alone.
    async fn give_up(&self, conn: &Connection) {
        tracing::info!("the box stopped answering on its connection; closing it");
        conn.close(VarInt::from_u32(CLOSE_BOX_QUIET), b"server stopped answering");
        let mut guard = self.conn.lock().await;
        if guard.as_ref().map(Connection::stable_id) == Some(conn.stable_id()) {
            *guard = None;
        }
    }

    /// Splice a local byte stream (e.g. a browser TCP connection) to the box over
    /// a fresh iroh bi-stream, copying in both directions until either side ends.
    /// HTTP/1 keep-alive is preserved end-to-end because the box serves each
    /// bi-stream as a hyper connection. Used by the desktop `:7117` helper:
    /// one inbound TCP connection ⇄ one iroh bi-stream.
    ///
    /// The first request on the local connection is kept until the box starts
    /// answering it. When the box behind the cached connection went quiet, or
    /// that connection broke first, a GET or HEAD goes out again on a fresh
    /// dial, so the page that asked gets its answer. Later requests on the
    /// local connection (a browser reuses it) ride the same stream and are
    /// watched too. When the box goes quiet on one of those, the connection
    /// closes in [`QUIET`] and the request fails. It isn't sent again, since
    /// the splice doesn't know where in the byte stream it starts.
    pub async fn proxy_stream<S>(&self, io: &mut S) -> Result<()>
    where
        S: AsyncRead + AsyncWrite + Unpin + ?Sized,
    {
        let mut first = Vec::new();
        let mut client_done = false;
        let mut resent = false;
        loop {
            // On ANY box-side failure, drop the cached connection so the NEXT
            // inbound connection redials a fresh one — otherwise a single dead
            // box connection would wedge the whole loopback, since every
            // proxied connection shares this one warm Connection.
            let conn = self.connection().await?;
            let (mut send, mut recv) = match conn.open_bi().await {
                Ok(streams) => streams,
                Err(e) => {
                    self.drop_connection().await;
                    return Err(anyhow::Error::new(e)).context("open_bi");
                }
            };
            let answer = self
                .first_answer(&conn, io, &mut send, &mut recv, &mut first, &mut client_done)
                .await?;
            match answer {
                FirstAnswer::Bytes(bytes) => {
                    io.write_all(&bytes).await.context("write answer")?;
                    return self.splice_rest(&conn, io, recv, send).await;
                }
                FirstAnswer::Ended => return Ok(()),
                FirstAnswer::BoxFailed(e) => {
                    // A quiet box was already given up on, which also stops
                    // caching its connection.
                    if !e.is::<BoxQuiet>() {
                        self.drop_connection().await;
                    }
                    if resent || !may_resend(&first) {
                        return Err(e);
                    }
                    tracing::debug!(error = %format!("{e:#}"), "sending the first request again on a fresh connection");
                    resent = true;
                }
            }
        }
    }

    /// Forward the local client's bytes to the box until the box sends its
    /// first bytes back. What was forwarded is kept in `first`, which stops
    /// growing past [`RESEND_LIMIT`]. On a resend, `first` goes out before
    /// anything new. An `Err` is a failure on the local side.
    async fn first_answer<S>(
        &self,
        conn: &Connection,
        io: &mut S,
        send: &mut SendStream,
        recv: &mut RecvStream,
        first: &mut Vec<u8>,
        client_done: &mut bool,
    ) -> Result<FirstAnswer>
    where
        S: AsyncRead + Unpin + ?Sized,
    {
        let mut watch = QuietWatch::default();
        if !first.is_empty() {
            if let Err(e) = send.write_all(first).await {
                return Ok(FirstAnswer::BoxFailed(anyhow::Error::new(e).context("resend request")));
            }
            watch.arm(conn);
        }
        let mut from_client = vec![0u8; 16 * 1024];
        let mut from_box = vec![0u8; 16 * 1024];
        let mut tick = watch_ticker();
        loop {
            if *client_done && first.is_empty() {
                return Ok(FirstAnswer::Ended);
            }
            let watching = watch.is_armed();
            tokio::select! {
                read = io.read(&mut from_client), if !*client_done => {
                    let n = read.context("read local request")?;
                    if n == 0 {
                        // Not passed on yet: the box's hyper takes a FIN for
                        // a closed connection and doesn't answer. The splice
                        // after the first answer passes the end along.
                        *client_done = true;
                        continue;
                    }
                    let chunk = &from_client[..n];
                    if first.len() <= RESEND_LIMIT {
                        first.extend_from_slice(chunk);
                    }
                    // Watched too: a write waits on the box's flow control,
                    // which a gone box never extends.
                    watch.arm(conn);
                    let write = send.write_all(chunk);
                    tokio::pin!(write);
                    loop {
                        tokio::select! {
                            written = &mut write => {
                                if let Err(e) = written {
                                    return Ok(FirstAnswer::BoxFailed(anyhow::Error::new(e).context("write request")));
                                }
                                break;
                            }
                            _ = tick.tick() => {
                                if watch.box_gone(conn) {
                                    self.give_up(conn).await;
                                    return Ok(FirstAnswer::BoxFailed(anyhow::Error::new(BoxQuiet)));
                                }
                            }
                        }
                    }
                }
                got = recv.read(&mut from_box) => {
                    return Ok(match got {
                        Ok(Some(n)) => FirstAnswer::Bytes(from_box[..n].to_vec()),
                        Ok(None) => FirstAnswer::Ended,
                        Err(e) => FirstAnswer::BoxFailed(explain(conn, anyhow::Error::new(e).context("read answer"))),
                    });
                }
                _ = tick.tick(), if watching => {
                    if watch.box_gone(conn) {
                        self.give_up(conn).await;
                        return Ok(FirstAnswer::BoxFailed(anyhow::Error::new(BoxQuiet)));
                    }
                }
            }
        }
    }

    /// Splice the rest of a loopback connection after the box's first answer,
    /// both directions at once, with the box side [`Watched`]. The ticker runs
    /// only while a request waits.
    async fn splice_rest<S>(
        &self,
        conn: &Connection,
        io: &mut S,
        recv: RecvStream,
        send: SendStream,
    ) -> Result<()>
    where
        S: AsyncRead + AsyncWrite + Unpin + ?Sized,
    {
        let watch = Arc::new(std::sync::Mutex::new(QuietWatch::default()));
        let armed = Arc::new(Notify::new());
        let mut box_io = Watched {
            inner: tokio::io::join(recv, send),
            conn: conn.clone(),
            watch: watch.clone(),
            armed: armed.clone(),
        };
        let copy = tokio::io::copy_bidirectional(io, &mut box_io);
        tokio::pin!(copy);
        let mut tick = watch_ticker();
        loop {
            let watching = watch.lock().map(|w| w.is_armed()).unwrap_or(false);
            tokio::select! {
                copied = &mut copy => {
                    if let Err(e) = copied {
                        self.drop_connection().await;
                        return Err(e).context("proxy copy_bidirectional");
                    }
                    return Ok(());
                }
                _ = tick.tick(), if watching => {
                    let gone = watch.lock().map(|mut w| w.box_gone(conn)).unwrap_or(false);
                    if gone {
                        self.give_up(conn).await;
                        return Err(anyhow::Error::new(BoxQuiet));
                    }
                }
                _ = armed.notified(), if !watching => {}
            }
        }
    }

    /// Graceful shutdown — flush the QUIC close frame before exit.
    pub async fn close(self) {
        self.endpoint.close().await;
    }

    /// Graceful shutdown by shared reference — for `Arc`-managed callers (the
    /// uniffi/iOS FFI wrapper holds the client behind an `Arc` and can't consume
    /// it). `Endpoint::close` is idempotent, so this is safe to call once on the
    /// last handle drop. Native callers that own the client use [`close`] instead.
    pub async fn shutdown(&self) {
        self.endpoint.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Looks every tick from `from` to `to` (both after `start`), as the
    /// ticker would, with the frame count staying at `frames`. True if the
    /// watch called the box gone at `to`.
    fn look_until(watch: &mut QuietWatch, start: Instant, from: Duration, to: Duration, frames: u64) -> bool {
        let mut at = from;
        let mut gone = false;
        while at <= to {
            gone = watch.box_gone_at(frames, start + at);
            at += WATCH_TICK;
        }
        gone
    }

    #[test]
    fn a_box_that_never_answers_is_gone_after_quiet() {
        let start = Instant::now();
        let mut watch = QuietWatch::default();
        watch.arm_at(7, start);
        assert!(!look_until(&mut watch, start, WATCH_TICK, QUIET - WATCH_TICK, 7));
        assert!(look_until(&mut watch, start, QUIET, QUIET, 7));
    }

    #[test]
    fn a_box_heard_once_gets_the_longer_limit() {
        let start = Instant::now();
        let mut watch = QuietWatch::default();
        watch.arm_at(7, start);
        assert!(!watch.box_gone_at(8, start + WATCH_TICK));
        let heard = WATCH_TICK;
        assert!(!look_until(&mut watch, start, heard + WATCH_TICK, heard + SILENT - WATCH_TICK, 8));
        assert!(look_until(&mut watch, start, heard + SILENT, heard + SILENT, 8));
    }

    #[test]
    fn an_unarmed_watch_never_calls_the_box_gone() {
        let start = Instant::now();
        let mut watch = QuietWatch::default();
        assert!(!look_until(&mut watch, start, WATCH_TICK, SILENT * 2, 7));
        watch.arm_at(7, start);
        watch.disarm();
        assert!(!look_until(&mut watch, start, WATCH_TICK, SILENT * 2, 7));
    }

    /// An app suspended mid-request: no looks for a minute, then the ticker
    /// runs again. The minute is not the box's silence.
    #[test]
    fn a_gap_in_looking_starts_the_count_again() {
        let start = Instant::now();
        let mut watch = QuietWatch::default();
        watch.arm_at(7, start);
        assert!(!watch.box_gone_at(7, start + WATCH_TICK));
        let resumed = Duration::from_secs(60);
        assert!(!watch.box_gone_at(7, start + resumed), "called gone right after a suspension");
        assert!(!look_until(&mut watch, start, resumed + WATCH_TICK, resumed + QUIET - WATCH_TICK, 7));
        assert!(look_until(&mut watch, start, resumed + QUIET, resumed + QUIET, 7));
    }

    /// A dial holds the connection lock for up to [`DIAL_TIMEOUT`]; the status
    /// readout must not wait for it.
    #[tokio::test]
    async fn path_kind_answers_while_a_dial_holds_the_lock() {
        let endpoint = crate::build_endpoint(iroh::SecretKey::from_bytes(&[41; 32]), None, None)
            .await
            .expect("bind");
        let client = VirtuesIrohClient::from_direct(
            endpoint,
            iroh::SecretKey::from_bytes(&[42; 32]).public(),
            [std::net::SocketAddr::from(([127, 0, 0, 1], 9))],
        );
        let held = client.conn.lock().await;
        let kind = tokio::time::timeout(Duration::from_secs(1), client.path_kind()).await;
        drop(held);
        assert_eq!(kind.expect("path_kind waited on the dial lock"), PathKind::Offline);
        client.shutdown().await;
    }

    #[test]
    fn only_get_and_head_are_sent_again() {
        assert!(may_resend(b"GET /auth/session HTTP/1.1\r\n"));
        assert!(may_resend(b"HEAD / HTTP/1.1\r\n"));
        assert!(!may_resend(b"POST /api/devices/self/push-address HTTP/1.1\r\n"));
        assert!(!may_resend(&[b"GET ".as_slice(), &[b'a'; RESEND_LIMIT]].concat()));
    }
}
