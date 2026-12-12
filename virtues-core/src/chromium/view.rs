//! The live view: the browser's virtual display as H.264 to every viewer,
//! and a viewer's pointer, wheel and keys back into the page.
//!
//! `GET /ws/browser/view` opens one view. The first viewer starts the
//! capture and the last one to leave stops it. The capture is ffmpeg in its
//! own transient unit ([`UNIT`]) that joins the browser unit's namespaces
//! (`JoinsNamespaceOf=`), so it reaches the display socket in the browser's
//! private `/tmp` and nothing else of it. It grabs the page area only, under
//! Chrome's tab strip and toolbar, so a point in the picture is a point on the
//! page.
//!
//! The hardware encoder is used when the server has one (`h264_v4l2m2m`),
//! and software x264 otherwise. Two traps from the spike
//! (agents/record/screen-stream-spike.md) shape the reader: the frame height
//! must be a multiple of 16, and the Qualcomm encoder gives ffmpeg no
//! extradata, so its frames stay Annex B, every frame is flagged inter, and
//! the decoder configuration comes from the frames' own SPS and PPS.
//!
//! Server to viewer:
//! - text `{"type":"config","codec","width","height","description"}`, the
//!   WebCodecs decoder configuration, `description` as base64 `avcC`;
//! - binary `[1][key u8][ms u32 BE][AVCC]`, one picture;
//! - text `{"type":"page","url","title"}` when the page changes;
//! - text `{"type":"agent","handoff"}`, the step the assistant handed you
//!   (`browser_handoff`), or `null` once it is answered;
//! - text `{"type":"error","message"}`, after which the socket closes.
//!
//! Viewer to server, text JSON, coordinates in picture pixels:
//! - `{"t":"mouse","type":"down|up|move","x","y","button","buttons","clicks","mods"}`
//! - `{"t":"wheel","x","y","dx","dy","mods"}`
//! - `{"t":"key","type":"down|up","key","code","keyCode","mods"}`
//! - `{"t":"text","text"}`, pasted or composed text;
//! - `{"t":"go","url"}`, `{"t":"back"}`, `{"t":"forward"}`, `{"t":"reload"}`;
//! - `{"t":"done"}` or `{"t":"decline"}`, the answer to a handoff.

use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::sync::broadcast;

use super::cdp::Cdp;

/// The capture's transient unit.
pub const UNIT: &str = "virtues-browser-view";

const FFMPEG: &str = "/usr/bin/ffmpeg";

/// Viewers connected now. The browser does not stop for being idle while
/// anyone watches.
pub(super) static VIEWERS: AtomicUsize = AtomicUsize::new(0);

/// One message to every viewer.
#[derive(Debug, Clone)]
enum Packet {
    Config(String),
    Frame { key: bool, data: Vec<u8> },
}

/// The capture running now, while anyone watches.
struct Stream {
    tx: broadcast::Sender<Arc<Packet>>,
    /// The configuration and every picture since the last keyframe, so a
    /// viewer who joins mid-stream starts at once.
    gop: Arc<Mutex<Gop>>,
    task: tokio::task::JoinHandle<()>,
}

#[derive(Default)]
struct Gop {
    config: Option<Arc<Packet>>,
    frames: Vec<Arc<Packet>>,
}

static STREAM: tokio::sync::Mutex<Option<Stream>> = tokio::sync::Mutex::const_new(None);

/// The step the assistant handed the owner, and where their answer goes.
static HANDOFF: Mutex<Option<(String, tokio::sync::oneshot::Sender<bool>)>> = Mutex::new(None);

/// The assistant's state for every viewer: the handoff reason, or none.
fn agent_state() -> &'static broadcast::Sender<Option<String>> {
    static TX: std::sync::OnceLock<broadcast::Sender<Option<String>>> = std::sync::OnceLock::new();
    TX.get_or_init(|| broadcast::channel(16).0)
}

fn agent_message(handoff: Option<&str>) -> Message {
    Message::Text(json!({ "type": "agent", "handoff": handoff }).to_string())
}

/// `browser_handoff` on the server's browser: show every viewer what the
/// assistant needs, and wait for Done or "I can't". The browser stays free
/// meanwhile, so the owner can use it. The caller bounds the wait.
pub(super) async fn handoff(args: &Value) -> Result<Value, String> {
    let reason: String = args["reason"].as_str().map(str::trim).filter(|r| !r.is_empty()).ok_or("`reason` is required")?.chars().take(200).collect();
    let (tx, rx) = tokio::sync::oneshot::channel();
    if let Ok(mut h) = HANDOFF.lock() {
        *h = Some((reason.clone(), tx));
    }
    let _ = agent_state().send(Some(reason));
    // Cleared however the wait ends, a timeout included.
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            if let Ok(mut h) = HANDOFF.lock() {
                *h = None;
            }
            let _ = agent_state().send(None);
        }
    }
    let _clear = Clear;
    match rx.await {
        Ok(true) => Ok(json!({
            "done": true,
            "note": "The owner pressed Done. Take a fresh browser_snapshot before acting: the page has likely changed.",
        })),
        Ok(false) => Err("The owner said they can't do that step. Ask them in the chat how they'd like to go on.".into()),
        Err(_) => Err("The owner pressed Stop.".into()),
    }
}

fn answer_handoff(done: bool) {
    let taken = HANDOFF.lock().ok().and_then(|mut h| h.take());
    if let Some((_, tx)) = taken {
        let _ = tx.send(done);
    }
}

/// Whether this server can show the live view: it can run the browser and
/// has ffmpeg.
pub fn can_view() -> bool {
    super::can_run() && Path::new(FFMPEG).is_file()
}

/// `GET /ws/browser/view`. The browser holds the owner's sign-ins, so the
/// request needs the app's owner proof (`api::owner_proof`), as the
/// terminal's does.
pub async fn ws_handler(_proof: crate::api::owner_proof::OwnerProven, ws: WebSocketUpgrade, headers: HeaderMap) -> Response {
    if let Some(refused) = crate::server::refuse_foreign_socket(&headers, "browser-view", &[]) {
        return refused;
    }
    ws.on_upgrade(serve).into_response()
}

async fn serve(mut socket: WebSocket) {
    if !can_view() {
        let _ = socket.send(error_message("This server cannot show its browser: it needs Linux with systemd and ffmpeg.")).await;
        return;
    }
    VIEWERS.fetch_add(1, Ordering::SeqCst);
    let joined = join().await;
    match joined {
        Ok((rx, backlog)) => watch(&mut socket, rx, backlog).await,
        Err(e) => {
            let _ = socket.send(error_message(&e)).await;
        }
    }
    if VIEWERS.fetch_sub(1, Ordering::SeqCst) == 1 {
        stop_stream().await;
    }
}

fn error_message(text: &str) -> Message {
    Message::Text(json!({ "type": "error", "message": text }).to_string())
}

/// Join the stream, starting it when no one else watches. Answers the live
/// feed and what a new viewer needs to start decoding.
async fn join() -> Result<(broadcast::Receiver<Arc<Packet>>, Vec<Arc<Packet>>), String> {
    let mut slot = STREAM.lock().await;
    if slot.as_ref().is_some_and(|s| s.task.is_finished()) {
        *slot = None;
    }
    if slot.is_none() {
        *slot = Some(start_stream().await?);
    }
    let stream = slot.as_ref().expect("set above");
    let rx = stream.tx.subscribe();
    let backlog = stream
        .gop
        .lock()
        .map(|g| g.config.iter().chain(g.frames.iter()).cloned().collect())
        .unwrap_or_default();
    Ok((rx, backlog))
}

async fn stop_stream() {
    let mut slot = STREAM.lock().await;
    // Someone joined while this viewer was leaving.
    if VIEWERS.load(Ordering::SeqCst) > 0 {
        return;
    }
    if let Some(stream) = slot.take() {
        stream.task.abort();
        crate::sandbox::stop_unit(UNIT).await;
    }
}

/// The page area on the virtual display: Chrome's tab strip and toolbar sit
/// above it. Its height is cut to a multiple of 16 for the encoder.
async fn page_area() -> Result<Area, String> {
    let (cdp, session) = super::view_target().await?;
    let out = cdp
        .send(
            Some(&session),
            "Runtime.evaluate",
            json!({ "expression": "JSON.stringify([outerHeight, innerWidth, innerHeight])", "returnByValue": true }),
        )
        .await?;
    let dims: Vec<u32> = out["result"]["value"].as_str().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
    Ok(Area::from_window(dims.first().copied(), dims.get(1).copied(), dims.get(2).copied()))
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Area {
    top: u32,
    width: u32,
    height: u32,
}

impl Area {
    fn from_window(outer_height: Option<u32>, inner_width: Option<u32>, inner_height: Option<u32>) -> Self {
        let full = Area { top: 0, width: super::WIDTH, height: super::HEIGHT };
        let (Some(outer), Some(w), Some(h)) = (outer_height, inner_width, inner_height) else { return full };
        if w == 0 || h < 16 || h > super::HEIGHT || outer > super::HEIGHT || outer < h {
            return full;
        }
        Area { top: outer - h, width: w.min(super::WIDTH) & !1, height: h & !15 }
    }
}

/// Whether to try the hardware encoder: ffmpeg has it and the server has a
/// video device for it to find.
fn has_hardware_encoder() -> bool {
    let devices = std::fs::read_dir("/dev")
        .map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("video")))
        .unwrap_or(false);
    devices
        && std::process::Command::new(FFMPEG)
            .args(["-hide_banner", "-encoders"])
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("h264_v4l2m2m"))
}

/// ffmpeg's arguments for one capture.
fn ffmpeg_args(area: Area, hardware: bool) -> Vec<String> {
    let fps: u32 = if hardware { 60 } else { 30 };
    let mut a: Vec<String> = [
        "-hide_banner", "-loglevel", "error", "-nostdin",
        "-f", "x11grab", "-draw_mouse", "0",
    ]
    .map(String::from)
    .to_vec();
    a.extend([
        "-framerate".into(),
        fps.to_string(),
        "-video_size".into(),
        format!("{}x{}", area.width, area.height),
        "-i".into(),
        format!(":0.0+0,{}", area.top),
    ]);
    // A keyframe every two seconds, the longest a lost picture is visible.
    let gop = (fps * 2).to_string();
    if hardware {
        a.extend(["-vf", "format=nv12", "-c:v", "h264_v4l2m2m", "-b:v", "3M", "-g"].map(String::from));
        a.push(gop);
    } else {
        a.extend(
            [
                "-c:v", "libx264", "-preset", "ultrafast", "-tune", "zerolatency",
                "-pix_fmt", "yuv420p", "-profile:v", "baseline", "-bf", "0",
                "-b:v", "2500k", "-maxrate", "4M", "-bufsize", "2M", "-threads", "2", "-g",
            ]
            .map(String::from),
        );
        a.push(gop);
    }
    a.extend(["-an", "-f", "flv", "-flvflags", "no_duration_filesize", "-"].map(String::from));
    a
}

/// The capture's unit: the sandbox's boundary, in the browser's namespaces,
/// with the video devices when the hardware encoder is used.
fn capture_unit(hardware: bool) -> crate::sandbox::Unit {
    let mut extra = vec![
        format!("JoinsNamespaceOf={}.service", super::UNIT),
        format!("BindsTo={}.service", super::UNIT),
        "CPUWeight=50".into(),
        "Nice=5".into(),
    ];
    if hardware {
        extra.extend([
            "PrivateDevices=no".into(),
            "DevicePolicy=closed".into(),
            "DeviceAllow=char-video4linux rw".into(),
            "SupplementaryGroups=video".into(),
        ]);
    }
    crate::sandbox::Unit {
        timeout_secs: 0,
        memory_max: "300M",
        name: Some(UNIT),
        cpu_percent: 150,
        extra,
        ..crate::sandbox::Unit::default()
    }
}

async fn start_stream() -> Result<Stream, String> {
    let area = page_area().await?;
    crate::sandbox::stop_unit(UNIT).await;
    let (tx, _) = broadcast::channel::<Arc<Packet>>(256);
    let gop: Arc<Mutex<Gop>> = Arc::default();
    let hardware = has_hardware_encoder();
    let mut child = spawn_capture(area, hardware)?;
    let (task_tx, task_gop) = (tx.clone(), gop.clone());
    let task = tokio::spawn(async move {
        let mut hardware = hardware;
        loop {
            let Some(stdout) = child.child.stdout.take() else { return };
            let started = std::time::Instant::now();
            let sent = pump(stdout, area, &task_tx, &task_gop).await;
            child.kill().await;
            crate::sandbox::stop_unit(UNIT).await;
            // The hardware encoder that fails before its first picture is
            // tried once in software instead.
            if hardware && sent == 0 && started.elapsed() < Duration::from_secs(10) {
                tracing::warn!("browser view: the hardware encoder gave no picture; using software");
                hardware = false;
                match spawn_capture(area, false) {
                    Ok(c) => {
                        child = c;
                        continue;
                    }
                    Err(e) => tracing::warn!(error = %e, "browser view: software capture did not start"),
                }
            }
            tracing::info!(pictures = sent, "browser view: capture ended");
            return;
        }
    });
    Ok(Stream { tx, gop, task })
}

fn spawn_capture(area: Area, hardware: bool) -> Result<crate::sandbox::Running, String> {
    let unit = capture_unit(hardware);
    let sandbox = unit.sandbox().ok_or("The sandbox the live view runs in is not available on this server.")?;
    let mut argv = vec![FFMPEG.to_string()];
    argv.extend(ffmpeg_args(area, hardware));
    let mut cmd = sandbox
        .command(&argv, &[("DISPLAY", ":0")])
        .ok_or("The sandbox the live view runs in is not available on this server.")?;
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let mut running = sandbox.spawn(cmd).map_err(|e| format!("The live view could not start: {e}"))?;
    if let Some(stderr) = running.child.stderr.take() {
        tokio::spawn(async move {
            use tokio::io::AsyncBufReadExt;
            let mut lines = tokio::io::BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                tracing::debug!(target: "virtues::chromium::view", "{line}");
            }
        });
    }
    Ok(running)
}

/// Read ffmpeg's FLV and hand each picture to the viewers. Answers how many
/// pictures went out.
async fn pump(
    mut out: impl AsyncRead + Unpin,
    area: Area,
    tx: &broadcast::Sender<Arc<Packet>>,
    gop: &Mutex<Gop>,
) -> usize {
    let mut header = [0u8; 9];
    if out.read_exact(&mut header).await.is_err() || &header[..3] != b"FLV" {
        return 0;
    }
    let mut reader = AvcReader::default();
    let mut sent = 0;
    loop {
        // The previous tag's size, then this tag's header.
        let mut th = [0u8; 15];
        if out.read_exact(&mut th).await.is_err() {
            return sent;
        }
        let kind = th[4];
        let size = u32::from_be_bytes([0, th[5], th[6], th[7]]) as usize;
        let mut data = vec![0u8; size];
        if out.read_exact(&mut data).await.is_err() {
            return sent;
        }
        if kind != 9 {
            continue;
        }
        for packet in reader.tag(&data) {
            let packet = match packet {
                AvcOut::Config(avcc) => Packet::Config(config_message(&avcc, area)),
                AvcOut::Frame { key, data } => Packet::Frame { key, data },
            };
            let packet = Arc::new(packet);
            if let Ok(mut g) = gop.lock() {
                match packet.as_ref() {
                    Packet::Config(_) => {
                        g.config = Some(packet.clone());
                        g.frames.clear();
                    }
                    Packet::Frame { key: true, .. } => {
                        g.frames.clear();
                        g.frames.push(packet.clone());
                    }
                    // A picture before the first keyframe cannot be decoded.
                    Packet::Frame { .. } if !g.frames.is_empty() => g.frames.push(packet.clone()),
                    Packet::Frame { .. } => {}
                }
            }
            if matches!(packet.as_ref(), Packet::Frame { .. }) {
                sent += 1;
            }
            // No receivers is fine: a viewer may be between connections.
            let _ = tx.send(packet);
        }
    }
}

/// The WebCodecs decoder configuration for an `avcC` record.
fn config_message(avcc: &[u8], area: Area) -> String {
    let codec = match avcc.get(1..4) {
        Some(p) => format!("avc1.{:02x}{:02x}{:02x}", p[0], p[1], p[2]),
        None => "avc1.42e01f".into(),
    };
    json!({
        "type": "config",
        "codec": codec,
        "width": area.width,
        "height": area.height,
        "description": base64::engine::general_purpose::STANDARD.encode(avcc),
    })
    .to_string()
}

#[derive(Debug, PartialEq)]
enum AvcOut {
    Config(Vec<u8>),
    Frame { key: bool, data: Vec<u8> },
}

/// Turns FLV video tag bodies into decoder configurations and pictures.
#[derive(Default)]
struct AvcReader {
    /// The last configuration sent, so it goes out again only on a change.
    config: Option<Vec<u8>>,
}

impl AvcReader {
    fn tag(&mut self, body: &[u8]) -> Vec<AvcOut> {
        // [frame type and codec][AVC packet type][composition time x3][data]
        if body.len() < 5 || body[0] & 0x0f != 7 {
            return Vec::new();
        }
        let flagged_key = body[0] >> 4 == 1;
        let payload = &body[5..];
        let mut out = Vec::new();
        match body[1] {
            // A sequence header: an `avcC` record, when the encoder gave one.
            0 => {
                if payload.len() > 6 && payload[0] == 1 && self.config.as_deref() != Some(payload) {
                    self.config = Some(payload.to_vec());
                    out.push(AvcOut::Config(payload.to_vec()));
                }
            }
            1 => {
                let avcc = to_avcc(payload);
                let (mut sps, mut pps, mut idr) = (None, None, false);
                for nal in nal_units(&avcc) {
                    match nal.first().map(|b| b & 0x1f) {
                        Some(7) => sps = Some(nal),
                        Some(8) => pps = Some(nal),
                        Some(5) => idr = true,
                        _ => {}
                    }
                }
                if let (Some(s), Some(p)) = (sps, pps) {
                    let record = avcc_record(s, p);
                    if record.is_some() && self.config != record {
                        self.config = record.clone();
                        out.push(AvcOut::Config(record.expect("checked")));
                    }
                }
                if self.config.is_some() && !avcc.is_empty() {
                    out.push(AvcOut::Frame { key: idr || flagged_key, data: avcc });
                }
            }
            _ => {}
        }
        out
    }
}

/// Whether `b` is AVCC: its 4-byte lengths walk it to the end exactly, and
/// every NAL header has its forbidden bit clear.
fn is_avcc(b: &[u8]) -> bool {
    let mut i = 0;
    while i + 4 < b.len() {
        let n = u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        if n == 0 || b[i + 4] & 0x80 != 0 || i + 4 + n > b.len() {
            return false;
        }
        i += 4 + n;
    }
    i == b.len() && i > 0
}

/// The NAL units in AVCC (4-byte length) data.
fn nal_units(avcc: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 4 <= avcc.len() {
        let n = u32::from_be_bytes([avcc[i], avcc[i + 1], avcc[i + 2], avcc[i + 3]]) as usize;
        let end = (i + 4 + n).min(avcc.len());
        out.push(&avcc[i + 4..end]);
        i = end;
    }
    out
}

/// An `avcC` record from one SPS and one PPS.
fn avcc_record(sps: &[u8], pps: &[u8]) -> Option<Vec<u8>> {
    if sps.len() < 4 || pps.is_empty() || sps.len() > u16::MAX as usize || pps.len() > u16::MAX as usize {
        return None;
    }
    let mut c = vec![1, sps[1], sps[2], sps[3], 0xff, 0xe1];
    c.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    c.extend_from_slice(sps);
    c.push(1);
    c.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    c.extend_from_slice(pps);
    Some(c)
}

/// Annex B (start codes) to AVCC (4-byte lengths). AVCC passes through.
fn to_avcc(b: &[u8]) -> Vec<u8> {
    // Checked first: a 256-511 byte NAL's length begins 00 00 01, which
    // looks like a start code.
    if is_avcc(b) {
        return b.to_vec();
    }
    let start = |i: usize| -> usize {
        if b[i..].starts_with(&[0, 0, 0, 1]) {
            4
        } else if b[i..].starts_with(&[0, 0, 1]) {
            3
        } else {
            0
        }
    };
    if b.len() < 4 || start(0) == 0 {
        return b.to_vec();
    }
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= b.len() {
        let n = start(i);
        if n > 0 {
            starts.push((i, i + n));
            i += n;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::with_capacity(b.len() + 8);
    for (k, &(_, body)) in starts.iter().enumerate() {
        let end = starts.get(k + 1).map_or(b.len(), |s| s.0);
        let nal = &b[body..end];
        out.extend_from_slice(&(nal.len() as u32).to_be_bytes());
        out.extend_from_slice(nal);
    }
    out
}

fn frame_message(key: bool, data: &[u8], ms: u32) -> Message {
    let mut m = Vec::with_capacity(6 + data.len());
    m.push(1);
    m.push(key as u8);
    m.extend_from_slice(&ms.to_be_bytes());
    m.extend_from_slice(data);
    Message::Binary(m)
}

/// Send the stream to one viewer and take its input, until it leaves or
/// the capture ends.
async fn watch(socket: &mut WebSocket, mut rx: broadcast::Receiver<Arc<Packet>>, backlog: Vec<Arc<Packet>>) {
    let started = std::time::Instant::now();
    let ms = || started.elapsed().as_millis() as u32;
    // A viewer that fell behind waits for the next keyframe.
    let mut need_key = false;
    for p in backlog {
        if send_packet(socket, &p, ms()).await.is_err() {
            return;
        }
    }
    let mut target: Option<(Arc<Cdp>, String)> = None;
    let mut page = (String::new(), String::new());
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut agent = agent_state().subscribe();
    let waiting = HANDOFF.lock().ok().and_then(|h| h.as_ref().map(|(r, _)| r.clone()));
    if waiting.is_some() && socket.send(agent_message(waiting.as_deref())).await.is_err() {
        return;
    }
    loop {
        tokio::select! {
            state = agent.recv() => {
                if let Ok(handoff) = state {
                    if socket.send(agent_message(handoff.as_deref())).await.is_err() {
                        return;
                    }
                }
            },
            got = rx.recv() => match got {
                Ok(p) => {
                    if need_key {
                        match p.as_ref() {
                            Packet::Frame { key: true, .. } | Packet::Config(_) => need_key = false,
                            Packet::Frame { .. } => continue,
                        }
                    }
                    if send_packet(socket, &p, ms()).await.is_err() {
                        return;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => need_key = true,
                Err(broadcast::error::RecvError::Closed) => {
                    let _ = socket.send(error_message("The live view stopped. It starts again when you reopen the browser.")).await;
                    return;
                }
            },
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Text(text))) => {
                    if let Ok(msg) = serde_json::from_str::<Value>(&text) {
                        if let Err(e) = act(&msg, &mut target).await {
                            tracing::debug!(error = %e, "browser view: input not delivered");
                            target = None;
                        }
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                Some(Ok(_)) => {}
            },
            _ = tick.tick() => {
                if let Some(now) = page_now().await {
                    if now != page {
                        page = now;
                        let msg = json!({ "type": "page", "url": page.0, "title": page.1 }).to_string();
                        if socket.send(Message::Text(msg)).await.is_err() {
                            return;
                        }
                    }
                }
            }
        }
    }
}

async fn send_packet(socket: &mut WebSocket, p: &Packet, ms: u32) -> Result<(), axum::Error> {
    match p {
        Packet::Config(text) => socket.send(Message::Text(text.clone())).await,
        Packet::Frame { key, data } => socket.send(frame_message(*key, data, ms)).await,
    }
}

/// The active tab's address and title, when the browser is free to say.
async fn page_now() -> Option<(String, String)> {
    let mut slot = super::ENGINE.try_lock().ok()?;
    let engine = slot.as_mut()?;
    engine.follow_targets();
    let target = engine.pages.last()?.clone();
    let info = engine.cdp.send(None, "Target.getTargetInfo", json!({ "targetId": target })).await.ok()?;
    let i = &info["targetInfo"];
    Some((i["url"].as_str().unwrap_or_default().to_string(), i["title"].as_str().unwrap_or_default().to_string()))
}

/// Deliver one viewer message to the page.
async fn act(msg: &Value, target: &mut Option<(Arc<Cdp>, String)>) -> Result<(), String> {
    let s = |k: &str| msg[k].as_str().unwrap_or_default();
    match s("t") {
        "done" | "decline" => {
            answer_handoff(s("t") == "done");
            return Ok(());
        }
        "go" => {
            let url = s("url").to_string();
            // In its own task: a page load holds the browser for up to a
            // minute, and the viewer's other input should not wait on it.
            tokio::spawn(async move {
                if let Err(e) = super::run_op("open", &json!({ "url": url })).await {
                    tracing::debug!(error = %e, "browser view: open refused");
                }
            });
            return Ok(());
        }
        "back" | "forward" | "reload" => {
            let expr = match s("t") {
                "back" => "history.back()",
                "forward" => "history.forward()",
                _ => "location.reload()",
            };
            let (cdp, session) = current(target).await?;
            cdp.send(Some(&session), "Runtime.evaluate", json!({ "expression": expr })).await?;
            return Ok(());
        }
        _ => {}
    }
    let Some((method, params)) = input_event(msg) else { return Ok(()) };
    let (cdp, session) = current(target).await?;
    cdp.send(Some(&session), method, params).await.map(|_| ())
}

/// The CDP call for a pointer, wheel, key or text message.
/// `mods` is CDP's bitmask: Alt 1, Ctrl 2, Meta 4, Shift 8.
fn input_event(msg: &Value) -> Option<(&'static str, Value)> {
    let s = |k: &str| msg[k].as_str().unwrap_or_default();
    let f = |k: &str| msg[k].as_f64().unwrap_or(0.0);
    let mods = msg["mods"].as_u64().unwrap_or(0) & 0x0f;
    match s("t") {
        "mouse" => {
            let kind = match s("type") {
                "down" => "mousePressed",
                "up" => "mouseReleased",
                "move" => "mouseMoved",
                _ => return None,
            };
            let button = match s("button") {
                b @ ("left" | "right" | "middle") => b,
                _ => "none",
            };
            Some((
                "Input.dispatchMouseEvent",
                json!({
                    "type": kind, "x": f("x"), "y": f("y"), "button": button,
                    "buttons": msg["buttons"].as_u64().unwrap_or(0),
                    "clickCount": msg["clicks"].as_u64().unwrap_or(if kind == "mouseMoved" { 0 } else { 1 }),
                    "modifiers": mods,
                }),
            ))
        }
        "wheel" => Some((
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseWheel", "x": f("x"), "y": f("y"), "deltaX": f("dx"), "deltaY": f("dy"), "modifiers": mods }),
        )),
        "key" => {
            let key = s("key");
            let code = msg["keyCode"].as_u64().unwrap_or(0);
            // A printable key types its character unless Ctrl or Meta is held.
            let printable = key.chars().count() == 1 && mods & (2 | 4) == 0;
            let mut ev = json!({ "key": key, "code": s("code"), "windowsVirtualKeyCode": code, "modifiers": mods });
            match s("type") {
                "down" if printable => {
                    ev["type"] = json!("keyDown");
                    ev["text"] = json!(key);
                    ev["unmodifiedText"] = json!(key);
                }
                "down" => {
                    ev["type"] = json!("rawKeyDown");
                    if key == "Enter" {
                        ev["type"] = json!("keyDown");
                        ev["text"] = json!("\r");
                    }
                }
                "up" => ev["type"] = json!("keyUp"),
                _ => return None,
            }
            Some(("Input.dispatchKeyEvent", ev))
        }
        "text" => {
            let text = s("text");
            (!text.is_empty()).then(|| ("Input.insertText", json!({ "text": text })))
        }
        _ => None,
    }
}

/// The tab input goes to, looked up again when the browser is free and kept
/// when a step holds it, so typing does not wait on a page load.
async fn current(target: &mut Option<(Arc<Cdp>, String)>) -> Result<(Arc<Cdp>, String), String> {
    if let Ok(mut slot) = super::ENGINE.try_lock() {
        if let Some(engine) = slot.as_mut() {
            *target = Some(engine.view_target().await?);
        }
    }
    match target {
        Some(t) => Ok(t.clone()),
        None => super::view_target().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(frame_type: u8, packet_type: u8, payload: &[u8]) -> Vec<u8> {
        let mut t = vec![(frame_type << 4) | 7, packet_type, 0, 0, 0];
        t.extend_from_slice(payload);
        t
    }

    const SPS: &[u8] = &[0x67, 0x42, 0xe0, 0x1f, 0xaa];
    const PPS: &[u8] = &[0x68, 0xce, 0x3c, 0x80];

    #[test]
    fn annex_b_becomes_avcc_and_avcc_passes_through() {
        let annex = [0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x68, 3];
        assert_eq!(to_avcc(&annex), vec![0, 0, 0, 3, 0x67, 1, 2, 0, 0, 0, 2, 0x68, 3]);
        let avcc = vec![0, 0, 0, 2, 0x65, 9];
        assert_eq!(to_avcc(&avcc), avcc);
        // A 300-byte NAL's length begins 00 00 01, like a start code.
        let mut long = vec![0, 0, 1, 44, 0x41];
        long.resize(4 + 300, 7);
        assert_eq!(to_avcc(&long), long);
    }

    #[test]
    fn an_encoder_without_extradata_gets_its_configuration_from_the_frames() {
        // The Qualcomm encoder: Annex B, SPS and PPS in the frame, flagged inter.
        let mut annex = vec![0, 0, 0, 1];
        annex.extend_from_slice(SPS);
        annex.extend_from_slice(&[0, 0, 0, 1]);
        annex.extend_from_slice(PPS);
        annex.extend_from_slice(&[0, 0, 0, 1, 0x65, 0x88]);
        let mut r = AvcReader::default();
        let out = r.tag(&tag(2, 1, &annex));
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], AvcOut::Config(avcc_record(SPS, PPS).unwrap()));
        assert!(matches!(&out[1], AvcOut::Frame { key: true, .. }));
        // The same configuration is not sent twice.
        let again = r.tag(&tag(2, 1, &annex));
        assert_eq!(again.len(), 1);
        // An inter frame is not a key.
        let inter = r.tag(&tag(2, 1, &[0, 0, 0, 1, 0x41, 0x9a]));
        assert!(matches!(&inter[0], AvcOut::Frame { key: false, .. }));
    }

    #[test]
    fn a_sequence_header_is_the_configuration_and_flags_mark_keys() {
        let record = avcc_record(SPS, PPS).unwrap();
        let mut r = AvcReader::default();
        // No picture goes out before a configuration.
        assert!(r.tag(&tag(1, 1, &[0, 0, 0, 2, 0x65, 1])).is_empty());
        assert_eq!(r.tag(&tag(1, 0, &record)), vec![AvcOut::Config(record.clone())]);
        let out = r.tag(&tag(1, 1, &[0, 0, 0, 2, 0x25, 1]));
        assert!(matches!(&out[0], AvcOut::Frame { key: true, .. }));
    }

    #[test]
    fn the_codec_string_comes_from_the_profile_and_level() {
        let msg: Value = serde_json::from_str(&config_message(&avcc_record(SPS, PPS).unwrap(), Area { top: 0, width: 1280, height: 800 })).unwrap();
        assert_eq!(msg["codec"], "avc1.42e01f");
        assert_eq!(msg["height"], 800);
    }

    #[test]
    fn the_page_area_sits_under_the_bar_and_its_height_suits_the_encoder() {
        let full = Area { top: 0, width: super::super::WIDTH, height: super::super::HEIGHT };
        assert_eq!(Area::from_window(Some(800), Some(1280), Some(800)), Area { top: 0, width: 1280, height: 800 });
        assert_eq!(Area::from_window(Some(800), Some(1280), Some(755)), Area { top: 45, width: 1280, height: 752 });
        // The ordinary window measured on a server: the tab strip and
        // toolbar are 87 pixels.
        assert_eq!(Area::from_window(Some(863), Some(1535), Some(776)), Area { top: 87, width: 1534, height: 768 });
        // Nonsense falls back to the whole display.
        assert_eq!(Area::from_window(None, None, None), full);
        assert_eq!(Area::from_window(Some(800), Some(1280), Some(900)), full);
    }

    #[test]
    fn the_capture_joins_the_browser_and_keeps_the_sandbox() {
        let props = capture_unit(false).properties();
        for must in ["DynamicUser=yes", "PrivateNetwork=yes", "RestrictAddressFamilies=AF_UNIX", "JoinsNamespaceOf=virtues-browser.service"] {
            assert!(props.iter().any(|p| p == must), "missing {must}");
        }
        assert!(!props.iter().any(|p| p.starts_with("DeviceAllow")), "software capture needs no devices");
        let hw = capture_unit(true).properties();
        assert!(hw.iter().any(|p| p == "DeviceAllow=char-video4linux rw"));
        assert!(hw.iter().any(|p| p == "DevicePolicy=closed"));
    }

    #[test]
    fn viewer_input_becomes_cdp_events() {
        let call = |m: Value| input_event(&m).map(|(a, b)| (a.to_string(), b));
        let (method, ev) = call(json!({ "t": "mouse", "type": "down", "x": 10, "y": 20, "button": "left", "clicks": 2 })).unwrap();
        assert_eq!(method, "Input.dispatchMouseEvent");
        assert_eq!(ev["type"], "mousePressed");
        assert_eq!(ev["clickCount"], 2);
        let (_, ev) = call(json!({ "t": "key", "type": "down", "key": "a", "code": "KeyA", "keyCode": 65 })).unwrap();
        assert_eq!((ev["type"].as_str(), ev["text"].as_str()), (Some("keyDown"), Some("a")));
        // Ctrl+A selects instead of typing.
        let (_, ev) = call(json!({ "t": "key", "type": "down", "key": "a", "code": "KeyA", "keyCode": 65, "mods": 2 })).unwrap();
        assert_eq!(ev["type"], "rawKeyDown");
        assert!(ev.get("text").is_none());
        let (_, ev) = call(json!({ "t": "key", "type": "down", "key": "Enter", "code": "Enter", "keyCode": 13 })).unwrap();
        assert_eq!(ev["text"], "\r");
        let (method, _) = call(json!({ "t": "text", "text": "pasted" })).unwrap();
        assert_eq!(method, "Input.insertText");
        assert!(call(json!({ "t": "mouse", "type": "teleport" })).is_none());
    }
}
