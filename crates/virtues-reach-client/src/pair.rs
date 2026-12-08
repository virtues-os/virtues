//! Pair flow — consume a one-time pair token from the box.
//!
//! The device generates its own iroh key, submits its EndpointId (so the box
//! allowlists it), and gets back the box's reach ticket (`{box_node_id,
//! relay_url, box_direct_addrs}`) + this device's `device_id`. We persist a
//! [`PairedBox`] via the caller's [`BoxStore`]. Consume itself is plain HTTP to
//! the box's LAN origin — the device isn't allowlisted yet, so it can't use
//! iroh until after this succeeds.
//!
//! # Which server answered
//!
//! Plain HTTP means anything on the network that answers `POST
//! /api/pair/consume` can hand back a `box_node_id`, and every later request
//! goes to whichever key that names. Two checks stand against a server that
//! is not the one the person meant:
//!
//! - **Pinned from the QR.** The QR `virtues pair` prints carries the
//!   server's id (`http://<id>@<address>   <code>`, see
//!   `virtues-core`'s `print_link_output`). [`consume`] is given it as
//!   `expected_server_id` and refuses, before storing anything, a reply that
//!   names any other id or none.
//! - **Checked when typed.** A typed code carries no id. The app shows
//!   [`server_fingerprint`] of the id it paired with, and `virtues pair`
//!   prints the same fingerprint, so the person can compare the two.
//!
//! Once stored, the id never changes: [`refresh_reach`] refuses a reply that
//! names another one. The iroh handshake then proves every later connection
//! is to the key stored here.
//!
//! Field names on the wire are fixed by `virtues-core::api::pair` — keep in sync.

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;
use url::Url;

use crate::model::PairedBox;
use crate::store::BoxStore;

/// Body the box's `POST /api/pair/consume` accepts.
#[derive(Debug, Serialize)]
struct ConsumeRequest {
    /// The raw pair token (the 6-digit code, whitespace stripped).
    token: String,
    /// Device kind — determines the device label + per-credential action fan-out.
    /// e.g. `"desktop_app"` or `"mobile_app"`.
    kind: String,
    /// Free-form device metadata for the Devices page.
    device_info: serde_json::Value,
    /// This device's iroh EndpointId (hex) — allowlisted by the box. THIS is the
    /// credential; no bearer.
    device_node_id: String,
}

/// Response from `POST /api/pair/consume`.
#[derive(Debug, Deserialize)]
pub(crate) struct ConsumeResponse {
    #[serde(default)]
    device_id: Option<String>,
    #[serde(default)]
    box_node_id: Option<String>,
    #[serde(default)]
    relay_url: Option<String>,
    #[serde(default)]
    box_direct_addrs: Vec<String>,
    /// Device-anchored webhook mapping, e.g. `{"ios_ingest": "ios-ingest.dev_…"}`.
    #[serde(default)]
    skill_ids: std::collections::HashMap<String, String>,
}

/// A device identity minted for a pairing whose consume exchange rides another
/// transport (a paired laptop's QR handoff, `handoff.rs`): the `node_id`
/// travels to the box for
/// allowlisting; the secret stays here until [`finish_consume`] persists it
/// alongside the box's response.
pub struct MintedIdentity {
    pub node_id: String,
    secret_hex: String,
}

impl MintedIdentity {
    /// The raw seed, for the ONE case that has to move an identity off the
    /// machine that minted it: the pairing handoff, where a paired laptop
    /// mints a phone's identity, enrolls its public half with the box, and
    /// hands the seed to the phone in a QR (see `pair_door`'s sibling flow).
    ///
    /// Deliberately narrow and deliberately named. Everywhere else the seed
    /// stays inside this type on the device that generated it — which is why
    /// the field is private and this is a method you have to reach for.
    pub fn secret_hex_for_handoff(&self) -> &str {
        &self.secret_hex
    }

    /// Rebuild an identity from a seed handed over by a paired device. The
    /// node id is DERIVED, never carried: a payload claiming a public key that
    /// doesn't match its seed would otherwise install a record that can never
    /// dial anything, failing later and somewhere else.
    pub fn from_handoff_secret(secret_hex: &str) -> Result<Self> {
        let bytes = hex::decode(secret_hex.trim()).context("decode handoff seed")?;
        let seed: [u8; 32] = bytes
            .as_slice()
            .try_into()
            .map_err(|_| anyhow!("handoff seed must be 32 bytes, got {}", bytes.len()))?;
        Ok(MintedIdentity {
            node_id: virtues_iroh::SecretKey::from_bytes(&seed).public().to_string(),
            secret_hex: hex::encode(seed),
        })
    }
}

/// Mint a fresh iroh identity for this device — the same generation
/// [`consume`] performs inline for the HTTP path.
pub fn mint_identity() -> MintedIdentity {
    let mut seed = [0u8; 32];
    {
        use rand::RngCore;
        rand::rng().fill_bytes(&mut seed);
    }
    MintedIdentity {
        node_id: virtues_iroh::SecretKey::from_bytes(&seed).public().to_string(),
        secret_hex: hex::encode(seed),
    }
}

/// Parse the server's answer to an enrollment another device asked for
/// (`POST /api/devices/enroll-peer`), and refuse one the new device could not
/// pair from. It has to name the device the server created, the server's id,
/// and at least one way to reach the server: its relay or a direct address.
///
/// A device that stored less would show as paired and never connect, and a
/// phone that pairs by a scan code has no other way to learn what is missing.
/// The paired Mac checks before it draws the code, and the phone checks again
/// when it reads one.
pub(crate) fn parse_enroll_reply(json: &str) -> Result<ConsumeResponse> {
    let parsed: ConsumeResponse = serde_json::from_str(json).map_err(|e| {
        tracing::warn!(error = %e, "pairing: the server's enroll reply isn't JSON");
        anyhow!("Your server sent an answer this app couldn't read. Update the app.")
    })?;
    let has = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.trim().is_empty());
    if !has(&parsed.device_id) {
        bail!("Your server didn't add the device. Try again.");
    }
    if !has(&parsed.box_node_id) || (!has(&parsed.relay_url) && parsed.box_direct_addrs.is_empty()) {
        bail!("Your server isn't ready to connect devices yet. Wait a minute, then try again.");
    }
    Ok(parsed)
}

/// Complete a pairing whose enrollment another device carried (a paired
/// laptop's scan code, `handoff.rs`). Checks the box's reply
/// ([`parse_enroll_reply`]) and persists the same [`PairedBox`] the HTTP path
/// stores.
///
/// `box_url` is derived rather than known: there is no origin this device
/// dialed. The box's first IPv4 direct address stands in (LAN HTTP is
/// only the fallback path — iroh is the real reach), with the mDNS default
/// when the box reported none.
pub fn finish_consume(
    store: &dyn BoxStore,
    response_json: &str,
    identity: MintedIdentity,
) -> Result<PairedBox> {
    let mut parsed = parse_enroll_reply(response_json)?;
    let box_url = parsed
        .box_direct_addrs
        .iter()
        .filter_map(|a| a.parse::<std::net::SocketAddr>().ok())
        .find(|a| a.is_ipv4())
        .map(|a| format!("http://{}:8000", a.ip()))
        .unwrap_or_else(|| "http://virtues.local:8000".to_string());
    let skill_ids = std::mem::take(&mut parsed.skill_ids);
    let rec = PairedBox {
        box_url,
        device_id: parsed.device_id,
        box_node_id: parsed.box_node_id.filter(|s| !s.is_empty()),
        relay_url: parsed.relay_url.filter(|s| !s.is_empty()),
        box_direct_addrs: parsed.box_direct_addrs,
        device_secret_hex: Some(identity.secret_hex),
        skill_ids,
    };
    store.save(&rec).context("store paired box")?;
    Ok(rec)
}

/// This install's id, sent as `device_info.install_id` when it pairs.
///
/// The server retires an earlier device row with the same install id when
/// this one pairs again (`virtues-core`'s `api::pair::retire_earlier_rows`),
/// so forgetting a server and pairing again leaves one device in its list,
/// not two with the old key still allowed. A new key is minted on every
/// pairing, so the key cannot serve as this id.
///
/// Kept in `dir/install-id`, which forgetting a server does not delete. Made
/// on first use. `None` when the file can be neither read nor written: the
/// pairing then goes ahead without one, as an older app's does.
pub fn install_id(dir: &std::path::Path) -> Option<String> {
    let path = dir.join("install-id");
    if let Ok(s) = std::fs::read_to_string(&path) {
        let s = s.trim();
        if s.len() == 32 && s.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(s.to_string());
        }
    }
    let mut bytes = [0u8; 16];
    {
        use rand::RngCore;
        rand::rng().fill_bytes(&mut bytes);
    }
    let id = hex::encode(bytes);
    if let Err(e) = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&path, &id)) {
        tracing::warn!(error = %e, "could not keep this install's id; pairing without one");
        return None;
    }
    Some(id)
}

/// Consume a pair token against `origin` (e.g. `http://10.0.0.5:8000`).
///
/// Generates this device's iroh seed, submits its EndpointId, persists the
/// resulting [`PairedBox`] via `store`, refreshes reach if the box handed back
/// none, and returns the stored record. `kind` is the device kind string
/// (`"desktop_app"` / `"mobile_app"`); `device_info` is caller-supplied metadata.
///
/// `expected_server_id` is the server id a scanned QR carried. With one, a
/// reply that names any other id, or none, is refused and nothing is stored
/// (see the module docs). `None` for a typed code.
///
/// When the server can't be reached at `origin` and `expected_server_id` is
/// given, the pairing goes through the relay instead ([`consume_over_relay`]).
pub async fn consume(
    store: &dyn BoxStore,
    origin: &str,
    token: &str,
    kind: &str,
    device_info: serde_json::Value,
    expected_server_id: Option<&str>,
) -> Result<PairedBox> {
    consume_via(store, origin, token, kind, device_info, expected_server_id, &RelayRoute::default()).await
}

/// How a pairing reaches a server through the relay: which relay, and the
/// iroh port to try at the QR's address first. [`consume`] uses the defaults;
/// tests point it at an in-process server.
struct RelayRoute {
    relay_url: Option<virtues_iroh::RelayUrl>,
    iroh_port: u16,
}

impl Default for RelayRoute {
    fn default() -> Self {
        Self {
            relay_url: virtues_iroh::DEFAULT_RELAY_URL.parse().ok(),
            iroh_port: virtues_iroh::DEFAULT_IROH_PORT,
        }
    }
}

/// The whole limit on the direct attempt, and its connect limit without a
/// relay to fall back to.
const DIRECT_TIMEOUT: Duration = Duration::from_secs(15);

/// The direct attempt's connect limit when the relay comes next.
const DIRECT_CONNECT_WITH_RELAY: Duration = Duration::from_secs(5);

/// The limit on the whole relay attempt: finding the server, the request and
/// the reply. A server homed on the relay answered in under a second when
/// this was measured; the rest is room for a slow phone network. With the
/// direct attempt before it, a server that is off is reported in about 15 s.
const RELAY_TIMEOUT: Duration = Duration::from_secs(10);

/// What a failed relay attempt says when the server never answered. The app
/// matches on it to word the failure (`setup/pairing.ts`, `connect.html`).
pub const RELAY_UNREACHABLE: &str = "couldn't reach the server through the relay";

/// What a failed relay attempt says when the server answered but has no
/// `virtues/pair/1`: it is older than pairing through the relay. The app
/// matches on it too.
pub const RELAY_UNSUPPORTED: &str = "the server doesn't take pairing through the relay";

/// Why the direct attempt failed: the server was never reached, or it
/// answered with a refusal that the relay would only repeat.
enum Direct {
    Unreachable(anyhow::Error),
    Answered(anyhow::Error),
}

/// `POST /api/pair/consume` to the server's address.
async fn consume_direct(client: &reqwest::Client, origin: &str, body: &ConsumeRequest) -> Result<ConsumeResponse, Direct> {
    let url = format!("{origin}/api/pair/consume");
    let unreachable = |e: &reqwest::Error| e.is_connect() || e.is_timeout();
    // Retry ONCE on a transport error (lost response). Idempotent enough: a
    // second consume of an already-consumed token just fails and the user
    // re-pairs with a fresh code. A connection that never opened is not
    // retried, since the relay is the better second try.
    let resp = match client.post(&url).json(body).send().await {
        Ok(r) => r,
        Err(e) if e.is_connect() => {
            return Err(Direct::Unreachable(anyhow!(e).context(format!("POST {url}"))));
        }
        Err(_) => match client.post(&url).json(body).send().await {
            Ok(r) => r,
            Err(e) => {
                let gone = unreachable(&e);
                let e = anyhow!(e).context(format!("POST {url}"));
                return Err(if gone { Direct::Unreachable(e) } else { Direct::Answered(e) });
            }
        },
    };

    let status = resp.status();
    // A Virtues server answers this route in JSON, refusals included.
    // Anything else at the address (a captive portal, another device on a
    // shared network) is not the server, so the relay still gets its try.
    let json = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.trim_start().to_ascii_lowercase().starts_with("application/json"));
    if !json {
        return Err(Direct::Unreachable(anyhow!(
            "pair failed: {status} — {url} answered, but not as a Virtues server"
        )));
    }
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        return Err(Direct::Answered(anyhow!("pair failed: {status} — {text}")));
    }
    resp.json()
        .await
        .context("decode /api/pair/consume response")
        .map_err(Direct::Answered)
}

/// `POST /api/pair/consume` to the server through the relay, on
/// `virtues/pair/1` (`virtues_iroh::serve_with_pairing`).
///
/// The server is dialed by the id the QR carried, and the dial is made with
/// `seed`, the key this device is about to pair as: the server refuses a
/// request that enrolls any key other than the one that connected. The QR's
/// address goes along as a direct path for iroh to try.
async fn consume_over_relay(
    seed: &[u8; 32],
    body: &ConsumeRequest,
    server_id: &str,
    origin: &str,
    route: &RelayRoute,
) -> Result<ConsumeResponse> {
    let server: virtues_iroh::EndpointId = server_id
        .trim()
        .to_ascii_lowercase()
        .parse()
        .map_err(|_| anyhow!("the scanned server id is not a server key"))?;
    let mut addr = virtues_iroh::EndpointAddr::new(server);
    if let Some(relay) = &route.relay_url {
        addr = addr.with_relay_url(relay.clone());
    }
    if let Some(ip) = Url::parse(origin).ok().and_then(|u| match u.host() {
        Some(url::Host::Ipv4(v4)) => Some(std::net::IpAddr::V4(v4)),
        Some(url::Host::Ipv6(v6)) => Some(std::net::IpAddr::V6(v6)),
        _ => None,
    }) {
        addr = addr.with_ip_addr(std::net::SocketAddr::new(ip, route.iroh_port));
    }

    let json = serde_json::to_vec(body).context("encode consume body")?;
    let endpoint = virtues_iroh::build_endpoint(virtues_iroh::SecretKey::from_bytes(seed), route.relay_url.clone(), None)
        .await
        .context("start this device's iroh endpoint")?;
    let refused = probe_pair_protocol(addr.clone(), route.relay_url.clone());
    let result = tokio::select! {
        r = tokio::time::timeout(RELAY_TIMEOUT, exchange_over_relay(&endpoint, addr, &json)) => r,
        Ok(why) = refused => Ok(Err(anyhow!("{RELAY_UNSUPPORTED} ({why})"))),
    };
    // Closing waits for the endpoint's connections to wind down, about 3 s
    // after a dial that found nobody. The answer is already in hand, so the
    // close runs on its own instead of holding the person's screen.
    tokio::spawn(async move { endpoint.close().await });
    let (status, text) = match result {
        Ok(r) => r?,
        Err(_) => bail!("{RELAY_UNREACHABLE} (no answer in {}s)", RELAY_TIMEOUT.as_secs()),
    };
    if !(200..300).contains(&status) {
        bail!("pair failed: {status} — {text}");
    }
    serde_json::from_str(&text).context("decode /api/pair/consume response")
}

/// Ask, over a classical handshake, whether the server serves
/// `virtues/pair/1` at all. Resolves with the refusal if it does not; if it
/// does, or the probe learns nothing, the sender is dropped and the real
/// dial decides alone.
///
/// The real dial is hybrid post-quantum, and its two-packet ClientHello meets
/// a noq-proto 1.6.0 bug: a server that lacks the protocol never says so, and
/// the dial only times out (`virtues-iroh/tests/pq_handshake.rs`). An X25519
/// ClientHello fits one packet and is refused at once. The probe dials under
/// a fresh random key and sends nothing, so it carries neither the pair code
/// nor the key this device pairs as.
fn probe_pair_protocol(
    addr: virtues_iroh::EndpointAddr,
    relay_url: Option<virtues_iroh::RelayUrl>,
) -> tokio::sync::oneshot::Receiver<String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let Ok(probe) = virtues_iroh::build_classical_probe(relay_url).await else { return };
        let dial = tokio::time::timeout(RELAY_TIMEOUT, probe.connect(addr, virtues_iroh::PAIR_ALPN)).await;
        match dial {
            Ok(Ok(conn)) => conn.close(0u32.into(), b"probe"),
            Ok(Err(e)) if is_refusal(&e.to_string()) => {
                let _ = tx.send(e.to_string());
            }
            _ => {}
        }
        probe.close().await;
    });
    rx
}

/// One request and its reply on a `virtues/pair/1` connection.
async fn exchange_over_relay(
    endpoint: &virtues_iroh::Endpoint,
    addr: virtues_iroh::EndpointAddr,
    json: &[u8],
) -> Result<(u16, String)> {
    let conn = endpoint
        .connect(addr, virtues_iroh::PAIR_ALPN)
        .await
        .map_err(|e| refused_or_unreachable(&e.to_string()))?;
    let (mut send, mut recv) = conn.open_bi().await.map_err(|e| refused_or_unreachable(&e.to_string()))?;
    let mut raw = format!(
        "POST /api/pair/consume HTTP/1.1\r\nHost: virtues\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        json.len()
    )
    .into_bytes();
    raw.extend_from_slice(json);
    // The send half stays open until the reply is in: on a bi-stream a FIN
    // reads to the server's hyper as the peer leaving, and it aborts before
    // answering (`virtues_iroh::VirtuesIrohClient::request`).
    send.write_all(&raw).await.map_err(|e| anyhow!("{RELAY_UNREACHABLE}: {e}"))?;
    let resp = recv
        .read_to_end(64 * 1024)
        .await
        .map_err(|e| refused_or_unreachable(&e.to_string()))?;
    let _ = send.finish();
    conn.close(0u32.into(), b"done");
    crate::http::split_response(&resp)
}

/// A relay failure in the words the app matches on. A server without
/// `virtues/pair/1` fails the handshake for want of a shared protocol.
/// Whether a handshake error is the server saying it lacks the protocol.
fn is_refusal(e: &str) -> bool {
    e.contains("no application protocol") || e.contains("peer doesn't support any known protocol")
}

fn refused_or_unreachable(e: &str) -> anyhow::Error {
    if is_refusal(e) {
        anyhow!("{RELAY_UNSUPPORTED} ({e})")
    } else {
        anyhow!("{RELAY_UNREACHABLE}: {e}")
    }
}

async fn consume_via(
    store: &dyn BoxStore,
    origin: &str,
    token: &str,
    kind: &str,
    device_info: serde_json::Value,
    expected_server_id: Option<&str>,
    route: &RelayRoute,
) -> Result<PairedBox> {
    let origin = origin.trim_end_matches('/').to_string();
    let token: String = token.chars().filter(|c| !c.is_whitespace()).collect();

    // Generate this device's iroh identity. EndpointId → box (allowlisted); the
    // secret is persisted so the reach layer can build its endpoint.
    let mut seed = [0u8; 32];
    {
        use rand::RngCore;
        rand::rng().fill_bytes(&mut seed);
    }
    let device_secret_hex = hex::encode(seed);
    let device_node_id = virtues_iroh::SecretKey::from_bytes(&seed).public().to_string();

    let body = ConsumeRequest {
        token,
        kind: kind.to_string(),
        device_info,
        device_node_id,
    };

    // With a server id to dial, the direct attempt gets a short connect limit,
    // because the relay is the next thing to try.
    let connect_limit = if expected_server_id.is_some() { DIRECT_CONNECT_WITH_RELAY } else { DIRECT_TIMEOUT };
    let client = reqwest::Client::builder()
        .timeout(DIRECT_TIMEOUT)
        .connect_timeout(connect_limit)
        .build()?;

    let mut parsed = match consume_direct(&client, &origin, &body).await {
        Ok(parsed) => parsed,
        // The server could not be reached at its address, and the QR named
        // it: dial it by that id through the relay, as the key it will pair.
        Err(Direct::Unreachable(direct)) => match expected_server_id {
            Some(id) => consume_over_relay(&seed, &body, id, &origin, route)
                .await
                .map_err(|relay| anyhow!("pair failed: {relay:#} (direct: {direct:#})"))?,
            None => return Err(direct),
        },
        Err(Direct::Answered(e)) => return Err(e),
    };

    if let Some(expected) = expected_server_id {
        check_pinned(expected, parsed.box_node_id.as_deref(), &origin)?;
    }

    let skill_ids = std::mem::take(&mut parsed.skill_ids);
    let rec = PairedBox {
        box_url: origin,
        device_id: parsed.device_id,
        box_node_id: parsed.box_node_id.filter(|s| !s.is_empty()),
        relay_url: parsed.relay_url.filter(|s| !s.is_empty()),
        box_direct_addrs: parsed.box_direct_addrs,
        device_secret_hex: Some(device_secret_hex),
        skill_ids,
    };
    store.save(&rec).context("store paired box")?;

    // If the box handed us no reach at all (its endpoint wasn't up yet at
    // consume time), pick it up now so we're not stuck until the next launch.
    // Having direct addrs is enough for same-network use.
    if rec.box_node_id.is_none() || (rec.relay_url.is_none() && rec.box_direct_addrs.is_empty()) {
        // Best-effort: the pairing is stored, and a refresh that fails or is
        // refused leaves it as it is.
        let _ = refresh_reach(store).await;
        if let Ok(Some(refreshed)) = store.load() {
            return Ok(refreshed);
        }
    }
    Ok(rec)
}

/// The message a refused pin carries. The app matches on
/// "isn't the server whose code you scanned" to word it for the person
/// (`setup/pairing.ts`, `connect.html`).
pub const NOT_THE_SCANNED_SERVER: &str = "isn't the server whose code you scanned";

/// Refuse a consume reply whose server id is not the one the QR carried.
fn check_pinned(expected: &str, answered: Option<&str>, origin: &str) -> Result<()> {
    match answered {
        Some(id) if same_server(expected, id) => Ok(()),
        Some(_) => bail!("pair refused: the server at {origin} {NOT_THE_SCANNED_SERVER} (it answered with a different server id)"),
        None => bail!("pair refused: the server at {origin} {NOT_THE_SCANNED_SERVER} (it sent no server id)"),
    }
}

/// Whether two server ids name the same key. Ids are lowercase hex; a QR
/// read by a camera or a person may change the case.
pub fn same_server(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim());
    !a.is_empty() && a.eq_ignore_ascii_case(b)
}

/// The alphabet [`server_fingerprint`] writes in: Crockford's base32, which
/// leaves out I, L, O and U so nothing reads as another character.
const FINGERPRINT_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// A short fingerprint of a server id, for a person to compare by eye:
/// three groups of four characters, like `7KQM 2XFD 9HTR`.
///
/// `virtues pair` prints it beside the code, and the app shows it after
/// pairing by a typed code, so the person can tell that the server the app
/// reached is the one in front of them. It is the first 60 bits of the
/// server's public key. The key is random, so making another key whose
/// fingerprint matches takes about 2^60 tries.
///
/// `None` for anything that is not a 32-byte hex key.
pub fn server_fingerprint(server_id: &str) -> Option<String> {
    let bytes = hex::decode(server_id.trim()).ok()?;
    if bytes.len() != 32 {
        return None;
    }
    // 60 bits, five at a time, from the top of the first eight bytes.
    let top = u64::from_be_bytes(bytes[..8].try_into().ok()?);
    let chars: Vec<char> = (0..12)
        .map(|i| FINGERPRINT_ALPHABET[((top >> (59 - 5 * i)) & 0x1f) as usize] as char)
        .collect();
    Some(
        chars
            .chunks(4)
            .map(|c| c.iter().collect::<String>())
            .collect::<Vec<_>>()
            .join(" "),
    )
}

#[derive(serde::Deserialize)]
struct SelfReach {
    #[serde(default)]
    box_node_id: Option<String>,
    #[serde(default)]
    relay_url: Option<String>,
    #[serde(default)]
    box_direct_addrs: Vec<String>,
}

/// Refresh the box's iroh reach ticket from `GET /api/devices/self/reach`.
///
/// Devices freeze the ticket at pair time; if the box had no relay reach then,
/// or the relay URL later changed, this picks up the current one. Best-effort +
/// idempotent: a no-op if we already have a full ticket, aren't paired, or the
/// box still isn't relay-ready.
///
/// The request is anonymous plain HTTP, so whatever answers at `box_url` can
/// say anything. A stored server id is therefore never replaced: a reply that
/// names another one changes nothing. Only a pairing that stored no id (its
/// server had no endpoint yet at pair time) takes one from here.
pub async fn refresh_reach(store: &dyn BoxStore) -> Result<()> {
    let Some(mut rec) = store.load()? else {
        return Ok(());
    };
    if rec.box_node_id.is_some() && rec.relay_url.is_some() {
        return Ok(());
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let url = format!("{}/api/devices/self/reach", rec.box_url.trim_end_matches('/'));
    // Anonymous: the reach ticket is the box's public address. No credential
    // needed to bootstrap the first iroh dial.
    let resp = match client.get(&url).send().await {
        Ok(r) if r.status().is_success() => r,
        _ => return Ok(()), // box unreachable or not relay-ready yet
    };
    let reach: SelfReach = match resp.json().await {
        Ok(v) => v,
        Err(_) => return Ok(()),
    };
    let node = reach.box_node_id.filter(|s| !s.is_empty());
    let relay = reach.relay_url.filter(|s| !s.is_empty());
    let direct = reach.box_direct_addrs;
    if let (Some(stored), Some(answered)) = (rec.box_node_id.as_deref(), node.as_deref()) {
        if !same_server(stored, answered) {
            tracing::warn!("reach refresh: the server at the paired address answered with another server id; kept the stored one");
            return Ok(());
        }
    }
    // Enough to reach the box if we have its node id AND at least one path.
    if node.is_some() && (relay.is_some() || !direct.is_empty()) {
        rec.box_node_id = node;
        rec.relay_url = relay;
        rec.box_direct_addrs = direct;
        store.save(&rec).context("persist refreshed reach ticket")?;
        tracing::info!("refreshed iroh reach from the box");
    }
    Ok(())
}

/// Extract `(origin, token)` from a pair URL like
/// `http://10.0.0.5:8000/pair#t=<token>`. The token lives in the fragment so
/// browser-side JS can read it without ever sending it to a referer.
pub fn parse_pair_url(s: &str) -> Result<(String, String)> {
    let u = Url::parse(s).context("invalid pair URL")?;

    let origin = match (u.scheme(), u.host_str(), u.port_or_known_default()) {
        ("http" | "https", Some(host), Some(port)) => format!("{}://{host}:{port}", u.scheme()),
        _ => bail!("pair URL must be http(s)://host[:port]/pair#t=..."),
    };

    let frag = u
        .fragment()
        .ok_or_else(|| anyhow!("pair URL has no fragment — token must be in `#t=<token>`"))?;
    let params: HashMap<_, _> = frag
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .collect();
    let token = params
        .get("t")
        .ok_or_else(|| anyhow!("pair URL fragment has no `t=` token"))?
        .to_string();
    if token.is_empty() {
        bail!("pair URL token is empty");
    }

    Ok((origin, token))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_enroll_reply_without_a_way_to_the_server_is_refused() {
        let node = "ab".repeat(32);
        let ok = |j: serde_json::Value| parse_enroll_reply(&j.to_string()).map(|_| ());
        let relay = serde_json::json!({ "device_id": "dev_1", "box_node_id": node, "relay_url": "https://relay.example.com" });
        assert!(ok(relay).is_ok());
        let direct = serde_json::json!({ "device_id": "dev_1", "box_node_id": node, "box_direct_addrs": ["192.168.1.50:51820"] });
        assert!(ok(direct).is_ok());

        let no_node = serde_json::json!({ "device_id": "dev_1", "box_node_id": null, "relay_url": "https://relay.example.com" });
        assert!(ok(no_node).unwrap_err().to_string().contains("isn't ready"));
        let no_path = serde_json::json!({ "device_id": "dev_1", "box_node_id": node, "relay_url": "", "box_direct_addrs": [] });
        assert!(ok(no_path).unwrap_err().to_string().contains("isn't ready"));
        let no_device = serde_json::json!({ "box_node_id": node, "relay_url": "https://relay.example.com" });
        assert!(ok(no_device).unwrap_err().to_string().contains("didn't add"));
        // A misread body gets a sentence, never the parser's own words.
        let garbled = parse_enroll_reply("64\r\n{}").map(|_| ()).unwrap_err().to_string();
        assert!(!garbled.contains("trailing"), "{garbled}");
    }

    #[test]
    fn parses_localhost_url() {
        let (origin, token) = parse_pair_url("http://localhost:8000/pair#t=abc123&ep=foo").unwrap();
        assert_eq!(origin, "http://localhost:8000");
        assert_eq!(token, "abc123");
    }

    #[test]
    fn parses_ip_literal_url() {
        let (origin, token) = parse_pair_url("http://10.0.0.5:8000/pair#t=xyz").unwrap();
        assert_eq!(origin, "http://10.0.0.5:8000");
        assert_eq!(token, "xyz");
    }

    #[test]
    fn requires_fragment() {
        assert!(parse_pair_url("http://localhost:8000/pair").is_err());
    }

    #[test]
    fn requires_token_param() {
        assert!(parse_pair_url("http://localhost:8000/pair#ep=foo").is_err());
    }

    #[test]
    fn rejects_empty_token() {
        assert!(parse_pair_url("http://localhost:8000/pair#t=").is_err());
    }

    #[test]
    fn handles_https() {
        let (origin, _) = parse_pair_url("https://example.com/pair#t=abc").unwrap();
        assert_eq!(origin, "https://example.com:443");
    }

    #[test]
    fn an_install_keeps_its_id() {
        let dir = std::env::temp_dir().join(format!("virtues-install-id-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let first = install_id(&dir).expect("made");
        assert_eq!(first.len(), 32);
        assert_eq!(install_id(&dir).as_deref(), Some(first.as_str()), "the same id on the next pairing");
        std::fs::write(dir.join("install-id"), "not an id").unwrap();
        assert_ne!(install_id(&dir).as_deref(), Some("not an id"), "a damaged file is replaced");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_fingerprint_is_three_groups_of_four() {
        let id = "00".repeat(32);
        assert_eq!(server_fingerprint(&id).as_deref(), Some("0000 0000 0000"));
        let id = format!("ff{}", "00".repeat(31));
        // The top five bits are all ones: Z, then the next three ones and two zeros.
        assert_eq!(server_fingerprint(&id).as_deref(), Some("ZW00 0000 0000"));
        let fp = server_fingerprint(&"ab".repeat(32)).unwrap();
        assert_eq!(fp.len(), 14);
        assert!(fp.chars().all(|c| c == ' ' || FINGERPRINT_ALPHABET.contains(&(c as u8))), "{fp}");
        // The case of the hex does not change it.
        assert_eq!(server_fingerprint(&"AB".repeat(32)).unwrap(), fp);
    }

    #[test]
    fn only_a_32_byte_hex_key_has_a_fingerprint() {
        assert_eq!(server_fingerprint(""), None);
        assert_eq!(server_fingerprint("abc"), None);
        assert_eq!(server_fingerprint(&"ab".repeat(31)), None);
        assert_eq!(server_fingerprint(&"zz".repeat(32)), None);
    }

    /// A store that keeps the record in memory.
    #[derive(Default)]
    struct Memory(std::sync::Mutex<Option<PairedBox>>);
    impl BoxStore for Memory {
        fn load(&self) -> Result<Option<PairedBox>> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn save(&self, rec: &PairedBox) -> Result<()> {
            *self.0.lock().unwrap() = Some(rec.clone());
            Ok(())
        }
        fn delete(&self) -> Result<()> {
            *self.0.lock().unwrap() = None;
            Ok(())
        }
    }

    /// A server on loopback that answers every consume with `box_node_id`,
    /// and reports each request's first line and Authorization header.
    async fn fake_server(box_node_id: String) -> (String, tokio::sync::mpsc::UnboundedReceiver<(String, bool)>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let line = req.lines().next().unwrap_or("").to_string();
                let authorized = req.lines().any(|l| l.to_ascii_lowercase().starts_with("authorization:"));
                let _ = tx.send((line, authorized));
                let body = serde_json::json!({
                    "device_id": "dev_1",
                    "redirect": "/",
                    "box_node_id": box_node_id,
                    "relay_url": "https://relay.example.com",
                    "box_direct_addrs": ["192.168.1.20:7778"],
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        (format!("127.0.0.1:{}", addr.port()), rx)
    }

    #[tokio::test]
    async fn a_page_that_is_not_a_virtues_server_counts_as_unreachable() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = vec![0u8; 8192];
                let _ = sock.read(&mut buf).await;
                let body = "<html>Sign in to the Wi-Fi</html>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        let client = reqwest::Client::new();
        let body = ConsumeRequest {
            token: "123456".into(),
            kind: "mobile_app".into(),
            device_info: serde_json::json!({}),
            device_node_id: "ab".repeat(32),
        };
        match consume_direct(&client, &format!("http://{addr}"), &body).await {
            Err(Direct::Unreachable(e)) => assert!(e.to_string().contains("not as a Virtues server"), "{e}"),
            Err(Direct::Answered(e)) => panic!("read as the server's answer: {e:#}"),
            Ok(_) => panic!("a web page paired"),
        }
    }

    #[tokio::test]
    async fn a_scanned_pin_stores_only_the_server_it_names() {
        let real = "ab".repeat(32);
        let (host, _) = fake_server(real.clone()).await;
        let store = Memory::default();
        let rec = consume(&store, &format!("http://{host}"), "123 456", "mobile_app", serde_json::json!({}), Some(&real))
            .await
            .expect("the pinned server pairs");
        assert_eq!(rec.box_node_id.as_deref(), Some(real.as_str()));

        let store = Memory::default();
        let err = consume(&store, &format!("http://{host}"), "123456", "mobile_app", serde_json::json!({}), Some(&"cd".repeat(32)))
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains(NOT_THE_SCANNED_SERVER), "{err}");
        assert!(store.load().unwrap().is_none(), "nothing is stored for another server");
    }

    /// An app from before the pin reads the QR's address, id and all, as its
    /// origin. Its consume must still reach the pair route.
    #[tokio::test]
    async fn an_old_app_with_the_id_in_its_address_still_pairs() {
        let (host, mut seen) = fake_server("ab".repeat(32)).await;
        let store = Memory::default();
        consume(&store, &format!("http://{}@{host}", "ab".repeat(32)), "123456", "mobile_app", serde_json::json!({}), None)
            .await
            .expect("pairs");
        let (line, _authorized) = seen.recv().await.unwrap();
        assert!(line.starts_with("POST /api/pair/consume "), "{line}");
    }

    /// An in-process server with no relay: `virtues/pair/1` (unless `old`)
    /// answering consume with its own id, after checking the enrolled key is
    /// the connecting key as the real server does. Returns the server's id,
    /// its iroh port, and the endpoint, which the test keeps alive.
    async fn iroh_server(old: bool) -> (String, u16, virtues_iroh::Endpoint) {
        use axum::{extract::Extension, routing::post, Json, Router};
        let ep = virtues_iroh::build_endpoint(virtues_iroh::SecretKey::from_bytes(&[if old { 8u8 } else { 9u8 }; 32]), None, None)
            .await
            .unwrap();
        let id = ep.id().to_string();
        let port = ep.bound_sockets().iter().find(|s| s.is_ipv4()).map(|s| s.port()).unwrap();
        let reply_id = id.clone();
        let pairing = Router::new().route(
            "/api/pair/consume",
            post(move |Extension(virtues_iroh::PairingPeer(peer)): Extension<virtues_iroh::PairingPeer>,
                       Json(body): Json<serde_json::Value>| {
                let reply_id = reply_id.clone();
                async move {
                    if body["device_node_id"].as_str() != Some(peer.to_string().as_str()) {
                        return (axum::http::StatusCode::BAD_REQUEST, Json(serde_json::json!({"error": "device_key_mismatch"})));
                    }
                    (axum::http::StatusCode::OK, Json(serde_json::json!({
                        "device_id": "dev_1",
                        "box_node_id": reply_id,
                        "box_direct_addrs": ["192.168.1.20:51820"],
                    })))
                }
            }),
        );
        let allow: std::sync::Arc<dyn virtues_iroh::AllowPolicy> = std::sync::Arc::new(virtues_iroh::StaticAllow::new([]));
        let router = virtues_iroh::serve_with_pairing(ep.clone(), Router::new(), allow, (!old).then_some(pairing));
        std::mem::forget(router);
        (id, port, ep)
    }

    /// Nothing listens here, so a direct attempt fails to connect at once.
    const NOBODY: &str = "http://127.0.0.1:1";

    /// A server the phone can't reach at its address is paired with through
    /// the relay, dialed by the scanned id, as the key the phone stores.
    #[tokio::test]
    async fn an_unreachable_server_is_paired_through_the_relay() {
        let (id, port, _ep) = iroh_server(false).await;
        let store = Memory::default();
        let route = RelayRoute { relay_url: None, iroh_port: port };
        let origin = NOBODY.to_string();
        let rec = consume_via(&store, &origin, "123 456", "mobile_app", serde_json::json!({}), Some(&id), &route)
            .await
            .expect("pairs through the relay");
        assert_eq!(rec.box_node_id.as_deref(), Some(id.as_str()));
        assert_eq!(rec.box_url, origin, "the address stays the QR's");
        let stored = store.load().unwrap().expect("stored");
        assert!(stored.device_secret_hex.is_some());
    }

    /// A server too old for `virtues/pair/1` says so, in words the app
    /// matches on, along with why the direct attempt failed.
    #[tokio::test]
    async fn an_old_server_says_it_takes_no_relay_pairing() {
        let (id, port, _ep) = iroh_server(true).await;
        let route = RelayRoute { relay_url: None, iroh_port: port };
        let err = consume_via(&Memory::default(), NOBODY, "123456", "mobile_app", serde_json::json!({}), Some(&id), &route)
            .await
            .unwrap_err();
        let err = format!("{err:#}");
        assert!(err.contains(RELAY_UNSUPPORTED), "{err}");
        assert!(err.contains("direct:"), "{err}");
    }

    /// A typed code carries no server id, so it stays direct only.
    #[tokio::test]
    async fn a_typed_code_never_tries_the_relay() {
        let err = consume_via(&Memory::default(), NOBODY, "123456", "mobile_app", serde_json::json!({}), None, &RelayRoute::default())
            .await
            .unwrap_err();
        let err = format!("{err:#}");
        assert!(!err.contains(RELAY_UNREACHABLE) && !err.contains(RELAY_UNSUPPORTED), "{err}");
    }

    #[test]
    fn a_pin_refuses_any_other_server() {
        let id = "ab".repeat(32);
        assert!(check_pinned(&id, Some(&id), "http://10.0.0.5:8000").is_ok());
        assert!(check_pinned(&id.to_uppercase(), Some(&id), "http://10.0.0.5:8000").is_ok());
        let other = check_pinned(&id, Some(&"cd".repeat(32)), "http://10.0.0.5:8000").unwrap_err().to_string();
        assert!(other.contains(NOT_THE_SCANNED_SERVER), "{other}");
        let none = check_pinned(&id, None, "http://10.0.0.5:8000").unwrap_err().to_string();
        assert!(none.contains(NOT_THE_SCANNED_SERVER), "{none}");
        assert!(!same_server("", ""), "an empty id names no server");
    }
}
