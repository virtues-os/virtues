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
struct ConsumeResponse {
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
    /// The same map under its name before the rename to skills, which is all
    /// a server from before release A sends. Two fields, not an alias: a
    /// server that sends both would make an alias a duplicate field.
    #[serde(default, rename = "applet_ids")]
    former_ids: std::collections::HashMap<String, String>,
}

impl ConsumeResponse {
    /// The device's skill ids, from whichever key the server sent.
    fn ids(&mut self) -> std::collections::HashMap<String, String> {
        if self.skill_ids.is_empty() {
            std::mem::take(&mut self.former_ids)
        } else {
            std::mem::take(&mut self.skill_ids)
        }
    }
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

/// Complete a pairing whose consume exchange another device carried (a
/// paired laptop's QR handoff, `handoff.rs`). Parses the box's response and
/// persists the same [`PairedBox`] the HTTP path stores.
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
    let mut parsed: ConsumeResponse =
        serde_json::from_str(response_json).context("decode BLE-relayed consume response")?;
    let box_url = parsed
        .box_direct_addrs
        .iter()
        .filter_map(|a| a.parse::<std::net::SocketAddr>().ok())
        .find(|a| a.is_ipv4())
        .map(|a| format!("http://{}:8000", a.ip()))
        .unwrap_or_else(|| "http://virtues.local:8000".to_string());
    let skill_ids = parsed.ids();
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
pub async fn consume(
    store: &dyn BoxStore,
    origin: &str,
    token: &str,
    kind: &str,
    device_info: serde_json::Value,
    expected_server_id: Option<&str>,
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

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()?;

    let url = format!("{origin}/api/pair/consume");
    // Retry ONCE on a transport error (lost response). Idempotent enough: a
    // second consume of an already-consumed token just fails and the user
    // re-pairs with a fresh code.
    let resp = match client.post(&url).json(&body).send().await {
        Ok(r) => r,
        Err(_) => client
            .post(&url)
            .json(&body)
            .send()
            .await
            .with_context(|| format!("POST {url}"))?,
    };

    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        bail!("pair failed: {status} — {text}");
    }

    let mut parsed: ConsumeResponse = resp
        .json()
        .await
        .context("decode /api/pair/consume response")?;

    if let Some(expected) = expected_server_id {
        check_pinned(expected, parsed.box_node_id.as_deref(), &origin)?;
    }

    let skill_ids = parsed.ids();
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

#[cfg(test)]
mod skill_ids_tests {
    use super::*;

    /// A server from release A on sends both keys; one from before sends only
    /// `applet_ids`. Either way the device keeps the map.
    #[test]
    fn the_reply_gives_skill_ids_or_falls_back_to_skill_ids() {
        let both = r#"{"device_id": "dev_1", "skill_ids": {"ios_ingest": "ios-ingest.dev_1"}, "applet_ids": {"ios_ingest": "ios-ingest.dev_1"}}"#;
        let mut r: ConsumeResponse = serde_json::from_str(both).unwrap();
        assert_eq!(r.ids().get("ios_ingest").map(String::as_str), Some("ios-ingest.dev_1"));
        let before = r#"{"device_id": "dev_1", "applet_ids": {"ios_ingest": "applet_ios_ingest_dev_1"}}"#;
        let mut r: ConsumeResponse = serde_json::from_str(before).unwrap();
        assert_eq!(r.ids().get("ios_ingest").map(String::as_str), Some("applet_ios_ingest_dev_1"));
    }
}
