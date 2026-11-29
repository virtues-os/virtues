//! LAN discovery by subnet scan — the mDNS-free path.
//!
//! mDNS/Bonjour is unreliable on iOS (deprecated NetServiceBrowser + local-network
//! permission timing) and some APs filter multicast entirely. So instead of
//! trusting multicast, we probe every host on our private /24 for the box's
//! pairing endpoint. A Virtues box answers `POST /api/pair/consume` with a
//! 4xx *validation* error (400/401/422); a random `:8000` server 404s or refuses.
//! Empty body → no side effects.
//!
//! This machine's own server is asked at `127.0.0.1:8000`. Its LAN addresses
//! are skipped in the sweep, so a server installed on this Mac would never be
//! found otherwise.
//!
//! A hit is a candidate, not a proof. Anything on the network can answer the
//! probe and name itself anything, so the name is shown as a label only, and
//! trust comes from pairing: the id a scanned QR pins, or the fingerprint a
//! typed code shows (`pair`'s module docs).

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tokio::sync::Semaphore;

/// A box found on the LAN. `origin` is an IP URL (no DNS needed to reach it).
#[derive(Debug, Clone, Serialize)]
pub struct DiscoveredBox {
  /// Label from `/api/box/identity` ("Virtues 4812"); a generic
  /// "Virtues box" when that endpoint is absent (pre-codename builds) or
  /// answers with something that is not a short label ([`label_from`]).
  pub name: String,
  pub origin: String,
  /// Whether a device has already paired. `None` when unknowable (old box).
  /// The chips render "ready to set up" vs "already set up" off this — the
  /// distinction that matters when two boxes share a LAN.
  pub claimed: Option<bool>,
}

/// The box port. Matches the Avahi advertisement + desktop reach.
const BOX_PORT: u16 = 8000;
/// Per-host probe timeout — short so an unresponsive host doesn't stall the sweep.
const PROBE_MS: u64 = 600;
/// Probe most of a /24 at once so the sweep finishes in ~1-2s (dominated by the
/// timeout of non-responsive hosts, not their count).
const CONCURRENCY: usize = 256;

/// The device's private IPv4s, as strings — for a UI diagnostic line so we can
/// tell "no LAN IP (Local Network permission off / no Wi-Fi)" apart from
/// "scanned but found nothing".
pub fn local_private_ipv4s() -> Vec<String> {
  private_ipv4s().iter().map(|i| i.to_string()).collect()
}

fn private_ipv4s() -> Vec<Ipv4Addr> {
  local_ip_address::list_afinet_netifas()
    .map(|list| {
      list
        .into_iter()
        .filter_map(|(_, ip)| match ip {
          IpAddr::V4(v4) if v4.is_private() && !v4.is_loopback() => Some(v4),
          _ => None,
        })
        .collect()
    })
    .unwrap_or_default()
}

/// The label a server's `/api/box/identity` reply gives, or the generic one.
/// The reply comes from whatever answered, so only a short line of printable
/// text is shown.
fn label_from(v: &serde_json::Value) -> String {
  v["label"]
    .as_str()
    .map(str::trim)
    .filter(|l| !l.is_empty() && l.chars().count() <= 40 && !l.chars().any(char::is_control))
    .unwrap_or("Virtues box")
    .to_string()
}

/// Probe one host: `Some` when it answers the pair route the way a Virtues
/// server does.
async fn probe(client: reqwest::Client, ip: IpAddr, port: u16) -> Option<DiscoveredBox> {
  let origin = match ip {
    IpAddr::V4(v4) => format!("http://{v4}:{port}"),
    IpAddr::V6(v6) => format!("http://[{v6}]:{port}"),
  };
  let r = client
    .post(format!("{origin}/api/pair/consume"))
    .json(&serde_json::json!({}))
    .send()
    .await
    .ok()?;
  if !matches!(r.status().as_u16(), 400 | 401 | 422) {
    return None;
  }
  // Ask who it is. Best-effort: a hit stays a hit even if the box predates
  // the identity endpoint.
  let (name, claimed) = match client.get(format!("{origin}/api/box/identity")).send().await {
    Ok(resp) if resp.status().is_success() => match resp.json::<serde_json::Value>().await {
      Ok(v) => (label_from(&v), v["claimed"].as_bool()),
      Err(_) => ("Virtues box".to_string(), None),
    },
    _ => ("Virtues box".to_string(), None),
  };
  Some(DiscoveredBox { name, origin, claimed })
}

/// Scan the device's private /24(s) for Virtues boxes, and this machine's
/// own loopback.
pub async fn scan_subnet() -> Vec<DiscoveredBox> {
  let mut subnets: HashSet<[u8; 3]> = HashSet::new();
  let mut self_addrs: HashSet<Ipv4Addr> = HashSet::new();
  for ip in private_ipv4s() {
    let o = ip.octets();
    subnets.insert([o[0], o[1], o[2]]);
    self_addrs.insert(ip);
  }

  let client = match reqwest::Client::builder()
    .timeout(Duration::from_millis(PROBE_MS))
    .build()
  {
    Ok(c) => c,
    Err(_) => return Vec::new(),
  };
  let sem = Arc::new(Semaphore::new(CONCURRENCY));

  // A server on this machine. Asked even with no LAN address, since it needs
  // none. On a phone nothing listens there, and the probe fails at once.
  let mut targets: Vec<IpAddr> = vec![IpAddr::V4(Ipv4Addr::LOCALHOST)];
  for base in subnets {
    for host in 1u8..=254 {
      let ip = Ipv4Addr::new(base[0], base[1], base[2], host);
      if !self_addrs.contains(&ip) {
        targets.push(IpAddr::V4(ip));
      }
    }
  }

  let tasks: Vec<_> = targets
    .into_iter()
    .map(|ip| {
      let client = client.clone();
      let sem = sem.clone();
      tokio::spawn(async move {
        let _permit = sem.acquire().await.ok()?;
        probe(client, ip, BOX_PORT).await
      })
    })
    .collect();

  let mut out = Vec::new();
  for t in tasks {
    if let Ok(Some(b)) = t.await {
      out.push(b);
    }
  }
  out.sort_by(|a, b| a.origin.cmp(&b.origin));
  out.dedup_by(|a, b| a.origin == b.origin);
  out
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_label_is_a_short_line_or_the_generic_one() {
    assert_eq!(label_from(&serde_json::json!({ "label": "Virtues 4812" })), "Virtues 4812");
    assert_eq!(label_from(&serde_json::json!({ "label": "  " })), "Virtues box");
    assert_eq!(label_from(&serde_json::json!({})), "Virtues box");
    assert_eq!(label_from(&serde_json::json!({ "label": "x".repeat(41) })), "Virtues box");
    assert_eq!(label_from(&serde_json::json!({ "label": "two\nlines" })), "Virtues box");
  }

  /// A server on this machine answers on loopback, which the sweep of the
  /// LAN never visits.
  #[tokio::test]
  async fn a_server_on_this_machine_is_found_on_loopback() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = match tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await {
      Ok(l) => l,
      Err(_) => return, // no loopback in this sandbox
    };
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
      while let Ok((mut s, _)) = listener.accept().await {
        let mut buf = [0u8; 2048];
        let n = s.read(&mut buf).await.unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        let resp = if req.starts_with("POST /api/pair/consume") {
          "HTTP/1.1 422 Unprocessable Entity\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
        } else {
          let body = r#"{"label":"Virtues 4812","claimed":false}"#;
          format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
        };
        let _ = s.write_all(resp.as_bytes()).await;
      }
    });
    let client = reqwest::Client::builder().timeout(Duration::from_secs(2)).build().unwrap();
    let found = probe(client, IpAddr::V4(Ipv4Addr::LOCALHOST), port).await.expect("found on loopback");
    assert_eq!(found.origin, format!("http://127.0.0.1:{port}"));
    assert_eq!(found.name, "Virtues 4812");
    assert_eq!(found.claimed, Some(false));
  }
}
