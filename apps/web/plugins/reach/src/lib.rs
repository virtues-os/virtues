//! In-process reach for the app, on every desktop and on the phone.
//!
//! Runs the `virtues-reach-client` core inside the app: it pairs the device,
//! persists the record (`store.rs`), and serves the box over iroh on a
//! loopback port the webview loads.

use std::net::TcpListener as StdTcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tauri::{
  plugin::{Builder, TauriPlugin},
  Manager, Runtime,
};
use virtues_reach_client::{
  outbox, BoxStore, PairedBox, SessionState, VirtuesIrohClient,
};

mod commands;
mod error;
mod ffi;
mod models;
mod notices;
mod stats;
mod store;
mod stream_state;
mod upload;
mod widget;

pub use error::{Error, Result};
use models::ReachStatus;
pub(crate) use store::FileStore;

// ─── Dev profiles ────────────────────────────────────────────────────────────
//
// `VIRTUES_PROFILE=<name>` isolates a SECOND app identity on the same machine:
// its own store dir (`virtues-<name>/` — fresh iroh key, fresh pairing, own
// outbox) and its own loopback port, derived from the name so any number of
// profiles coexist without a registry. Unset = today's behavior, bit for bit.
//
// This is a dev instrument, not a feature: env-only, no UI, launched via
// `make mac-dev PROFILE=<name>`. It exists so the box on a desk can be paired
// against for UI/pairing work while the machine's REAL pairing — and the
// collector LaunchAgent shipping the real record home — stays untouched. The
// desktop shell enforces the other half of that contract: a profiled instance
// never installs, reconciles, or kickstarts the collector (see main.rs).
//
// Mobile never sets the env, so this is inert there by construction.

/// The active dev profile name, if any. Sanitized to `[a-z0-9_-]` — a name
/// that reaches paths and ports must not carry surprises.
pub fn profile() -> Option<&'static str> {
  static P: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
  P.get_or_init(|| {
    std::env::var("VIRTUES_PROFILE").ok().and_then(|v| {
      let v = v.trim().to_ascii_lowercase();
      let ok = !v.is_empty()
        && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
      ok.then_some(v)
    })
  })
  .as_deref()
}

/// The loopback port the webview loads. The default profile is `7117` forever —
/// that number is persisted in every installed collector's endpoint and must
/// never move. A named profile hashes into a private range (7120–7199) so the
/// same name always gets the same port and profiles never fight each other or
/// prod. `VIRTUES_PROXY_PORT` overrides either, for the rare collision.
pub fn loopback_port() -> u16 {
  static PORT: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
  *PORT.get_or_init(|| {
    if let Some(p) = std::env::var("VIRTUES_PROXY_PORT")
      .ok()
      .and_then(|v| v.parse::<u16>().ok())
    {
      return p;
    }
    match profile() {
      None => 7117,
      Some(name) => {
        // FNV-1a; any stable spread works, stability across launches is the
        // requirement (the persisted reach endpoint must find the same port).
        let mut h: u32 = 0x811c_9dc5;
        for b in name.bytes() {
          h ^= u32::from(b);
          h = h.wrapping_mul(0x0100_0193);
        }
        7120 + (h % 80) as u16
      }
    }
  })
}

// ─── Process-global warm iroh client ─────────────────────────────────────────
//
// `ensure_serving` builds one warm client for the loopback + foreground drain.
// The FFI background drain (Swift-called on a sig-loc wake) can't reach Tauri
// state, so we also stash the client here — one endpoint, reused everywhere.
static WARM_CLIENT: std::sync::Mutex<Option<Arc<VirtuesIrohClient>>> =
  std::sync::Mutex::new(None);

pub(crate) fn set_warm_client(c: Arc<VirtuesIrohClient>) {
  if let Ok(mut g) = WARM_CLIENT.lock() {
    *g = Some(c);
  }
}

pub(crate) fn warm_client() -> Option<Arc<VirtuesIrohClient>> {
  WARM_CLIENT.lock().ok().and_then(|g| g.clone())
}

pub(crate) fn clear_warm_client() {
  if let Ok(mut g) = WARM_CLIENT.lock() {
    *g = None;
  }
}

// ─── Radio hygiene: endpoint parking + payload-aligned drains ────────────────
//
// iroh keeps a live endpoint chatty (QUIC path keepalives every 5s, relay ping
// every 15s, periodic re-STUN) and its transport config clamps the keepalive
// intervals, so the only way to let a phone's radio idle is to not have an
// endpoint at all between uploads. While the app is backgrounded (webview
// suspended, nobody browsing), drains tear the endpoint down afterwards and the
// next drain cold-builds one — a dial per 5-min window instead of pings every
// 5 seconds. Foreground keeps the warm client so the UI stays snappy.

/// True while the iOS app is backgrounded. Fed by Swift lifecycle observers via
/// `virtues_app_background` (ReachMonitor), seeded with the launch app state so
/// a cold background relaunch parks correctly.
static APP_BACKGROUNDED: AtomicBool = AtomicBool::new(false);

/// Rings when a collector enqueues the dominant payload (the ~5-min audio
/// chunk) so the drain fires immediately — the radio wakes when there is
/// something worth waking for, and queued location fixes ride along.
static DRAIN_NUDGE: tokio::sync::Notify = tokio::sync::Notify::const_new();

pub(crate) fn set_app_backgrounded(bg: bool) {
  APP_BACKGROUNDED.store(bg, Ordering::SeqCst);
}

pub(crate) fn app_backgrounded() -> bool {
  APP_BACKGROUNDED.load(Ordering::SeqCst)
}

/// True while the radio is expensive (cellular / Low Power Mode, not charging).
/// Fed by Swift (ReachMonitor) via `virtues_radio_constrained`. While set AND
/// backgrounded, background drains batch: hold until `CONSTRAINED_DRAIN_SECS`
/// since the last drain so ~3 audio chunks share one dial instead of one each —
/// the LTE promotion + high-power tail per dial dwarfs the payload cost.
/// Defaults false, so a build without the Swift feed behaves exactly as before.
static RADIO_CONSTRAINED: AtomicBool = AtomicBool::new(false);
const CONSTRAINED_DRAIN_SECS: u64 = 900;

pub(crate) fn set_radio_constrained(c: bool) {
  RADIO_CONSTRAINED.store(c, Ordering::SeqCst);
}

pub(crate) fn radio_constrained() -> bool {
  RADIO_CONSTRAINED.load(Ordering::SeqCst)
}

/// Instant of the last background drain attempt, for the constrained holdoff.
static LAST_BG_DRAIN: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Should a BACKGROUNDED drain run now, given radio cost? Cheap radio: always.
/// Constrained: only once per `CONSTRAINED_DRAIN_SECS`; first drain after
/// launch always runs (a cold wake may not live long enough to wait). Stamps
/// the clock when it answers yes.
pub(crate) fn bg_drain_due() -> bool {
  if !radio_constrained() {
    stamp_bg_drain();
    return true;
  }
  let mut g = match LAST_BG_DRAIN.lock() {
    Ok(g) => g,
    Err(_) => return true, // poisoned — never let bookkeeping block delivery
  };
  match *g {
    Some(t) if t.elapsed().as_secs() < CONSTRAINED_DRAIN_SECS => false,
    _ => {
      *g = Some(std::time::Instant::now());
      true
    }
  }
}

pub(crate) fn stamp_bg_drain() {
  if let Ok(mut g) = LAST_BG_DRAIN.lock() {
    *g = Some(std::time::Instant::now());
  }
}

pub(crate) fn nudge_drain() {
  DRAIN_NUDGE.notify_one();
}

/// Until when something other than an upload needs the endpoint: a wake that
/// is about to ask for a voice session, or the session itself. Parking is for
/// a backgrounded app that nobody is using, and a conversation on a locked
/// phone is someone using it.
static ENDPOINT_HELD_UNTIL: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Keep the endpoint up for `span` from now, in the background too. A hold
/// that already ends later stays.
pub fn hold_endpoint(span: std::time::Duration) {
  let until = std::time::Instant::now() + span;
  if let Ok(mut held) = ENDPOINT_HELD_UNTIL.lock() {
    if held.map_or(true, |h| h < until) {
      *held = Some(until);
    }
  }
}

/// End a hold early, and park the endpoint if the app is in the background.
pub async fn release_endpoint() {
  if let Ok(mut held) = ENDPOINT_HELD_UNTIL.lock() {
    *held = None;
  }
  if cfg!(target_os = "ios") && app_backgrounded() {
    park_endpoint("voice ended").await;
  }
}

fn endpoint_held() -> bool {
  ENDPOINT_HELD_UNTIL
    .lock()
    .ok()
    .and_then(|held| *held)
    .is_some_and(|until| std::time::Instant::now() < until)
}

/// How long a heard wake phrase holds the endpoint. The session request that
/// follows takes a hold of its own.
const WAKE_HOLD: std::time::Duration = std::time::Duration::from_secs(30);

/// The phone heard the wake phrase (`WakeTalk.swift`). The page is about to
/// ask your server for a voice session, and in the background the endpoint is
/// parked, so the dial starts now and the request does not wait for it.
/// Returns at once.
#[no_mangle]
pub extern "C" fn virtues_reach_warm() {
  hold_endpoint(WAKE_HOLD);
  tauri::async_runtime::spawn(async {
    // An unpaired phone, or a pairing that cannot be read, has nowhere to dial.
    let Some(rec) = FileStore::new().load().ok().flatten() else { return };
    let _ = ensure_client(&rec).await;
  });
}

/// Tear down the warm endpoint so nothing pings between background drains.
pub(crate) async fn park_endpoint(reason: &str) {
  if endpoint_held() {
    return;
  }
  let old = WARM_CLIENT.lock().ok().and_then(|mut g| g.take());
  if let Some(c) = old {
    // Bound the graceful close: a slow QUIC teardown on flaky cellular must
    // not outlive the caller's background-task budget. On timeout the client
    // drops abruptly — the box's side just sees a vanished peer, which is
    // exactly what an OS suspension would have produced anyway.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), c.shutdown()).await;
    stats::bump(|s| s.parks += 1);
    tracing::info!(reason, "reach endpoint parked");
  }
}

/// One dial at a time. A wake and the drain loop can both find the endpoint
/// parked, and two endpoints with this phone's key must not be up together.
static DIALING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The warm client, or a fresh cold-built one (stashed as the new warm client).
pub(crate) async fn ensure_client(rec: &PairedBox) -> Option<Arc<VirtuesIrohClient>> {
  if let Some(c) = warm_client() {
    return Some(c);
  }
  let _one = DIALING.lock().await;
  if let Some(c) = warm_client() {
    return Some(c);
  }
  match virtues_reach_client::build_client(rec).await {
    Ok(c) => {
      set_warm_client(c.clone());
      stats::bump(|s| s.dials += 1);
      Some(c)
    }
    Err(e) => {
      tracing::warn!(error = %format!("{e:#}"), "reach client build failed");
      stats::note_unreachable();
      widget::publish(true);
      None
    }
  }
}

/// One recovery at a time — NWPathMonitor + foreground can fire nearly together.
static RECOVERING: AtomicBool = AtomicBool::new(false);

/// Recover the box connection after an iOS network change / foreground.
/// Two layers (agents/record/reach-reliability.md):
///   • **L1 poke** — `Endpoint::network_change()` (rebind sockets / re-STUN /
///     relay reconnect). Heals the common case.
///   • **L2 rebuild** — if a bounded probe still fails, the iOS UDP socket is
///     wedged (iroh#4289) and a poke can't fix it, so rebuild the whole client
///     from the persisted seed (same EndpointId → pairing survives) and swap the
///     warm client. The loopback + drain read the warm client, so new pages /
///     chat / uploads immediately route through the fresh endpoint.
/// Returns: 0 healed by poke, 1 rebuilt, -1 not paired, -2 rebuild failed.
pub(crate) async fn recover_connection() -> i32 {
  if RECOVERING.swap(true, Ordering::SeqCst) {
    return 0; // already recovering
  }
  let rc = recover_inner().await;
  RECOVERING.store(false, Ordering::SeqCst);
  rc
}

async fn recover_inner() -> i32 {
  use std::time::Duration;
  // Parked by design: backgrounded with no warm client means the endpoint was
  // deliberately torn down so the radio can idle — background drains cold-build
  // their own. Rebuilding here (NWPathMonitor fires on every cellular↔Wi-Fi
  // hop in a pocket) would resurrect the keepalive chatter parking eliminated.
  if warm_client().is_none() {
    if app_backgrounded() {
      return 0;
    }
    // Parked, and the app just foregrounded: there is nothing to poke or
    // probe — skip L1's 600ms settle + 4s probe and build immediately, so the
    // resumed webview's first fetches find a client within dial time (the
    // loopback holds connections up to ~3s waiting for exactly this).
  } else {
    // L1: poke iroh to re-check the network.
    if let Some(c) = warm_client() {
      c.network_change().await;
    }
    // Let the rebind / relay reconnect settle, then probe for a live box.
    tokio::time::sleep(Duration::from_millis(600)).await;
    let alive = match warm_client() {
      Some(c) => matches!(
        tokio::time::timeout(Duration::from_secs(4), virtues_reach_client::probe_session(&c)).await,
        Ok(SessionState::Authed) | Ok(SessionState::Rejected)
      ),
      None => false,
    };
    if alive {
      return 0; // the poke healed it
    }
  }
  // L2: the socket is wedged — rebuild the whole endpoint.
  let store = FileStore::new();
  let Ok(Some(rec)) = store.load() else {
    return -1;
  };
  let old = warm_client();
  match virtues_reach_client::build_client(&rec).await {
    Ok(client) => {
      set_warm_client(client);
      stats::bump(|s| s.dials += 1);
      if let Some(old) = old {
        old.shutdown().await; // free the dead socket
      }
      tracing::info!("reach recovery: rebuilt endpoint after wedge");
      1
    }
    Err(e) => {
      tracing::warn!(error = %format!("{e:#}"), "reach recovery rebuild failed");
      -2
    }
  }
}

// ─── Credential storage ──────────────────────────────────────────────────────
//
// The 32-byte device seed is the credential. Where it lives on each platform
// is in `store.rs`: the Keychain on iOS and macOS, a file elsewhere (mode 0600
// on Unix).

/// Base dir injected from the plugin's `setup()` via Tauri's path API. Set on
/// Android, where `dirs::data_dir()` is unreliable: with no XDG vars and no
/// `HOME` it falls through to `"."`, and the process CWD on Android is `/` —
/// read-only, so both `box.json` and `outbox.sqlite` fail to write. Tauri's
/// `app_data_dir()` resolves the real app-private sandbox instead.
///
/// Left unset on desktop/iOS, which keep the `dirs`-derived path they already
/// use (changing it would strand existing pairings).
static BASE_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// `<AppSupport>/virtues/` — the app container dir holding creds + the outbox.
/// A dev profile gets `virtues-<name>/` instead: its own key, pairing, and
/// outbox, hermetically beside the real one. `pub` so the desktop shell's
/// pre-window paired check reads the same path this store writes.
pub fn virtues_dir() -> PathBuf {
  let leaf = match profile() {
    None => "virtues".to_string(),
    Some(p) => format!("virtues-{p}"),
  };
  if let Some(base) = BASE_DIR.get() {
    return base.join(leaf);
  }
  let base = dirs::data_dir()
    .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support")))
    .unwrap_or_else(|| PathBuf::from("."));
  base.join(leaf)
}

/// Initialize the shared outbox and clear any stale in-flight claims. Idempotent
/// — safe to call at launch and again after pairing (to refresh the device id).
fn init_outbox(store: &FileStore) {
  let device_id = store
    .load()
    .ok()
    .flatten()
    .and_then(|r| r.device_id)
    .unwrap_or_default();
  if let Err(e) = outbox::init(virtues_dir().join("outbox.sqlite"), &device_id, "ios_ingest") {
    tracing::warn!(error = %format!("{e:#}"), "outbox init failed");
    return;
  }
  let _ = outbox::reset_stale();
}

// ─── Plugin state ────────────────────────────────────────────────────────────

/// The address a phone on the same network would actually reach this machine at.
///
/// NOT simply the first private IPv4 the box enumerates. A laptop's list is
/// unordered and full of addresses no other device can route to — this one
/// carries two virtualization bridges (192.168.139.x, 192.168.215.x) and a VPN
/// (100.x) beside the real Wi-Fi. Offering the wrong one hands the phone an
/// address that answers nothing, and the only symptom is
/// `tcp connect error: Host is down`, which reads as "the door is broken"
/// rather than "you were given the wrong door".
///
/// So ask the routing table instead: open a UDP socket toward a public address
/// and read back the local address the kernel selected for it. `connect` on a
/// UDP socket only fixes the peer — **no packet is sent** — so this costs
/// nothing, contacts no one, and names the interface that actually carries
/// traffic. Falls back to the enumeration when there is no default route.
fn lan_address() -> Option<std::net::Ipv4Addr> {
  use std::net::{IpAddr, UdpSocket};
  let probe = UdpSocket::bind("0.0.0.0:0")
    .ok()
    .and_then(|s| s.connect("8.8.8.8:53").ok().and_then(|_| s.local_addr().ok()))
    .map(|a| a.ip());
  if let Some(IpAddr::V4(v4)) = probe {
    if !v4.is_loopback() && !v4.is_unspecified() {
      return Some(v4);
    }
  }
  virtues_reach_client::local_private_ipv4s()
    .into_iter()
    .find_map(|s| s.parse().ok())
}

/// A pairing door held open for one "Add device" window.
///
/// Kept whole so `close()` is one swap: dropping the sender shuts the task
/// down, and the counter dies with it (a new door gets a fresh budget, which
/// is correct — a human who mistyped twice and closed the sheet should not
/// meet a spent limit on their next honest attempt).
struct PairDoor {
  addr: std::net::SocketAddr,
  /// Dropped to signal shutdown; the task selects on its closure.
  _shutdown: tokio::sync::oneshot::Sender<()>,
  attempts: Arc<std::sync::atomic::AtomicU32>,
  task: tauri::async_runtime::JoinHandle<()>,
}

/// A loopback bound by `ReachState::bind_loopback`, not yet served. The port
/// itself waits in `ReachState::pending` under this ticket, so `forget` and a
/// handoff can close it while the client is still being built.
pub struct BoundLoopback {
  ticket: u64,
  rec: PairedBox,
}

pub struct ReachState {
  store: Arc<FileStore>,
  serving: AtomicBool,
  /// The loopback + drain tasks spawned by `ensure_serving`, so `forget` can abort
  /// them (freeing the loopback port + dropping the old client) and let a re-pair
  /// serve fresh without an app restart.
  tasks: std::sync::Mutex<Vec<tauri::async_runtime::JoinHandle<()>>>,
  /// The loopback bound by `bind_loopback` whose client `serve_bound` is still
  /// building, with its ticket. Held here, not in the build's future, so
  /// `forget` and a handoff can close it (freeing the port for the next
  /// pairing) and the build, when it finishes, finds it gone and stands down
  /// instead of serving an identity that was just replaced.
  pending: std::sync::Mutex<Option<(u64, StdTcpListener)>>,
  /// Numbers each `bind_loopback`, so a build only ever takes its own port.
  tickets: std::sync::atomic::AtomicU64,
  /// The pairing door, when one is open. At most one at a time — a second
  /// "Add device" sheet replaces the first rather than leaving an orphan
  /// listener bound to the LAN with nobody watching it.
  pair_door: std::sync::Mutex<Option<PairDoor>>,
}

impl ReachState {
  fn new() -> Self {
    ReachState {
      store: Arc::new(FileStore::new()),
      serving: AtomicBool::new(false),
      tasks: std::sync::Mutex::new(Vec::new()),
      pending: std::sync::Mutex::new(None),
      tickets: std::sync::atomic::AtomicU64::new(0),
      pair_door: std::sync::Mutex::new(None),
    }
  }

  /// Take the pending loopback if it is still `ticket`'s.
  fn take_pending(&self, ticket: u64) -> Option<StdTcpListener> {
    let mut slot = self.pending.lock().ok()?;
    if slot.as_ref().is_some_and(|(t, _)| *t == ticket) {
      slot.take().map(|(_, l)| l)
    } else {
      None
    }
  }

  /// Close a loopback whose client is still being built.
  fn drop_pending(&self) {
    if let Ok(mut slot) = self.pending.lock() {
      slot.take();
    }
  }

  /// Open the pairing door on this machine's LAN address for `ttl_secs`.
  ///
  /// Returns `(origin, seconds)` — the `host:port` the phone types into its
  /// pairing screen, and the window it has to do it in. Requires this device
  /// to be paired and serving: the door forwards over the same warm iroh
  /// client the loopback uses, which is what lets it work from a café while
  /// the box sits at home.
  pub async fn open_pair_door(&self, ttl_secs: u64) -> Result<(String, u64)> {
    // A door onto a box we cannot reach would accept the phone's attempt and
    // then fail it — better to refuse before anything is displayed.
    self.ensure_serving().await?;
    let client = warm_client().ok_or_else(|| Error::Reach("not connected to your box".into()))?;

    let ip = lan_address().ok_or_else(|| {
      Error::Reach("this computer has no network address a phone could reach".into())
    })?;

    // Port 0: the OS picks a free one. Deliberately NOT the loopback port —
    // that one is persisted in every installed collector's endpoint and must
    // never be exposed off-machine.
    let listener = tokio::net::TcpListener::bind((ip, 0))
      .await
      .map_err(|e| Error::Reach(format!("bind {ip}:0: {e}")))?;
    let addr = listener
      .local_addr()
      .map_err(|e| Error::Reach(e.to_string()))?;

    let attempts = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let ttl = std::time::Duration::from_secs(ttl_secs);
    let door_attempts = attempts.clone();
    let task = tauri::async_runtime::spawn(async move {
      // Two ways to close, whichever comes first: the sheet closing (sender
      // dropped) or the window expiring. The timer is the one that matters —
      // a crashed or forgotten UI must not leave the LAN listener up.
      let shutdown = async move {
        let _ = tokio::time::timeout(ttl, rx).await;
      };
      // `Arc<VirtuesIrohClient>` is itself the Forwarder impl, so the outer
      // Arc is just the trait-object box.
      let forwarder: Arc<dyn virtues_reach_client::pair_door::Forwarder> = Arc::new(client);
      if let Err(e) =
        virtues_reach_client::serve_pair_door(listener, forwarder, door_attempts, shutdown).await
      {
        tracing::warn!(error = %format!("{e:#}"), "pair door ended");
      }
    });

    // Replaces (and thereby closes) any door already open.
    if let Ok(mut g) = self.pair_door.lock() {
      *g = Some(PairDoor {
        addr,
        _shutdown: tx,
        attempts,
        task,
      });
    }
    Ok((addr.to_string(), ttl_secs))
  }

  /// Close the pairing door, if one is open.
  pub fn close_pair_door(&self) {
    let door = self.pair_door.lock().ok().and_then(|mut g| g.take());
    if let Some(d) = door {
      // Dropping `_shutdown` signals the task; abort covers a task already
      // parked inside a forwarded request.
      d.task.abort();
      tracing::info!(addr = %d.addr, "pair door: closed by request");
    }
  }

  /// `(origin, attempts_used)` for an open door, else `None`.
  pub fn pair_door_status(&self) -> Option<(String, u32)> {
    self.pair_door.lock().ok().and_then(|g| {
      g.as_ref().map(|d| {
        (
          d.addr.to_string(),
          d.attempts.load(std::sync::atomic::Ordering::SeqCst),
        )
      })
    })
  }

  /// Whether this device has a pairing record, usable or not. See
  /// [`read_pairing`] for why a record that fails to load still counts.
  pub fn is_paired(&self) -> bool {
    read_pairing(self.store.load()).0
  }

  pub fn loopback_url(&self) -> String {
    format!("http://127.0.0.1:{}", loopback_port())
  }

  /// The warm iroh client, if serving. Reads the process-global source of truth
  /// so a network-change rebuild is reflected here too.
  pub async fn client(&self) -> Option<Arc<VirtuesIrohClient>> {
    warm_client()
  }

  /// The connection to your server for a request the app sends itself. In
  /// the background the endpoint is parked between uploads, so this builds it
  /// when it is down, as "Sync now" does.
  pub async fn client_now(&self) -> Option<Arc<VirtuesIrohClient>> {
    // An unpaired phone, or a pairing that cannot be read, has no server.
    let rec = self.store.load().ok().flatten()?;
    ensure_client(&rec).await
  }

  /// Bind the loopback and start splicing to the box over iroh. Idempotent.
  /// Binds the port synchronously *first* so a webview pointed at it queues
  /// rather than gets refused, then builds the warm client and serves.
  pub async fn ensure_serving(&self) -> Result<()> {
    match self.bind_loopback()? {
      Some(bound) => self.serve_bound(bound).await,
      None => Ok(()),
    }
  }

  /// The synchronous half of `ensure_serving`: claim the serving flag and bind
  /// the loopback port. `None` when something is already serving.
  ///
  /// A launch calls this on the main thread and hands the result to
  /// `serve_bound` on a task. `bind` also listens, so the webview's first
  /// requests wait in the kernel's backlog until the client is up, and the
  /// window never waits on the network (resolving `virtues.local` off the home
  /// network can take seconds).
  pub fn bind_loopback(&self) -> Result<Option<BoundLoopback>> {
    if self.serving.swap(true, Ordering::SeqCst) {
      return Ok(None);
    }
    let bound: Result<BoundLoopback> = (|| {
      let rec = self
        .store
        .load()?
        .ok_or_else(|| Error::Reach("not paired".into()))?;

      let port = loopback_port();
      let listener = StdTcpListener::bind(("127.0.0.1", port))
        .map_err(|e| Error::Reach(format!("bind 127.0.0.1:{port}: {e}")))?;
      listener.set_nonblocking(true)?;

      // Refresh the outbox's device id now that we're definitely paired
      // (setup() may have run pre-pair with an empty id).
      init_outbox(&self.store);
      let ticket = self.tickets.fetch_add(1, Ordering::SeqCst) + 1;
      if let Ok(mut slot) = self.pending.lock() {
        *slot = Some((ticket, listener));
      }
      Ok(BoundLoopback { ticket, rec })
    })();
    match bound {
      Ok(b) => Ok(Some(b)),
      Err(e) => {
        self.serving.store(false, Ordering::SeqCst);
        Err(e)
      }
    }
  }

  /// The network half of `ensure_serving`: build the warm client, then serve
  /// the bound loopback and start the upload loop.
  pub async fn serve_bound(&self, bound: BoundLoopback) -> Result<()> {
    let BoundLoopback { ticket, rec } = bound;
    // Every failure from here to the spawn below has to put the flag back. It
    // used to stay set on a failed bind or a failed client build (a launch off
    // the home network with no relay, a port someone else held), and every
    // later call took the early return: nothing listened on the loopback again
    // until the app was killed. Only while the port is still this build's: a
    // `forget` or handoff in the meantime has reset the flag itself, and a
    // newer bind owns it now.
    let client = match virtues_reach_client::build_client(&rec).await {
      Ok(c) => c,
      Err(e) => {
        if self.take_pending(ticket).is_some() {
          self.serving.store(false, Ordering::SeqCst);
        }
        return Err(e.into());
      }
    };
    // Forgotten or replaced while the client was built: the port is closed
    // and the identity is not this device's any more. Stand down.
    let Some(std_listener) = self.take_pending(ticket) else {
      return Ok(());
    };
    // WARM_CLIENT is the single source of truth — the loopback, upload path, and
    // FFI background drain all read it, so a network-change rebuild (which swaps
    // it) is picked up everywhere without restarting anything.
    set_warm_client(client);
    stats::bump(|s| s.dials += 1);

    // Serve the loopback (webview → box). Reads the *current* warm client per
    // connection, so a rebuilt client (recovery from an iOS socket wedge) routes
    // new pages/chat/uploads through the fresh endpoint with no listener restart.
    let listener = match tokio::net::TcpListener::from_std(std_listener) {
      Ok(l) => l,
      Err(e) => {
        self.serving.store(false, Ordering::SeqCst);
        return Err(e.into());
      }
    };
    let loopback = tauri::async_runtime::spawn(async move {
      if let Err(e) = virtues_reach_client::serve_on_provider(listener, warm_client).await {
        tracing::warn!(error = %format!("{e:#}"), "reach loopback ended");
      }
    });

    // Upload loop: drain the shared outbox to the box. On mobile the tick is
    // slow and payload-aligned — `nudge_drain` (audio chunk enqueue) fires it
    // early — because every tick that touches the radio keeps it from idling.
    // Desktop stays at 20s (mains-powered).
    // (Background sync via BGTaskScheduler + sig-loc wake is wired separately.)
    let store = self.store.clone();
    let drain = tauri::async_runtime::spawn(async move {
      // iOS only, NOT cfg!(mobile): Android has no ReachMonitor feeding
      // APP_BACKGROUNDED and no audio plugin firing nudges, so a 300s tick
      // there would just make uploads 15x slower with zero parking benefit.
      let tick = std::time::Duration::from_secs(if cfg!(target_os = "ios") { 300 } else { 20 });
      loop {
        tokio::select! {
          _ = tokio::time::sleep(tick) => {}
          _ = DRAIN_NUDGE.notified() => {
            // Let the enqueue settle + coalesce near-simultaneous nudges.
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
          }
        }
        let Ok(Some(rec)) = store.load() else { continue };
        // Radio-quiet fast path: nothing due → no dial. Park a leftover warm
        // endpoint if we're backgrounded with nothing to send. An outbox ERROR
        // also takes this path (unwrap_or(true)): treating it as "something is
        // due" would dial + fail + park every tick forever — a perpetual radio
        // burn delivering nothing.
        if outbox::due_streams().map(|s| s.is_empty()).unwrap_or(true) {
          if cfg!(target_os = "ios") && app_backgrounded() {
            park_endpoint("idle").await;
          }
          continue;
        }
        // Constrained-radio holdoff (backgrounded only): batch chunks onto one
        // dial per CONSTRAINED_DRAIN_SECS instead of one per chunk. Rows are
        // durable in the outbox — this trades latency, never data. Foreground
        // drains (user watching) are never held. Park any leftover warm client
        // (e.g. the user just backgrounded): skipping the drain must not skip
        // the park, or the endpoint chatters through the whole holdoff.
        if cfg!(target_os = "ios") && app_backgrounded() && !bg_drain_due() {
          park_endpoint("held").await;
          continue;
        }
        // Warm client if present (foreground), else a cold build (parked). Reading
        // per tick also picks up a network-change rebuild or a re-pair to a
        // different box without restarting this loop.
        let Some(client) = ensure_client(&rec).await else { continue };
        match upload::drain(&client, &rec).await {
          Ok(n) if n > 0 => {
            tracing::info!("uploaded {n} records");
            // The box answered on this connection: ask for notices before it parks.
            notices::hand_off(&client, app_backgrounded()).await;
          }
          Ok(_) => {}
          Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "outbox drain failed");
            // Drop the (possibly wedged, post-network-switch) connection so the
            // next tick re-dials fresh instead of reusing a dead one forever.
            client.drop_conn().await;
          }
        }
        // Backgrounded: the webview is suspended, nothing else needs the
        // endpoint — park it so the radio sleeps until the next wake.
        if cfg!(target_os = "ios") && app_backgrounded() {
          park_endpoint("post-drain").await;
        }
      }
    });

    if let Ok(mut t) = self.tasks.lock() {
      t.push(loopback);
      t.push(drain);
    }
    Ok(())
  }

  /// Probe `/auth/session` over the warm client, bounded so a dead connection
  /// reports quickly (Unknown) instead of hanging the status call.
  async fn session(&self) -> SessionState {
    let Some(c) = self.client().await else {
      return SessionState::Unknown;
    };
    match tokio::time::timeout(
      std::time::Duration::from_secs(6),
      virtues_reach_client::probe_session(&c),
    )
    .await
    {
      Ok(s) => s,
      Err(_) => SessionState::Unknown, // timed out → treat as unreachable
    }
  }

  pub async fn status(&self) -> ReachStatus {
    let loaded = self.store.load();
    let server_fingerprint = loaded
      .as_ref()
      .ok()
      .and_then(|r| r.as_ref())
      .and_then(|r| r.box_node_id.as_deref())
      .and_then(virtues_reach_client::pair::server_fingerprint);
    let (paired, unusable) = read_pairing(loaded);
    // A launch that couldn't bring the loopback up (no network yet, no relay)
    // has no warm client, so every probe below would say "unknown" forever.
    // `/reconnect` asks for status on a timer, which makes this the retry.
    // A record that cannot be used would fail the same way on every retry.
    if paired && unusable.is_none() && !self.serving.load(Ordering::SeqCst) {
      if let Err(e) = self.ensure_serving().await {
        tracing::debug!(error = %e, "reach: loopback still can't start");
      }
    }
    // A launch builds the client on a task (`bind_loopback`, then
    // `serve_bound`). A status asked for meanwhile, as the phone's connect
    // page does at once, waits for that build, as long as the session probe
    // below would wait, instead of reading "no client" as unreachable.
    let building = || self.pending.lock().map(|p| p.is_some()).unwrap_or(false);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(6);
    while paired && building() && warm_client().is_none() && std::time::Instant::now() < deadline {
      tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    // The probe both diagnoses auth AND (re)connects, so read the live path
    // AFTER it so `path` reflects the current route rather than a cold cache.
    let session_state = if paired {
      self.session().await
    } else {
      SessionState::Unknown
    };
    let session = if !paired {
      "unpaired"
    } else {
      match session_state {
        SessionState::Authed => "authed",
        SessionState::Rejected => "rejected",
        SessionState::Unknown => "unknown",
      }
    };
    // Reachable = the box actually answered (authed or rejected are both "we
    // reached it"); Unknown/timeout = offline/unreachable.
    let reachable = matches!(session_state, SessionState::Authed | SessionState::Rejected);
    let path = if reachable {
      match self.client().await {
        Some(c) => c.path_kind().await.as_str().to_string(),
        None => "offline".into(),
      }
    } else {
      "offline".into()
    };
    let (problem, key_missing) = match unusable {
      Some(u) => (Some(u.message), u.key_missing),
      None => (None, false),
    };
    ReachStatus {
      paired,
      session: session.into(),
      loopback_url: self.loopback_url(),
      reachable,
      path,
      problem,
      key_missing,
      server_fingerprint,
    }
  }

  /// Drain the outbox to the box right now (the "Sync now" button). Returns the
  /// number of records delivered.
  pub async fn drain_now(&self) -> Result<usize> {
    let rec = match self.store.load()? {
      Some(r) => r,
      None => return Ok(0),
    };
    // Explicit user action bypasses retry backoff AND the silent-chunk
    // deferral grid — "Sync now" means everything, now. (Box dedups, so an
    // early resend is harmless.)
    if let Err(e) = outbox::clear_backoff() {
      tracing::warn!(error = %format!("{e:#}"), "clear_backoff failed");
    }
    // Cold-build if parked — "Sync now" must work even before a foreground
    // recovery has rebuilt the warm client.
    let client = match ensure_client(&rec).await {
      Some(c) => c,
      None => return Ok(0),
    };
    upload::drain(&client, &rec)
      .await
      .map_err(|e| Error::Reach(format!("{e:#}")))
  }

  /// Pair with the server at `server` using `code`. `server_id` is the id a
  /// scanned QR carried: a server that answers with any other id is refused
  /// (`virtues_reach_client::pair`).
  pub async fn pair(&self, server: &str, code: &str, server_id: Option<&str>) -> Result<ReachStatus> {
    let origin = normalize_server(server);
    // `client_kind` picks the box's device class; the name is what Devices
    // lists it under until the owner renames it.
    let (client_kind, client_id) = if cfg!(mobile) {
      ("mobile_app", "virtues-mobile")
    } else {
      ("desktop_app", "virtues-desktop")
    };
    // No version field here: this crate's own version was a never-bumped 0.1.0
    // that identified nothing, written to a key nothing read. The device's
    // real build identity arrives on its first request — the SPA stamps
    // X-Virtues-Client (with the shell's `app=` release) and the box records
    // it under `device_info.build`, the key the Devices page actually reads.
    let mut device_info = serde_json::json!({
      "device_name": device_name(),
      "os": std::env::consts::OS,
      "client": client_id,
    });
    if let Some(id) = virtues_reach_client::pair::install_id(&virtues_dir()) {
      device_info["install_id"] = serde_json::Value::String(id);
    }
    virtues_reach_client::pair::consume(self.store.as_ref(), &origin, code, client_kind, device_info, server_id)
      .await?;
    self.ensure_serving().await?;
    Ok(self.status().await)
  }

  /// Sign one HTTP request for the box with this device's paired key: the
  /// owner proof the box asks for before revealing a secret, adding a device
  /// or changing the AI key. Returns the header
  /// value; the key never leaves the store.
  pub fn sign_http_owner_proof(&self, method: &str, path: &str, nonce: &str) -> anyhow::Result<String> {
    virtues_reach_client::owner::sign_http_owner_proof(self.store.as_ref(), method, path, nonce)
  }

  /// LAPTOP SIDE of the pairing handoff: mint an identity for a phone that
  /// cannot reach the box, enroll its public half, and return the QR that
  /// carries the result. See `virtues_reach_client::handoff` for the shape and
  /// for the one security trade this makes.
  ///
  /// The seed exists only in the returned payload — never written to disk here,
  /// never logged. This machine is a courier, not a second home for it.
  pub async fn create_handoff(&self, label: Option<String>) -> Result<(String, String, String)> {
    self.ensure_serving().await?;
    let client = warm_client().ok_or_else(|| Error::Reach("not connected to your box".into()))?;

    // The box enrolls a device only with a fresh owner proof from this app.
    // A server too old to issue a nonce does not ask for one.
    let nonce_resp = client
      .request(&virtues_reach_client::owner::nonce_request())
      .await
      .map_err(|e| Error::Reach(format!("enroll failed: {e:#}")))?;
    let (nonce_status, nonce_body) =
      virtues_reach_client::http::split_response(&nonce_resp).map_err(|e| Error::Reach(e.to_string()))?;
    let proof = match virtues_reach_client::owner::parse_nonce_response(nonce_status, &nonce_body)
      .map_err(|e| Error::Reach(format!("{e:#}")))?
    {
      Some(nonce) => Some(
        self
          .sign_http_owner_proof("POST", virtues_reach_client::handoff::ENROLL_PATH, &nonce)
          .map_err(|e| Error::Reach(format!("{e:#}")))?,
      ),
      None => None,
    };

    let identity = virtues_reach_client::pair::mint_identity();
    let raw = virtues_reach_client::handoff::enroll_request(
      &identity.node_id,
      "mobile_app",
      label.as_deref(),
      proof.as_deref(),
    )
    .map_err(|e| Error::Reach(e.to_string()))?;

    let resp = client
      .request(&raw)
      .await
      .map_err(|e| Error::Reach(format!("enroll failed: {e:#}")))?;
    let (status, body) =
      virtues_reach_client::http::split_response(&resp).map_err(|e| Error::Reach(e.to_string()))?;
    if status != 200 {
      // The box's own words, not a paraphrase — it distinguishes an unknown
      // kind from a malformed key, and the operator can act on that.
      return Err(Error::Reach(format!("box refused the enrollment ({status}): {body}")));
    }
    // A code the phone could not pair from is worse than none: the phone
    // would show as paired and never connect.
    virtues_reach_client::handoff::check_enroll_reply(&body).map_err(|e| Error::Reach(e.to_string()))?;

    // The device row the box just created. The Add-device sheet polls for THIS
    // id to start reporting a `last_seen_at`, which is the only honest signal
    // that the handoff worked: the sheet's usual signal is the pair token being
    // consumed, and the handoff never consumes one — it enrols directly — so
    // without this the sheet sits on "Waiting for your device…" forever while
    // the phone is already paired and talking.
    let device_id = serde_json::from_str::<serde_json::Value>(&body)
      .ok()
      .and_then(|v| v.get("device_id").and_then(|d| d.as_str().map(str::to_string)))
      .unwrap_or_default();

    let payload = virtues_reach_client::HandoffPayload::new(&identity, body);
    let json = payload.encode().map_err(|e| Error::Reach(e.to_string()))?;
    let qr = render_handoff_qr(&json);
    if qr.is_empty() {
      // Said rather than returned as an empty code: the page shows the
      // server's own code instead, and an empty frame reads as "scan me".
      return Err(Error::Reach("the pairing code was too large to draw".into()));
    }
    Ok((qr, identity.node_id, device_id))
  }

  /// PHONE SIDE: adopt an identity a paired laptop minted and enrolled.
  ///
  /// The same landing as every other pairing — `finish_consume` writes the
  /// record and `ensure_serving` brings the loopback up — so a handed-off
  /// pairing is indistinguishable from one the phone negotiated itself.
  pub async fn accept_handoff(&self, payload_json: &str) -> Result<ReachStatus> {
    let payload = virtues_reach_client::HandoffPayload::decode(payload_json)
      .map_err(|e| Error::Reach(e.to_string()))?;
    let identity = payload.identity().map_err(|e| Error::Reach(e.to_string()))?;
    virtues_reach_client::pair::finish_consume(self.store.as_ref(), &payload.box_json, identity)?;

    // Tear the old serving state down BEFORE bringing the new one up.
    // `ensure_serving` early-returns when `serving` is already set, so on a
    // phone that was already paired it would store the new record and keep
    // running the previous identity's client and loopback — the pairing
    // "succeeds", the box shows a device, and every request from the webview
    // fails. This mirrors what `forget` does for exactly this reason ("so a
    // re-pair, even to a different box, serves fresh WITHOUT an app restart"),
    // minus deleting the credentials we just wrote.
    if let Ok(mut t) = self.tasks.lock() {
      for h in t.drain(..) {
        h.abort();
      }
    }
    self.drop_pending();
    clear_warm_client();
    self.serving.store(false, Ordering::SeqCst);

    self.ensure_serving().await?;
    Ok(self.status().await)
  }

  pub fn forget(&self) -> Result<()> {
    // Full teardown so a re-pair (even to a different box) serves fresh WITHOUT an
    // app restart: abort the loopback + drain tasks (frees the loopback port),
    // clear the warm client, reset the serving flag, then delete the creds. On
    // iOS the pairing lives in the Keychain and survives app deletion, and on
    // the Mac the seed does, so this is the only way to truly forget a box.
    if let Ok(mut t) = self.tasks.lock() {
      for h in t.drain(..) {
        h.abort();
      }
    }
    // A door onto a box we are no longer paired with can only mislead — and it
    // is bound to the LAN, so leaving it up is the worst of the two.
    self.close_pair_door();
    self.drop_pending();
    clear_warm_client();
    self.serving.store(false, Ordering::SeqCst);
    self.store.delete()?;
    Ok(())
  }
}

/// A pairing record this device has but cannot use.
#[derive(Debug, PartialEq)]
struct Unusable {
  /// For the owner: the reconnect screen shows it as it is.
  message: String,
  /// The device key is gone, so pairing again is the only fix. See
  /// `ReachStatus::key_missing`.
  key_missing: bool,
}

/// What the owner reads when the record has no device key. On the Mac, the
/// Keychain item that holds the key is gone. Elsewhere it is a pairing from
/// before devices had their own keys.
#[cfg(target_os = "macos")]
const KEY_MISSING: &str = "This Mac's device key is missing. Pair this Mac again to reach your server.";
#[cfg(not(target_os = "macos"))]
const KEY_MISSING: &str = "This device's key is missing. Pair this device again to reach your server.";

/// Whether one load of the pairing record is a pairing, and what keeps it
/// from working when something does.
///
/// A record that exists but fails to load is still a pairing. Read as
/// unpaired, it sends the owner to pair again when quitting and reopening
/// Virtues may be enough, and pairing again adds a second device to the
/// server's list while the first key still works.
fn read_pairing(loaded: anyhow::Result<Option<PairedBox>>) -> (bool, Option<Unusable>) {
  match loaded {
    Ok(None) => (false, None),
    Ok(Some(rec)) if rec.device_secret_hex.is_none() => (
      true,
      Some(Unusable { message: KEY_MISSING.into(), key_missing: true }),
    ),
    Ok(Some(_)) => (true, None),
    Err(e) => (true, Some(Unusable { message: for_the_owner(&e), key_missing: false })),
  }
}

/// A store load error as the sentence the reconnect screen shows.
///
/// On the Mac, an error that did not come from reading `box.json` is the
/// Keychain's, and the store already words it for the owner: a read the owner
/// denied, or a locked Keychain, says to quit and reopen Virtues. Reading or
/// parsing `box.json`, and every iOS store error, give only the system's text,
/// so it goes in parentheses inside a sentence that says what to do.
fn for_the_owner(e: &anyhow::Error) -> String {
  let from_the_file = e.downcast_ref::<std::io::Error>().is_some() || e.downcast_ref::<serde_json::Error>().is_some();
  if cfg!(target_os = "macos") && !from_the_file {
    return format!("{e:#}");
  }
  let device = if cfg!(target_os = "macos") { "this Mac" } else { "this device" };
  format!(
    "Virtues could not read {device}'s pairing ({e:#}). Quit and reopen Virtues to try again. \
     If that does not help, forget this server on {device} and pair again."
  )
}

#[cfg(test)]
mod pairing_tests {
  use super::{read_pairing, Unusable, KEY_MISSING};
  use virtues_reach_client::PairedBox;

  fn record(seed: Option<&str>) -> PairedBox {
    PairedBox {
      box_url: "http://192.168.1.20:8000".into(),
      device_id: Some("dev_example".into()),
      box_node_id: Some("ab".repeat(32)),
      relay_url: Some("https://relay.example.com/".into()),
      box_direct_addrs: vec!["192.168.1.20:7300".into()],
      device_secret_hex: seed.map(str::to_string),
      skill_ids: Default::default(),
    }
  }

  #[test]
  fn no_record_is_not_paired() {
    assert_eq!(read_pairing(Ok(None)), (false, None));
  }

  #[test]
  fn a_record_with_its_key_is_paired_and_usable() {
    assert_eq!(read_pairing(Ok(Some(record(Some(&"01".repeat(32)))))), (true, None));
  }

  #[test]
  fn a_record_that_fails_to_load_is_still_paired_and_says_why() {
    let said = "Virtues could not read this Mac's device key from the Keychain (User interaction is not allowed.). \
                Quit and reopen Virtues to try again.";
    let (paired, unusable) = read_pairing(Err(anyhow::anyhow!("{said}")));
    assert!(paired, "a Keychain read that failed is not an unpairing");
    let unusable = unusable.expect("the reason it can't be used");
    assert!(!unusable.key_missing);
    if cfg!(target_os = "macos") {
      // The Mac store already words a Keychain error for the owner.
      assert_eq!(unusable.message, said);
    } else {
      assert!(unusable.message.contains(said), "{}", unusable.message);
      assert!(unusable.message.starts_with("Virtues could not read this device's pairing ("));
    }
  }

  #[test]
  fn a_pairing_file_that_cannot_be_read_says_what_to_do() {
    let unparsable = serde_json::from_str::<PairedBox>("{").unwrap_err();
    let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    for e in [anyhow::Error::from(unparsable), anyhow::Error::from(denied)] {
      let raw = format!("{e:#}");
      let (paired, unusable) = read_pairing(Err(e));
      assert!(paired);
      let unusable = unusable.expect("the reason it can't be used");
      assert!(!unusable.key_missing);
      let m = &unusable.message;
      assert!(m.starts_with("Virtues could not read this "), "{m}");
      assert!(m.contains(&format!("({raw})")), "{m}");
      assert!(m.contains("Quit and reopen Virtues to try again."), "{m}");
      assert!(m.ends_with("and pair again."), "{m}");
    }
  }

  #[test]
  fn a_record_without_its_key_is_paired_and_needs_pairing_again() {
    let (paired, unusable) = read_pairing(Ok(Some(record(None))));
    assert!(paired);
    assert_eq!(unusable, Some(Unusable { message: KEY_MISSING.into(), key_missing: true }));
  }
}

/// The name a device pairs under, which the server's Devices list shows until
/// the owner renames it: a Mac's own name from System Settings (`scutil --get
/// ComputerName`), another computer's host name, and the kind of phone.
fn device_name() -> String {
  if cfg!(target_os = "ios") {
    return "iPhone".into();
  }
  if cfg!(mobile) {
    return "Phone".into();
  }
  let named = |program: &str, args: &[&str]| {
    std::process::Command::new(program)
      .args(args)
      .output()
      .ok()
      .filter(|o| o.status.success())
      .and_then(|o| computer_name_from(&String::from_utf8_lossy(&o.stdout)))
  };
  let fallback = if cfg!(target_os = "macos") { "Mac" } else { "Computer" };
  if cfg!(target_os = "macos") { named("scutil", &["--get", "ComputerName"]) } else { named("hostname", &[]) }
    .unwrap_or_else(|| fallback.into())
}

/// A computer's name as a command printed it, or `None` when it printed
/// nothing usable.
fn computer_name_from(out: &str) -> Option<String> {
  let name = out.trim();
  (!name.is_empty() && name.chars().count() <= 64 && !name.chars().any(char::is_control)).then(|| name.to_string())
}

#[cfg(test)]
mod device_name_tests {
  use super::computer_name_from;

  #[test]
  fn a_computer_name_is_one_short_line() {
    assert_eq!(computer_name_from("Nick's MacBook Air\n").as_deref(), Some("Nick's MacBook Air"));
    assert_eq!(computer_name_from("  \n"), None);
    assert_eq!(computer_name_from(&"x".repeat(65)), None);
  }
}

/// Normalize a user-typed box address to an origin.
///
/// A scheme passes through untouched and an explicit port means plain HTTP on
/// that port — both are the user saying exactly what they mean. The bare-name
/// case splits on what the name *is*: a LAN name (`virtues.local`, a private
/// IP, a single label) is the box answering on its own `:8000`, while a dotted
/// public hostname is a server behind TLS on 443. It used to map every bare
/// name to `http://host:8000`; an App Store reviewer typed the demo server's
/// hostname on 2026-09-05, got `POST http://demo-….virtues.ch:8000/…:
/// operation timed out` (the security group opens only 80/443), and rejected
/// the build for it. The placeholder shows `virtues.local` and an IP, so a
/// reviewer following it will never type a scheme.
pub(crate) fn normalize_server(input: &str) -> String {
  let s = input.trim().trim_end_matches('/');
  if s.starts_with("http://") || s.starts_with("https://") {
    return s.to_string();
  }
  if s.contains(':') {
    return format!("http://{s}");
  }
  if is_lan_name(s) {
    format!("http://{s}:8000")
  } else {
    format!("https://{s}")
  }
}

/// A name that can only resolve on the local network: a single label,
/// `localhost`, an mDNS / home-router suffix, or an IPv4 literal. Everything
/// else is a public DNS name.
fn is_lan_name(host: &str) -> bool {
  let h = host.to_ascii_lowercase();
  !h.contains('.')
    || h == "localhost"
    || h.ends_with(".local")
    || h.ends_with(".lan")
    || h.ends_with(".home")
    || h.ends_with(".internal")
    || h.parse::<std::net::Ipv4Addr>().is_ok()
}

#[cfg(test)]
mod normalize_tests {
  use super::normalize_server;

  #[test]
  fn scheme_passes_through() {
    assert_eq!(normalize_server("https://demo-x.virtues.ch/"), "https://demo-x.virtues.ch");
    assert_eq!(normalize_server("http://192.168.1.5:8000"), "http://192.168.1.5:8000");
  }

  #[test]
  fn explicit_port_is_plain_http() {
    assert_eq!(normalize_server("virtues.local:9000"), "http://virtues.local:9000");
    assert_eq!(normalize_server("demo-x.virtues.ch:8000"), "http://demo-x.virtues.ch:8000");
  }

  #[test]
  fn lan_names_get_the_box_port() {
    assert_eq!(normalize_server("virtues.local"), "http://virtues.local:8000");
    assert_eq!(normalize_server("Virtues-Jangly-Pochard.LOCAL"), "http://Virtues-Jangly-Pochard.LOCAL:8000");
    assert_eq!(normalize_server("192.168.1.5"), "http://192.168.1.5:8000");
    assert_eq!(normalize_server("dragon"), "http://dragon:8000");
    assert_eq!(normalize_server("localhost"), "http://localhost:8000");
    assert_eq!(normalize_server("box.lan"), "http://box.lan:8000");
  }

  #[test]
  fn public_hostnames_are_https() {
    // The App Store reviewer's exact input on 2026-09-05.
    assert_eq!(normalize_server("demo-abc123.virtues.ch"), "https://demo-abc123.virtues.ch");
    assert_eq!(normalize_server("  box.example.com/ "), "https://box.example.com");
  }
}

/// Access the reach state from `App`/`AppHandle`/`Window`.
pub trait ReachExt<R: Runtime> {
  fn reach(&self) -> &ReachState;
}

impl<R: Runtime, T: Manager<R>> ReachExt<R> for T {
  fn reach(&self) -> &ReachState {
    self.state::<ReachState>().inner()
  }
}

// The Swift half (`ios/Sources/ReachPlugin.swift`): load-time setup only
// (backup exclusion, the widget's App Group path, the share inbox).
#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_reach);

pub fn init<R: Runtime>() -> TauriPlugin<R> {
  // FIRST, synchronously, before anything spawns: the process-default rustls
  // CryptoProvider. reqwest here is built `rustls-no-provider`, and building
  // a client without a provider installed is a PANIC — one that aborts the
  // app when it fires on a no-unwind thread. Launch used to race this
  // plugin's HTTP users against `build_endpoint` (which also installs it),
  // and losing that race looked exactly like a broken build (iOS,
  // 2026-08-11, three crash reports deep).
  virtues_reach_client::install_crypto_provider();
  Builder::new("reach")
    .invoke_handler(tauri::generate_handler![
      commands::pair,
      commands::reach_status,
      commands::forget,
      commands::discover,
      commands::outbox_stats,
      commands::drain_now,
      commands::radio_stats,
      commands::pair_door_open,
      commands::pair_door_close,
      commands::pair_door_status,
      commands::pair_handoff_create,
      commands::pair_handoff_accept,
      commands::owner_proof_sign
    ])
    .setup(|app, _api| {
      #[cfg(target_os = "ios")]
      {
        if let Err(e) = _api.register_ios_plugin(init_plugin_reach) {
          tracing::error!(error = %e, "reach: iOS plugin registration failed");
        }
      }
      // Android: pin the storage base to the app-private sandbox BEFORE anything
      // resolves virtues_dir() — both ReachState::new() (box.json) and
      // init_outbox() (outbox.sqlite) read it below. See BASE_DIR.
      #[cfg(target_os = "android")]
      {
        match app.path().app_data_dir() {
          Ok(dir) => {
            let _ = BASE_DIR.set(dir);
          }
          Err(e) => tracing::error!(error = %e, "app_data_dir unavailable — reach storage will fail"),
        }
      }
      // Keep the Swift-called C ABI (virtues_enqueue) in the linked static lib.
      ffi::keep_symbols();
      let state = ReachState::new();
      // Bring the outbox up before any collector enqueues (incl. a cold
      // background relaunch, where setup() runs first).
      init_outbox(&state.store);
      // The widget's first snapshot: Swift handed over the shared folder at
      // plugin registration above, before the outbox could answer.
      widget::publish(true);
      app.manage(state);
      Ok(())
    })
    .build()
}

/// Render the handoff payload as an SVG QR.
///
/// Rendered here rather than by the box for the reason that defines this whole
/// flow: the box never learns the seed, so it cannot draw the code that carries
/// one. The laptop mints, enrolls the public half, and draws the rest itself.
fn render_handoff_qr(data: &str) -> String {
  use qrcode::{render::svg, QrCode};
  match QrCode::new(data.as_bytes()) {
    Ok(code) => code
      .render::<svg::Color<'_>>()
      .min_dimensions(280, 280)
      .quiet_zone(true)
      .dark_color(svg::Color("#000000"))
      .light_color(svg::Color("#ffffff"))
      .build(),
    Err(e) => {
      // A payload too large for a QR is the realistic failure (seed + reach
      // info + addrs). `create_handoff` turns the empty string into an error
      // the page can say.
      tracing::warn!(error = %e, len = data.len(), "handoff qr render failed");
      String::new()
    }
  }
}
