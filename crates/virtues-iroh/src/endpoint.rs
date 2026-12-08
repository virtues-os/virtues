use anyhow::{Context, Result};
use iroh::endpoint::{presets, BindOpts};
use iroh::{Endpoint, RelayMode, RelayUrl, SecretKey};
use std::net::{Ipv4Addr, Ipv6Addr};

/// ALPN for Virtues HTTP-over-iroh. Version in the string; a wire break bumps it.
pub const VIRTUES_ALPN: &[u8] = b"virtues/http/1";

/// ALPN for pairing over iroh: one HTTP request from a key the box does not
/// know yet, which can reach only the pair code exchange. See
/// [`serve_with_pairing`](crate::serve_with_pairing).
pub const PAIR_ALPN: &[u8] = b"virtues/pair/1";

/// The relay every box homes on unless told otherwise, and the one a phone
/// pairing through the relay dials. A compiled-in default, not a fetched one,
/// because the alternative is the bootstrap problem: a box cannot fetch the
/// address of the thing it needs in order to be reachable, and requiring an
/// account link to learn it is the coupling the open-relay work deleted
/// (agents/record/open-relay.md). Tailscale bakes its DERP list, Syncthing its
/// relay pool, iroh its n0 relays. What it reveals is only "this pubkey is
/// online at this IP": the relay is open-admission, e2e-blind, and reports to
/// no one.
pub const DEFAULT_RELAY_URL: &str = "https://relay.virtues.ch";

/// Default pinned UDP port for the box's iroh endpoint (overridable via
/// `VIRTUES_IROH_PORT`). Pinned rather than OS-assigned so a restart keeps the
/// same reachable port: a LAN peer resolves the box's current IP (mDNS) and dials
/// `IP:PORT` by NodeId, with nothing frozen but the identity.
pub const DEFAULT_IROH_PORT: u16 = 51820;

/// The box's pinned iroh UDP port: `VIRTUES_IROH_PORT` or [`DEFAULT_IROH_PORT`].
pub fn iroh_port() -> u16 {
    std::env::var("VIRTUES_IROH_PORT")
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(DEFAULT_IROH_PORT)
}

/// Install the process-default rustls `CryptoProvider`. Idempotent
/// (Err = someone already installed one, which is exactly as good).
///
/// [`build_endpoint`] does this for anything that builds an endpoint — but a
/// process whose FIRST TLS user is a plain `reqwest` client (built with
/// `rustls-no-provider`) panics before any endpoint exists, and the panic
/// aborts if it happens on a thread that cannot unwind. Lived exactly that way
/// on iOS (2026-08-11): app launch raced the reach plugin's HTTP client
/// against the endpoint build, and lost often enough to look like a broken
/// build. Call this synchronously at process/plugin startup, before anything
/// spawns.
///
/// The provider is ring plus the hybrid post-quantum group ([`crate::pqkx`]),
/// so every TLS client in the process that uses the default (the relay's HTTP
/// client, reqwest) offers X25519MLKEM768 too.
pub fn install_crypto_provider() {
    let _ = crate::pqkx::provider().install_default();
}

/// Build the node's iroh `Endpoint` on the `Minimal` preset (ring crypto plus
/// the hybrid post-quantum group, no n0 discovery, no n0 relay) — one
/// transport, no third parties.
///
/// - `relay_url`: `Some` → our relay (`RelayMode::Custom`) for remote reach;
///   `None` → `RelayMode::Disabled` (LAN-direct only — a peer reaches this node
///   by its explicit direct addresses, nobody in the loop).
/// - `bind_port`: `Some(port)` → bind that fixed UDP port. Use this for the
///   **box** so its `IP:port` is stable and dialable by NodeId. `None` → an
///   OS-assigned ephemeral port, for a **dialing client** (which needs no fixed
///   port).
pub async fn build_endpoint(
    secret: SecretKey,
    relay_url: Option<RelayUrl>,
    bind_port: Option<u16>,
) -> Result<Endpoint> {
    // iroh pins its own QUIC TLS to ring (presets::Minimal), but its relay HTTP
    // client (reqwest built with `rustls-no-provider`) resolves the *process
    // default* CryptoProvider and panics if none is installed. Install ours as
    // that default here — the one choke point every consumer passes through.
    // Err = someone already installed a provider, which is exactly as good.
    install_crypto_provider();

    // The QUIC handshake itself takes the provider explicitly, so the link
    // between box and device is hybrid post-quantum (X25519MLKEM768) whatever
    // the process default turned out to be. A peer on an older build offers
    // X25519 alone and still connects.
    let mut builder = Endpoint::builder(presets::Minimal)
        .crypto_provider(crate::pqkx::provider_arc())
        .secret_key(secret);
    builder = match relay_url {
        Some(url) => builder.relay_mode(RelayMode::Custom(url.into())),
        None => builder.relay_mode(RelayMode::Disabled),
    };
    if let Some(port) = bind_port {
        // The builder pre-binds ephemeral `0.0.0.0:0` + `[::]:0`; replace those
        // with the pinned port. IPv4 is required (fail loudly if the port is
        // taken); IPv6 is best-effort — mirroring iroh's own default, where the
        // v6 bind is allowed to fail on hosts without IPv6.
        builder = builder
            .clear_ip_transports()
            .bind_addr((Ipv4Addr::UNSPECIFIED, port))
            .context("bind iroh IPv4 port")?
            .bind_addr_with_opts(
                (Ipv6Addr::UNSPECIFIED, port),
                BindOpts::default().set_is_required(false),
            )
            .context("bind iroh IPv6 port")?;
    }
    builder.bind().await.context("bind iroh endpoint")
}

/// A throwaway endpoint that offers X25519 alone, under a fresh random key,
/// for asking a server one question: does it serve this protocol at all?
///
/// It exists because of noq-proto 1.6.0: a hybrid ClientHello spans two QUIC
/// Initial packets, and when such a handshake fails (an ALPN the server
/// lacks) the server sends no CONNECTION_CLOSE, so the hybrid dialer only
/// times out (`tests/pq_handshake.rs`). A one-packet X25519 ClientHello is
/// refused at once. Never send anything over it: the real exchange stays on
/// [`build_endpoint`] and the hybrid group.
pub async fn build_classical_probe(relay_url: Option<RelayUrl>) -> Result<Endpoint> {
    install_crypto_provider();
    let mut provider = crate::pqkx::provider();
    #[allow(deprecated)]
    {
        provider.kx_groups = vec![rustls::crypto::ring::kx_group::X25519];
    }
    let builder = Endpoint::builder(presets::Minimal)
        .crypto_provider(std::sync::Arc::new(provider))
        .secret_key(SecretKey::generate());
    let builder = match relay_url {
        Some(url) => builder.relay_mode(RelayMode::Custom(url.into())),
        None => builder.relay_mode(RelayMode::Disabled),
    };
    builder.bind().await.context("bind iroh probe endpoint")
}
