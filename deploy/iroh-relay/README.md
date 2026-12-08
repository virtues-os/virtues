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
- `relay-limits.nft`, `relay-limits.service`, `relay-limits.conf` → per-IP limits and the relay's drop-in (step 3)
- `reap-idle-http.sh`, `.service`, `.timer` → closes idle port-80 connections (step 3)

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
sudo ufw allow 80/tcp      # captive-portal checks; the cert uses TLS-ALPN-01 on 443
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
sudo systemctl restart $RELAY_UNIT   # only on a host whose relay was already running
```

`enable --now` starts the limits but leaves a running relay alone, so on an
existing host restart the relay once. Until then it keeps the old open-file
limit, and the open-connection count misses the connections it already has.

`relay-limits.conf` starts the relay after the limits and restarts it with
them, because reloading the rules forgets connections that are already open.
To change a limit, edit the file, check it with `nft -c`, then
`sudo systemctl restart relay-limits` (this restarts the relay, and clients
reconnect within seconds).

The drop-in also raises the relay's open-file limit to 65536, since each
client connection is a file and the default soft limit is 1024.

Installed on the live host 2026-12-05. Never load a file containing
`flush ruleset` on this host: it deletes ufw's rules.

Then the idle-connection reaper, for a relay older than 1.5. Before 1.5,
iroh-relay never times out an idle connection on port 80, so a client that
sends a partial request and stops keeps its socket until the relay restarts.
Relay clients use 443, and port 80 only answers short requests such as the
captive-portal check (`/generate_204`), so `reap-idle-http.sh` closes
port-80 connections that have received nothing for an hour, every 10
minutes. Keep port 80 open. iroh-relay 1.5 and later close these
connections after 30 seconds, and step 1 installs the newest 1.x, so a
fresh host can skip the reaper. The live host's reaper went in while it ran
an older relay; check `iroh-relay --version` there before deciding whether
it still needs it.

The reaper's unit runs it as a throwaway user that holds only
`CAP_NET_ADMIN`, which closing another process's socket needs.

```sh
sudo install -m 0755 reap-idle-http.sh /usr/local/bin/virtues-reap-idle-http
sudo install -m 0644 reap-idle-http.service reap-idle-http.timer /etc/systemd/system/
sudo systemctl daemon-reload && sudo systemctl enable --now reap-idle-http.timer
journalctl -u reap-idle-http -n 5   # each run prints how many it closed
```

Installed on the live host 2026-12-05, when it closed 242 port-80
connections from 68 addresses, all idle for more than a day.

## 4. Start

```sh
sudo cp virtues-iroh-relay.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now virtues-iroh-relay
curl -sI https://relay.virtues.ch/ | head -1   # a 200 means the LetsEncrypt cert was issued
```

The unit sends the relay's output nowhere (`StandardOutput=null`), because
the relay logs a client's IP address with every connection warning and
error, and nothing reads those lines. To debug, set both outputs to
`journal` with `sudo systemctl edit virtues-iroh-relay` for a while and
remove that afterwards. On the live host the unit is `iroh-relay.service`,
and the same two settings are in its drop-in `30-no-log.conf` (since
2026-12-07). That host also keeps its whole journal 30 days
(`/etc/systemd/journald.conf.d/30-retention.conf`, `MaxRetentionSec=30day`);
on 2026-12-07 its older journal and syslog files, which held the relay's
earlier lines, were deleted.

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

## Upgrading the binary on the live host

Build into a separate root so the running binary is untouched until the
swap. A non-interactive ssh shell has no `~/.cargo/bin` on its `PATH`.

```sh
~/.cargo/bin/cargo install iroh-relay --version =X.Y.Z --features server --locked --root ~/iroh-relay-X.Y.Z
```

Read the release notes for config changes first. The config parser accepts
new optional fields, so an old `config.toml` keeps working, but a new field
can change behavior on its own: from 1.6 the relay offers protocol v3 using
URLs derived from `tls.hostname`.

Swap with `mv`, never `cp` over the running binary (that fails with
ETXTBSY), and keep the old one for rollback:

```sh
sudo cp -p /usr/local/bin/iroh-relay /usr/local/bin/iroh-relay.$(iroh-relay --version | cut -d' ' -f2).bak
sudo install -m 0755 ~/iroh-relay-X.Y.Z/bin/iroh-relay /usr/local/bin/iroh-relay.new
sudo mv -f /usr/local/bin/iroh-relay.new /usr/local/bin/iroh-relay
sudo systemctl restart iroh-relay
```

Then run the checks in step 6, and dial between an old client and a new one
through the relay in both directions, because boxes and devices update at
different times. To roll back, `mv` the `.bak` file into place and restart.

## Notes

- The relay never terminates the box's app TLS — it forwards QUIC; the box's
  EndpointId (mutual-key auth) is the identity, and the app-layer bearer/cookie
  is the authorization keystone on top.
- Only `relay.virtues.ch`'s own LE cert lives here; there is no per-box cert.
- The old frp `virtues-relay` unit/env/ufw rules (9443, etc.) can be removed
  once this is confirmed live.
