# Virtues iroh-relay — OVH deploy runbook

Replaces the hand-rolled frp relay with **iroh-relay 1.0** on the existing
your relay host (`ssh virtues-relay`, `203.0.113.10`). The relay moves QUIC
ciphertext it cannot read; it does see which EndpointIds are talking, from which
addresses, and how much traffic passes (see the comment in `config.toml` before
writing any copy about it). **Admission is open** (agents/record/open-relay.md, 2026-08-31):
the atlas active-subscription callout is deleted; per-client rate limits in
`config.toml` bound abuse.
Boxes home on it and are reached by EndpointId — LAN-direct → hole-punched →
relayed. This is the only public cert in the system (per-box ACME is gone).

Files here:
- `config.toml` → `/etc/iroh-relay/config.toml`
- `virtues-iroh-relay.service` → `/etc/systemd/system/virtues-iroh-relay.service`
- `relay.env` (create on host, NOT in git) → `/etc/iroh-relay/relay.env`

> **Note — the OVH host is already live** (deployed 2026-07-01). It runs the
> binary under a slightly different unit than the reference here: `iroh-relay.service`
> with `DynamicUser=yes` (a leftover `10-access.conf` drop-in from the retired
> access gate is inert). These files are the **clean-install reference** for a
> fresh host; on the existing host, edit `/etc/iroh-relay/config.toml` in place
> and `systemctl restart iroh-relay`. The open-admission config was applied to
> the live host 2026-08-31.

## 0. DNS (Route53)

```
relay.virtues.ch  A  203.0.113.10
```
(v4-only host — no AAAA, matches the existing setup.)

## 1. Build / install the `iroh-relay` binary

On the host (or cross-build and scp). The server needs the `server` feature:
```sh
cargo install iroh-relay --version ^1 --features server --root /usr/local
# → /usr/local/bin/iroh-relay
```
(Or build from a pinned checkout like the box, and scp the static binary to
`/usr/local/bin/iroh-relay`.)

## 2. Service user + config

```sh
sudo useradd --system --no-create-home --shell /usr/sbin/nologin iroh-relay
sudo install -d -m 0750 -o iroh-relay -g iroh-relay /etc/iroh-relay
sudo cp config.toml /etc/iroh-relay/config.toml
```
(No shared secret: the access gate is gone — the relay admits any endpoint and
rate-limits per client. See the warning in `config.toml` before ever adding an
`[access]` block back.)

## 3. Firewall (ufw)

```sh
sudo ufw allow 80/tcp      # LetsEncrypt + plain relay
sudo ufw allow 443/tcp     # relay over HTTPS/WSS
sudo ufw allow 7842/udp    # QUIC (relay + addr discovery)
# keep 22/tcp
```

Then the per-IP limits. `config.toml` caps each client, but clients cost
nothing to create, so `relay-limits.nft` caps each address: 64 open
connections and 60 new ones a minute (burst 120) per IPv4 address or IPv6
/64, on TCP 80 and 443 only. It is its own nftables table beside ufw's.

```sh
sudo nft -c -f relay-limits.nft     # check first
sudo install -m 0644 relay-limits.nft /etc/iroh-relay/relay-limits.nft
sudo install -m 0644 relay-limits.service /etc/systemd/system/relay-limits.service
RELAY_UNIT=virtues-iroh-relay.service   # iroh-relay.service on the live host
sudo install -D -m 0644 relay-limits.conf /etc/systemd/system/$RELAY_UNIT.d/relay-limits.conf
sudo systemctl daemon-reload && sudo systemctl enable --now relay-limits
sudo systemctl mask nftables   # its default config starts with flush ruleset
sudo nft list chain inet relay_limits input   # the counters show what was refused
```

`relay-limits.conf` starts the relay after the limits and restarts it with
them, because reloading the rules forgets connections that are already open.
To change a limit, edit the file, check it with `nft -c`, then
`sudo systemctl restart relay-limits` (this restarts the relay, and clients
reconnect within seconds).

Installed on the live host 2026-12-05. Never load a file containing
`flush ruleset` on this host: it deletes ufw's rules.

## 4. Start

```sh
sudo cp virtues-iroh-relay.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now virtues-iroh-relay
journalctl -u virtues-iroh-relay -f    # watch for LetsEncrypt cert issuance
```

## 5. Wire atlas

atlas hands the URL to linked boxes (services/virtues-atlas/src/config.rs):
```
VIRTUES_RELAY_URL=https://relay.virtues.ch
```
(`VIRTUES_RELAY_AUTH_SECRET` is retired with the `/relay/authorize` gate.)

## 6. Verify end-to-end

1. **Cert**: `curl -sI https://relay.virtues.ch` returns a valid LE cert.
2. **Open admission**: any iroh endpoint connects with no atlas callout (check
   metrics on the host: `curl -s localhost:9090/metrics | grep accepts`).
3. **Box homes on it**: a box binds its endpoint and connects to the relay —
   no registration step, `/iroh/register` and the EndpointId→account registry
   it fed are deleted. `virtues doctor` and `GET /api/network/relay` report
   `homed` only once the relay leg is genuinely connected, so this is a real
   check and not a record that a bind once returned.
4. **Reach**: a paired device dials the box by EndpointId and loads the app over
   the relay; then confirm it upgrades to a hole-punched direct path when both
   ends allow UDP.

## Notes

- The relay never terminates the box's app TLS — it forwards QUIC; the box's
  EndpointId (mutual-key auth) is the identity, and the app-layer bearer/cookie
  is the authorization keystone on top.
- Only `relay.virtues.ch`'s own LE cert lives here; there is no per-box cert.
- The old frp `virtues-relay` unit/env/ufw rules (9443, etc.) can be removed
  once this is confirmed live.
