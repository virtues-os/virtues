# Sources as packages — P5, `oauth_direct`

**Status:** Open, blocked on research, not code. P0–P4 shipped 2026-08-04; the
package model, the sweep that motivated it and the decisions that stand are in
[`../record/sources-packages.md`](../record/sources-packages.md).

Adding an OAuth provider still means a code change and deploy of virtues-api,
because the hosted proxy has every provider's client credentials. P5 lets a
package declare a provider the box talks to directly. Until it lands, a
package can declare a `via_proxy` source only if the proxy has a route and a
registered app.

## What already exists

- **Two seams.** The proxy attaches at `proxy_exchange` and `proxy_refresh`
  (`crates/virtues-helpers/src/auth/proxy.rs`). The vault, the state HMAC,
  refresh scheduling and the skill secret contract do not depend on the
  provider. `secrets` is `serde_json::Value`, so a blob with client
  credentials stores with no migration.
- **One direct sign-in is built.** `crates/virtues-helpers/src/auth/own_app.rs`
  signs in to Spotify with the person's own app and PKCE, with no client
  secret. The vendor returns to virtues-api's `/byo/<source>/callback`, which
  only bounces the browser to the box, because a vendor accepts HTTPS or a
  loopback address and a box is often neither. It is one constant in code;
  a package cannot declare one.
- **Reauth detection is typed.** `is_refused_grant` reads the proxy's `code`,
  so the old match on an error message's substring is gone.

## Design: two implementations behind one seam

Do not build a configuration language for OAuth dialects. The proxy
special-cases providers in four places (authorize params, scope separators,
the token request's shape, and response and refresh normalization). Split by
capability:

- **Proxy:** curated providers, quirks in code, no setup for the user.
- **Direct:** standards-compliant RFC 6749 with PKCE only. A package gives
  `authorize_url`, `token_url`, `scopes` and `auth_style` (basic or body). A
  provider that needs more belongs in the proxy.

To build: a `SourceAuth` variant a package can declare, generalized from
`own_app.rs`, with any client secret in the same encrypted `secrets` blob as
the tokens.

Worth doing on its own: an endpoint on virtues-api that lists supported
providers. Today the box and the proxy agree by convention and can drift
until a request returns 404.

Relay Sybil resistance is unaffected: it rests on account → wallet → api_key,
and virtues-api remains the AI gateway, wallet and relay control plane.

## Open question

Which providers accept self-serve registration with a redirect a box can use,
either loopback under a desktop-app client type or the HTTPS bounce? Google
does not accept a `.local` redirect. This decides whether P5 generalizes or
stays a per-provider workaround. It is a product question about how much
registration effort people will accept.

## Update policy

Shipped skills follow the box, so an auto-update toggle applies only to
third-party packages:

- **Built-ins:** no toggle. They move when the box moves.
- **Third-party:** default **notify, don't apply**, with a per-package opt-in
  to follow a ref. The resolved SHA is persisted (P3), so "update available"
  can be answered.
- **Auto-follow only for face-only and agent-only packages, or jailed
  `command` packages.** Pulling and running unjailed native code against all
  of the owner's data must not be the default anywhere.

**Not yet:** treating the skill format (`SKILL.md`,
[build/skill-shape.md](../build/skill-shape.md)) as a stable public API.
