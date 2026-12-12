//! Output helpers for `virtues link` / `virtues init`.
//!
//! The server exposes plain HTTP on :8000 and there are no certificates to
//! install. A browser cannot pair (it holds no iroh key), so every device
//! connects through the Virtues app.
//!
//! This module builds the URL list shown by `virtues link` / `virtues init`.
//!
//! It also auto-notices when this CLI invocation arrived over SSH (env vars,
//! falling back to `/proc` ancestry) and prints a concrete `ssh -L`
//! local-forward recipe. On client-isolated networks the printed LAN URL
//! never loads — but the SSH session the user is already typing in is a
//! proven transport to the box, so we fold it into the handoff and into the
//! `wait_for_new_device` 90-second hint (agents/build/onboarding.md: "auto-enable
//! nothing, auto-notice everything").

use std::net::{IpAddr, SocketAddr, UdpSocket};

/// Port the box's HTTP server listens on (LAN / loopback / the `:7117` helper).
/// A box-internal concern now that devices reach the box over iroh rather than
/// baking a port into a pairing bundle — previously `virtues_protocol::INTERNAL_PORT`.
pub const INTERNAL_PORT: u16 = 8000;

/// Local port we suggest for the `ssh -L` forward when the laptop's own
/// `INTERNAL_PORT` (8000) is already taken: `10000 + INTERNAL_PORT`. High
/// enough to be unprivileged and rarely occupied, and visibly derived from
/// the real port so the printed pair of commands reads as one recipe.
const FALLBACK_FWD_PORT: u16 = 18000;

/// One reachable pair URL we print to the user. The label is a short tag
/// ("Local", "LAN") and the `url` is what they paste into a browser.
pub struct ReachableUrl {
    pub label: &'static str,
    pub url: String,
}

/// Discover the box's primary outbound-facing IP address. Bind a UDP socket
/// to a public address (no traffic is sent — `connect()` on UDP only sets
/// the route); the OS then assigns us the local address that would be used
/// for that route. This is the address a client laptop on the same LAN
/// would reach the box on.
///
/// Returns `None` if we can't determine an address (rare; e.g. no network
/// configured at all). The caller falls back to printing only the loopback URL.
pub fn primary_ip() -> Option<IpAddr> {
    // 198.51.100.1 is documented test address space (RFC 5737) — we won't
    // actually send anything, but using a TEST-NET address avoids any
    // possibility of confusion with real traffic.
    let target: SocketAddr = "198.51.100.1:1".parse().ok()?;
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect(target).ok()?;
    socket.local_addr().ok().map(|a| a.ip())
}

/// Does the box have REAL internet — not just an IP address?
///
/// `primary_ip()` answers "do I have an address", and on a captive guest
/// network (a coworking space's, live) that is a lie with a UI: the box got
/// an IP, declared itself online, showed "Step 2 of 2" — and could not reach
/// anything, because the network gates traffic behind a portal. Every surface
/// that means "setup can proceed" must ask THIS question instead.
///
/// NetworkManager already runs connectivity checks; `full` is the only answer
/// that counts. `portal` and `limited` are precisely the lie this exists to
/// catch. Falls back to `primary_ip()` where nmcli is absent (dev hosts, DIY
/// boxes without NM) — the old behavior, no worse than before.
pub fn has_internet() -> bool {
    verdict_means_online(&connectivity())
}

/// NetworkManager's connectivity verdict, verbatim: `full` | `portal` |
/// `limited` | `none`, or `unknown` where nmcli is absent (dev hosts, DIY
/// /// servers without NM). `portal` means the network wants a browser sign-in
/// before it passes traffic, which `has_internet` counts as offline.
pub fn connectivity() -> String {
    match std::process::Command::new("nmcli")
        .args(["-t", "networking", "connectivity", "check"])
        .output()
    {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        _ => "unknown".into(),
    }
}

/// Interpret a [`connectivity`] verdict. Split out so callers that already
/// hold the verdict — the display heartbeat both shows it and gates on it —
/// don't run nmcli twice per tick.
pub fn verdict_means_online(verdict: &str) -> bool {
    match verdict {
        "full" => true,
        // nmcli absent: fall back to "do I have an address" — the old
        // behavior, no worse than before.
        "unknown" => primary_ip().is_some(),
        _ => false,
    }
}

/// The box's mDNS name (`<hostname>.local`). The installer registers the box
/// with Avahi, so this resolves on the LAN — it's the name we lead with in
/// every cross-device handoff (onboarding doctrine: `virtues.local`, never
/// `localhost`, for anything meant to be opened on another device).
///
/// On a Mac the name the Mac answers for on the network is its Local Hostname
/// (`scutil --get LocalHostName`, set in System Settings › Sharing), which
/// can differ from `hostname`: `hostname` follows whatever name the network's
/// DHCP or DNS last handed the Mac.
pub fn mdns_host() -> String {
    let output = |program: &str, args: &[&str]| {
        std::process::Command::new(program)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let mac = if cfg!(target_os = "macos") { output("scutil", &["--get", "LocalHostName"]) } else { None };
    let host = mac
        .or_else(|| {
            std::fs::read_to_string("/proc/sys/kernel/hostname")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .or_else(|| output("hostname", &[]))
        .unwrap_or_else(|| "virtues".to_string());
    mdns_name(&host)
}

/// `<host>.local` from a hostname. A Mac's `hostname` already ends in
/// `.local`, so it is not added twice.
fn mdns_name(host: &str) -> String {
    let len = host.len();
    let bare = if len > 6 && host.is_char_boundary(len - 6) && host[len - 6..].eq_ignore_ascii_case(".local") {
        &host[..len - 6]
    } else {
        host
    };
    format!("{bare}.local")
}

/// Addresses of this box, for someone to type into the app.
///
/// **These are ORIGINS, not pair links, and that is the correction.** This
/// function used to return `http://…/pair#t=<token>` URLs, and `virtues init`
/// printed them under "No app yet? Open in a browser on your network:". A
/// browser cannot pair — an allowlisted iroh key is the credential and a tab
/// holds none, so `/api/pair/consume` rejects `kind: "browser"` and the `/pair`
/// page exists only to say so. The DIY installer's final screen therefore
/// offered a dead end as its fallback for the user least able to recover from
/// one. See `(auth)/pair/+page.svelte`.
///
/// The app finds the box by itself on a normal network; this list is for when
/// it cannot — an office LAN that isolates clients, or a box on another
/// subnet — and it goes in the app's "enter its address" field.
///
/// Order matters, as before:
///   1. the mDNS name, what a human should use from another machine here
///   2. the raw LAN IP, because mDNS is flaky on some clients and filtered on
///      some networks
///   3. loopback, for something running on the box itself ([`THIS_MACHINE`]),
///      which a device anywhere else cannot use
pub fn reachable_box_origins(is_dev: bool, web_port: &str) -> Vec<ReachableUrl> {
    if is_dev {
        return vec![ReachableUrl {
            label: "Local",
            url: format!("http://localhost:{web_port}"),
        }];
    }
    let mut urls = vec![ReachableUrl {
        label: "Any device",
        url: format!("http://{}:{INTERNAL_PORT}", mdns_host()),
    }];
    if let Some(ip) = primary_ip() {
        let host = match ip {
            IpAddr::V4(v4) => v4.to_string(),
            IpAddr::V6(v6) => format!("[{v6}]"),
        };
        urls.push(ReachableUrl {
            label: "(if .local fails)",
            url: format!("http://{host}:{INTERNAL_PORT}"),
        });
    }
    urls.push(ReachableUrl {
        label: THIS_MACHINE,
        url: format!("http://localhost:{INTERNAL_PORT}"),
    });
    urls
}

/// The label of the one [`reachable_box_origins`] entry that works only on
/// this machine, which `virtues pair` prints apart from the others.
pub const THIS_MACHINE: &str = "This machine";

/// A pairing line: the address, with this server's id as its user part when
/// there is one, then the code. The QR code holds one, and `virtues pair`
/// prints them for pasting.
///
/// The app reads the id and refuses a server that answers with any other
/// (`virtues_reach_client::pair`). The id is also what lets the app pair
/// through the relay when it can't reach the address, so a pasted line works
/// behind a firewall or on a network that keeps devices apart, and a typed
/// code does not. An app from before the id reads the line as a plain address.
pub fn pair_line(server_id: Option<&str>, origin: &str, display_code: &str) -> String {
    format!("{}   {display_code}", pinned_origin(server_id, origin))
}

/// `origin` with the server id as its user part, or `origin` as it is when
/// there is no id or the origin has no `http://` or `https://` scheme.
pub fn pinned_origin(server_id: Option<&str>, origin: &str) -> String {
    let Some(id) = server_id.filter(|id| !id.is_empty()) else {
        return origin.to_string();
    };
    for scheme in ["http://", "https://"] {
        if let Some(rest) = origin.strip_prefix(scheme) {
            return format!("{scheme}{id}@{rest}");
        }
    }
    origin.to_string()
}

/// The pairing line the QR code holds, for the address `host:port`.
pub fn qr_pair_line(server_id: Option<&str>, host: &str, port: u16, display_code: &str) -> String {
    pair_line(server_id, &format!("http://{host}:{port}"), display_code)
}

/// `virtues pair --json`: the code, the addresses another device on the
/// network can reach this server at, when the code expires, and the server's
/// id when it has one (`api::pair::server_id`). The addresses stay plain; a
/// reader that wants the pinned form joins them with `server_id` the way
/// [`pinned_origin`] does.
///
/// The addresses are the LAN address first, because a phone or another
/// computer may not resolve `.local`, then the `.local` name. Loopback is left
/// out: a client on this same machine (the Mac app after an install) dials
/// `http://127.0.0.1:8000` on its own, and the pair route takes the code from
/// loopback like from anywhere else (`api::pair::consume_handler`).
pub fn pair_json(minted: &crate::api::pair::MintedToken, server_id: Option<&str>) -> serde_json::Value {
    pair_json_with(minted, server_id, primary_ip(), &mdns_host())
}

fn pair_json_with(
    minted: &crate::api::pair::MintedToken,
    server_id: Option<&str>,
    lan: Option<IpAddr>,
    mdns: &str,
) -> serde_json::Value {
    let mut addresses = Vec::new();
    if let Some(ip) = lan {
        addresses.push(match ip {
            IpAddr::V4(v4) => format!("http://{v4}:{INTERNAL_PORT}"),
            IpAddr::V6(v6) => format!("http://[{v6}]:{INTERNAL_PORT}"),
        });
    }
    addresses.push(format!("http://{mdns}:{INTERNAL_PORT}"));
    let mut json = serde_json::json!({
        "code": minted.token,
        "addresses": addresses,
        "expires_at": minted.expires_at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    });
    if let Some(id) = server_id.filter(|id| !id.is_empty()) {
        json["server_id"] = serde_json::Value::String(id.to_string());
    }
    json
}

/// The host string for any handoff that must work without mDNS: the raw LAN
/// IP ([bracketed] for v6), falling back to the mDNS name only when no
/// address is discoverable at all. Shared by the QR URL and the SSH
/// local-forward recipe — both target a context (phone camera, foreign
/// laptop) where `.local` resolution can't be assumed.
pub fn forward_host() -> String {
    match primary_ip() {
        Some(IpAddr::V4(v4)) => v4.to_string(),
        Some(IpAddr::V6(v6)) => format!("[{v6}]"),
        None => mdns_host(),
    }
}

/// Pull the box-side IP out of an `SSH_CONNECTION` value
/// ("client_ip client_port server_ip server_port") — the third field is the
/// address the client connected *to*.
fn parse_ssh_server_ip(conn: &str) -> Option<String> {
    conn.split_whitespace()
        .nth(2)
        .map(str::to_string)
        .filter(|s| !s.is_empty())
}

/// The IP the SSH client actually reached this box on — *provably reachable*,
/// because the laptop is connected through it right now. Read from
/// `SSH_CONNECTION` (present in the login shell) or, since the
/// `sudo -u virtues` re-exec strips it, from the `VIRTUES_SSH_SERVER_IP` that
/// `maybe_reexec_as_service_user` threads across that boundary.
fn ssh_server_ip() -> Option<String> {
    std::env::var("SSH_CONNECTION")
        .ok()
        .as_deref()
        .and_then(parse_ssh_server_ip)
        .or_else(|| {
            std::env::var("VIRTUES_SSH_SERVER_IP")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
}

/// The host for the `ssh -L … user@HOST` recipe — the address the laptop can
/// actually reach the box on, in priority order:
///   1. the IP the SSH client connected to (provably reachable),
///   2. a detected user-run overlay address (Tailscale et al.),
///   3. the LAN IP.
/// The LAN IP is **last** on purpose: on the very networks where the forward
/// matters (client-isolated wifi), it's the one address the laptop *can't*
/// reach — which is exactly the bug where the box printed an unusable command.
pub fn ssh_forward_host() -> String {
    if let Some(ip) = ssh_server_ip() {
        return ip;
    }
    if let Some(addr) = crate::net_check::compute_net_status().byo.and_then(|b| b.addr) {
        return addr.to_string();
    }
    forward_host()
}

// ─── SSH session auto-notice ────────────────────────────────────────────────
// Headless DIY installs happen over SSH (`ssh box`, then `curl | sudo sh`,
// which execs `sudo -u virtues virtues init`). On client-isolated wifi the
// printed LAN URL never loads — but the SSH session itself is a working
// transport: `ssh -L 8000:localhost:8000 user@box` gives the app a route to
// pair over, with the code. A browser uses the console socket instead
// (`crate::console_socket`). We never install or enable sshd; we only
// notice a session that already exists and print the concrete forward
// command.

/// Evidence this CLI invocation arrived over SSH.
pub struct SshContext {
    /// Login user on the box for the printed `ssh user@host`; None when it
    /// can't be determined honestly (the command then omits `user@`).
    pub user: Option<String>,
}

/// Detect whether this process is running inside an SSH session.
///
/// Tier 1: `SSH_CONNECTION` / `SSH_CLIENT` / `SSH_TTY` in the environment.
/// sudo's `env_reset` strips all three — which is exactly why tier 2 exists:
/// the install chain is `curl | sudo sh → exec sudo -u virtues virtues init`,
/// two sudo hops away from the shell sshd spawned.
///
/// Tier 2 (Linux only): walk the parent-process chain through `/proc` looking
/// for an `sshd` ancestor. Known gaps, both deliberate:
///   - containers: the PPid chain dead-ends at the namespace's init (pid 1),
///     so the sshd on the host is invisible — we silently report "no SSH",
///     which is correct from inside the container.
///   - mosh: the server detaches from sshd after login, so there is no sshd
///     ancestor — not detected. mosh users forfeit the hint, nothing breaks.
pub fn ssh_context() -> Option<SshContext> {
    let env_says_ssh = ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"]
        .iter()
        .any(|v| std::env::var_os(v).is_some());

    #[cfg(target_os = "linux")]
    let detected = env_says_ssh || sshd_in_ancestry();
    #[cfg(not(target_os = "linux"))]
    let detected = env_says_ssh;

    if !detected {
        return None;
    }
    Some(SshContext { user: ssh_login_user() })
}

/// Walk the PPid chain from this process upward, matching each ancestor's
/// `/proc/<pid>/comm` against sshd. Stops at pid ≤ 1 (init / namespace
/// root), after 32 hops (paranoia guard against a corrupt chain), or on any
/// read error (ancestor exited mid-walk → the chain honestly ends → false).
#[cfg(target_os = "linux")]
fn sshd_in_ancestry() -> bool {
    let mut pid = std::process::id();
    for _ in 0..32 {
        if pid <= 1 {
            return false;
        }
        let Ok(comm) = std::fs::read_to_string(format!("/proc/{pid}/comm")) else {
            return false;
        };
        if comm_is_sshd(&comm) {
            return true;
        }
        let Ok(status) = std::fs::read_to_string(format!("/proc/{pid}/status")) else {
            return false;
        };
        let Some(ppid) = parse_ppid(&status) else {
            return false;
        };
        pid = ppid;
    }
    false
}

/// Extract `PPid:` from `/proc/<pid>/status` contents. Pure for tests.
#[cfg(any(target_os = "linux", test))]
fn parse_ppid(status: &str) -> Option<u32> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("PPid:"))
        .and_then(|rest| rest.trim().parse().ok())
}

/// Does a `/proc/<pid>/comm` value name an sshd process? `starts_with`
/// (after trimming the trailing newline) rather than equality: OpenSSH ≥ 9.8
/// splits into `sshd-session` / `sshd-auth` per connection, and comm
/// truncates at 15 chars anyway. Plain `ssh` (a client) must NOT match.
#[cfg(any(target_os = "linux", test))]
fn comm_is_sshd(comm: &str) -> bool {
    comm.trim().starts_with("sshd")
}

/// Best-effort login user for the printed `ssh user@host`.
///
/// `SUDO_USER` is NOT the first choice: under the installer's nested sudo
/// (`curl | sudo sh → exec sudo -u virtues …`) the inner sudo sees the outer
/// one's root, so `SUDO_USER=root` — useless. The controlling tty's owner
/// survives both hops: sshd chowns the pty to the login user, and sudo
/// (without `use_pty`) leaves the ctty alone. Fallback chain: ctty owner →
/// `SUDO_USER` (only if set and ≠ "root") → None.
fn ssh_login_user() -> Option<String> {
    #[cfg(target_os = "linux")]
    if let Some(name) = ctty_owner_name() {
        return Some(name);
    }
    std::env::var("SUDO_USER")
        .ok()
        .filter(|u| !u.is_empty() && u != "root")
}

/// Resolve the controlling tty's owner to a username via /proc + /etc/passwd.
///
/// Returns None when there's no ctty, it isn't a pts, the pty is root-owned
/// (newer sudo's `use_pty` — Ubuntu 24.04 default — reallocates a fresh
/// root-owned pty, so uid 0 here tells us nothing about the login user), or
/// the uid has no passwd entry. The caller then falls back to `SUDO_USER`.
#[cfg(target_os = "linux")]
fn ctty_owner_name() -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let tty_nr = tty_nr_from_stat(&stat)?;
    if tty_nr == 0 {
        return None; // no controlling tty at all
    }
    // Decode the kernel's packed dev_t: major is bits 8-19, minor is bits
    // 0-7 plus the high bits parked at 20+.
    let major = (tty_nr >> 8) & 0xfff;
    let minor = (tty_nr & 0xff) | ((tty_nr >> 12) << 8);
    // Unix98 pty slaves own majors 136-143; each major carries 256 minors.
    if !(136..=143).contains(&major) {
        return None;
    }
    let pts = minor + (major - 136) * 256;
    let uid = std::fs::metadata(format!("/dev/pts/{pts}")).ok()?.uid();
    if uid == 0 {
        return None;
    }
    let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
    passwd_name_for_uid(&passwd, uid)
}

/// Extract `tty_nr` (field 7) from `/proc/<pid>/stat` contents. Pure.
///
/// The comm field (field 2) is the process name in parens and may itself
/// contain spaces and parens — `a.out (deleted))` is legal — so the only
/// safe parse splits AFTER THE LAST `)`. Fields after comm are
/// `state ppid pgrp session tty_nr`, so tty_nr is whitespace token 4.
///
/// Deliberately a dumb extractor: tty_nr 0 ("no ctty") is returned as
/// `Some(0)` — interpreting 0 is the caller's job.
#[cfg(any(target_os = "linux", test))]
fn tty_nr_from_stat(stat: &str) -> Option<i32> {
    let (_, after_comm) = stat.rsplit_once(')')?;
    after_comm.split_whitespace().nth(4)?.parse().ok()
}

/// Find the username for a uid in /etc/passwd contents. Pure; malformed
/// lines are skipped rather than failing the whole lookup.
#[cfg(any(target_os = "linux", test))]
fn passwd_name_for_uid(passwd: &str, uid: u32) -> Option<String> {
    passwd.lines().find_map(|line| {
        // A passwd record is exactly 7 ':'-fields (name:pw:uid:gid:gecos:
        // home:shell) — anything shorter is garbage and must never yield a
        // username we'd print into an ssh command.
        let fields: Vec<&str> = line.split(':').collect();
        if fields.len() != 7 || fields[0].is_empty() {
            return None;
        }
        let line_uid: u32 = fields[2].trim().parse().ok()?;
        (line_uid == uid).then(|| fields[0].to_string())
    })
}

/// `user@host` for the printed ssh command — or bare `host` when the login
/// user couldn't be determined honestly. Shared by the init/login handoff
/// block and the `wait_for_new_device` hint so the two never drift.
fn forward_target(ctx: &SshContext, host: &str) -> String {
    match &ctx.user {
        Some(user) => format!("{user}@{host}"),
        None => host.to_string(),
    }
}

/// The SSH local-forward recipe printed after the QR in the init/login
/// handoff. Pure — returns the lines so it's testable; the caller prints
/// them. Two-space indent matches `print_link_output`'s style.
pub fn ssh_handoff_block(ctx: &SshContext, host: &str) -> Vec<String> {
    let target = forward_target(ctx, host);
    vec![
        "  On SSH — the app needs to reach your server on the same network.".to_string(),
        "  If your network blocks device traffic (office/hotel), forward the port:".to_string(),
        String::new(),
        format!("    ssh -L {INTERNAL_PORT}:localhost:{INTERNAL_PORT} {target}"),
        // "in the app", not "in the app or browser". The forward is a route to
        // the box, not a way around the credential: whatever arrives at the far
        // end still has to hold an iroh key, and a browser does not.
        format!("    then give the app this address:  http://localhost:{INTERNAL_PORT}"),
        String::new(),
        format!(
            "    (if port {INTERNAL_PORT} is busy: ssh -L {FALLBACK_FWD_PORT}:localhost:{INTERNAL_PORT} {target}"
        ),
        format!("     → http://localhost:{FALLBACK_FWD_PORT})"),
    ]
}

/// What `virtues pair` says after 90 seconds with no device.
const STILL_WAITING: [&str; 4] = [
    "  Still waiting. If the app can't find this server, paste one of the lines",
    "  above into it, or scan the QR code with the iPhone app. With either one,",
    "  the app can pair through the relay when this network or a firewall stops",
    "  it from reaching the server directly.",
];

/// Wait until a NEW device pairs. The standing code is replaced after use, so
/// we watch for an additional non-revoked device row rather than one token's
/// state. After 90s of silence it says how to pair when the app can't reach
/// this server: the pasted line or the QR code, which both carry the id the
/// relay needs.
pub async fn wait_for_new_device(pool: &sqlx::PgPool) -> anyhow::Result<()> {
    const HINT_AFTER: std::time::Duration = std::time::Duration::from_secs(90);
    let baseline: i64 =
        sqlx::query_scalar("SELECT count(*) FROM app_device WHERE revoked_at IS NULL")
            .fetch_one(pool)
            .await?;
    let start = std::time::Instant::now();
    let mut hinted = false;
    loop {
        let current: i64 =
            sqlx::query_scalar("SELECT count(*) FROM app_device WHERE revoked_at IS NULL")
                .fetch_one(pool)
                .await?;
        if current > baseline {
            return Ok(());
        }
        if !hinted && start.elapsed() >= HINT_AFTER {
            hinted = true;
            println!();
            for line in STILL_WAITING {
                println!("{line}");
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pair_json_is_the_shape_the_installer_reads() {
        use chrono::TimeZone;
        let minted = crate::api::pair::MintedToken {
            id: "tok_1".into(),
            token: "123456".into(),
            expires_at: chrono::Utc.with_ymd_and_hms(2026, 11, 23, 18, 30, 0).unwrap(),
            status: "authorized".into(),
        };
        let lan: IpAddr = "192.168.1.20".parse().unwrap();
        assert_eq!(
            pair_json_with(&minted, None, Some(lan), "studio.local"),
            serde_json::json!({
                "code": "123456",
                "addresses": ["http://192.168.1.20:8000", "http://studio.local:8000"],
                "expires_at": "2026-11-23T18:30:00Z",
            })
        );
        let printed = pair_json_with(&minted, None, None, "studio.local").to_string();
        assert!(!printed.contains('\n'), "one line: {printed}");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&printed).unwrap()["addresses"],
            serde_json::json!(["http://studio.local:8000"])
        );
    }

    #[test]
    fn pair_json_names_the_server_when_it_has_an_id() {
        use chrono::TimeZone;
        let minted = crate::api::pair::MintedToken {
            id: "tok_1".into(),
            token: "123456".into(),
            expires_at: chrono::Utc.with_ymd_and_hms(2026, 11, 23, 18, 30, 0).unwrap(),
            status: "authorized".into(),
        };
        let id = "ab".repeat(32);
        let json = pair_json_with(&minted, Some(&id), None, "studio.local");
        assert_eq!(json["server_id"], serde_json::json!(id));
        assert!(pair_json_with(&minted, Some(""), None, "studio.local").get("server_id").is_none());
    }

    #[test]
    fn a_pasted_line_carries_the_server_id_like_the_qr_line() {
        let id = "ab".repeat(32);
        assert_eq!(
            pair_line(Some(&id), "http://studio.local:8000", "123 456"),
            format!("http://{id}@studio.local:8000   123 456")
        );
        assert_eq!(
            pair_line(Some(&id), "http://[2001:db8::20]:8000", "123 456"),
            format!("http://{id}@[2001:db8::20]:8000   123 456")
        );
        assert_eq!(pair_line(None, "http://studio.local:8000", "123 456"), "http://studio.local:8000   123 456");
        assert_eq!(pinned_origin(Some(&id), "studio.local:8000"), "studio.local:8000");
    }

    #[test]
    fn the_qr_line_carries_the_server_id_in_its_address() {
        let id = "ab".repeat(32);
        assert_eq!(
            qr_pair_line(Some(&id), "192.168.1.20", 8000, "123 456"),
            format!("http://{id}@192.168.1.20:8000   123 456")
        );
        assert_eq!(qr_pair_line(None, "192.168.1.20", 8000, "123 456"), "http://192.168.1.20:8000   123 456");
        assert_eq!(qr_pair_line(Some(""), "192.168.1.20", 8000, "123 456"), "http://192.168.1.20:8000   123 456");
        // An app from before the pin sends its request to the same server.
        let u = url::Url::parse(&format!("http://{id}@192.168.1.20:8000/api/pair/consume")).unwrap();
        assert_eq!(u.host_str(), Some("192.168.1.20"));
        assert_eq!(u.path(), "/api/pair/consume");
    }

    #[test]
    fn mdns_name_adds_local_once() {
        assert_eq!(mdns_name("virtues"), "virtues.local");
        assert_eq!(mdns_name("Nicks-MacBook-Pro.local"), "Nicks-MacBook-Pro.local");
        assert_eq!(mdns_name("box.LOCAL"), "box.local");
    }

    // ── parse_ppid ──────────────────────────────────────────────────────────

    #[test]
    fn parse_ppid_tab_separated() {
        let status = "Name:\tbash\nUmask:\t0022\nPPid:\t4242\nTracerPid:\t0\n";
        assert_eq!(parse_ppid(status), Some(4242));
    }

    #[test]
    fn parse_ppid_space_separated() {
        assert_eq!(parse_ppid("PPid:   17\n"), Some(17));
    }

    #[test]
    fn parse_ppid_missing_line() {
        // `Pid:` and `TracerPid:` must not match the `PPid:` prefix.
        let status = "Name:\tbash\nPid:\t9\nTracerPid:\t0\n";
        assert_eq!(parse_ppid(status), None);
    }

    // ── comm_is_sshd ────────────────────────────────────────────────────────

    #[test]
    fn comm_matches_sshd_family() {
        // /proc comm comes with a trailing newline.
        assert!(comm_is_sshd("sshd\n"));
        // OpenSSH ≥ 9.8 per-connection processes.
        assert!(comm_is_sshd("sshd-session\n"));
        assert!(comm_is_sshd("sshd-auth\n"));
    }

    #[test]
    fn comm_rejects_ssh_client_and_others() {
        assert!(!comm_is_sshd("ssh\n")); // the *client* is not a session proof
        assert!(!comm_is_sshd("bash\n"));
        assert!(!comm_is_sshd("\n"));
    }

    // ── tty_nr_from_stat ────────────────────────────────────────────────────

    #[test]
    fn tty_nr_normal_stat_line() {
        // 34816 = 0x8800 → major 136, minor 0 → /dev/pts/0
        let stat = "12345 (virtues) S 1 12345 12345 34816 12345 4194304 1000 0 0 0";
        assert_eq!(tty_nr_from_stat(stat), Some(34816));
    }

    #[test]
    fn tty_nr_survives_paren_bomb_comm() {
        // comm may contain spaces and parens; only splitting after the LAST
        // ')' parses this correctly.
        let stat = "999 (weird name)) S 1 2 3 34817 5 6";
        assert_eq!(tty_nr_from_stat(stat), Some(34817));
    }

    #[test]
    fn tty_nr_zero_is_some_zero() {
        // Dumb extractor by design: 0 ("no ctty") is the CALLER's call.
        let stat = "1 (init) S 0 1 1 0 -1 4194560";
        assert_eq!(tty_nr_from_stat(stat), Some(0));
    }

    #[test]
    fn tty_nr_malformed_stat_is_none() {
        assert_eq!(tty_nr_from_stat("garbage with no close paren"), None);
        assert_eq!(tty_nr_from_stat("1 (init) S 0 1"), None); // too few fields
    }

    // ── passwd_name_for_uid ─────────────────────────────────────────────────

    const PASSWD: &str = "root:x:0:0:root:/root:/bin/bash\n\
                          daemon:x:1:1:daemon:/usr/sbin:/usr/sbin/nologin\n\
                          adam:x:1000:1000:Adam:/home/adam:/bin/zsh\n";

    #[test]
    fn passwd_hit() {
        assert_eq!(passwd_name_for_uid(PASSWD, 1000), Some("adam".to_string()));
        assert_eq!(passwd_name_for_uid(PASSWD, 0), Some("root".to_string()));
    }

    #[test]
    fn passwd_miss() {
        assert_eq!(passwd_name_for_uid(PASSWD, 4321), None);
    }

    #[test]
    fn passwd_malformed_lines_are_skipped() {
        let mangled = "not a passwd line\n::\nadam:x:1000:1000::/home/adam:/bin/zsh\n";
        assert_eq!(passwd_name_for_uid(mangled, 1000), Some("adam".to_string()));
        assert_eq!(passwd_name_for_uid("uid only::1000", 1000), None);
    }

    // ── parse_ssh_server_ip ──────────────────────────────────────────────────

    #[test]
    fn ssh_server_ip_extraction() {
        // SSH_CONNECTION = "client_ip client_port server_ip server_port"
        assert_eq!(
            parse_ssh_server_ip("10.1.4.22 53412 10.0.0.5 22").as_deref(),
            Some("10.0.0.5")
        );
        // Reached over Tailscale → the overlay IP is the server field.
        assert_eq!(
            parse_ssh_server_ip("100.64.0.2 51000 100.64.0.1 22").as_deref(),
            Some("100.64.0.1")
        );
        // IPv6 server address, bare (ssh accepts `user@<bare v6>`).
        assert_eq!(
            parse_ssh_server_ip("2001:db8::1 51000 2001:db8::5 22").as_deref(),
            Some("2001:db8::5")
        );
        // Malformed / truncated → None, never a bogus target.
        assert_eq!(parse_ssh_server_ip("10.1.4.22 53412"), None);
        assert_eq!(parse_ssh_server_ip(""), None);
    }

    // ── forward_target ──────────────────────────────────────────────────────

    #[test]
    fn forward_target_with_and_without_user() {
        let with = SshContext { user: Some("adam".to_string()) };
        let without = SshContext { user: None };
        assert_eq!(forward_target(&with, "10.1.4.22"), "adam@10.1.4.22");
        assert_eq!(forward_target(&without, "10.1.4.22"), "10.1.4.22");
    }

    #[test]
    fn forward_target_ipv6_bracketed_host() {
        let ctx = SshContext { user: Some("adam".to_string()) };
        assert_eq!(
            forward_target(&ctx, "[2001:db8::42]"),
            "adam@[2001:db8::42]"
        );
    }

    // ── ssh_handoff_block ───────────────────────────────────────────────────

    #[test]
    fn handoff_block_with_user() {
        let ctx = SshContext { user: Some("adam".to_string()) };
        let lines = ssh_handoff_block(&ctx, "10.1.4.22");
        let joined = lines.join("\n");
        assert!(lines[0].contains("On SSH"));
        assert!(joined.contains("ssh -L 8000:localhost:8000 adam@10.1.4.22"));
        assert!(joined.contains("http://localhost:8000"));
        // Fallback recipe: forward from 18000 on the laptop to 8000 on the box.
        assert!(joined.contains("ssh -L 18000:localhost:8000 adam@10.1.4.22"));
        assert!(joined.contains("http://localhost:18000"));
    }

    #[test]
    fn handoff_block_offers_no_browser_pair_link() {
        // The forward is a ROUTE to the box, not a way around the credential.
        // Printing a `/pair#t=…` URL here told an operator to finish in a
        // browser, which cannot hold an iroh key and so cannot pair — the same
        // dead end `print_link_output` used to offer. See `reachable_box_origins`.
        let ctx = SshContext { user: Some("adam".to_string()) };
        let joined = ssh_handoff_block(&ctx, "10.1.4.22").join("\n");
        assert!(!joined.contains("/pair"), "handoff still links to /pair: {joined}");
        assert!(!joined.contains("#t="), "handoff still carries a token: {joined}");
        assert!(!joined.contains("browser"), "handoff still says browser: {joined}");
    }

    #[test]
    fn handoff_block_without_user_omits_at() {
        let ctx = SshContext { user: None };
        let joined = ssh_handoff_block(&ctx, "10.1.4.22").join("\n");
        assert!(joined.contains("ssh -L 8000:localhost:8000 10.1.4.22"));
        assert!(!joined.split("ssh").nth(1).unwrap_or("").contains('@'));
    }

    #[test]
    fn box_origins_are_origins_not_pair_links() {
        // The regression this pins: these used to be `/pair#t=<token>` URLs
        // printed under "No app yet? Open in a browser". Every one of them
        // landed on a page whose only job is to say a browser cannot pair.
        for u in reachable_box_origins(false, "5173") {
            assert!(!u.url.contains("/pair"), "{} is a pair link", u.url);
            assert!(!u.url.contains('#'), "{} carries a fragment", u.url);
            assert!(u.url.starts_with("http://"), "{} is not an origin", u.url);
        }
    }
}
