# Data durability — reliable collection & delivery (RFC)

A three-pass audit on 2026-06-25 of how the phone delivered records to the
server. The native iOS app it read was deleted. Collection moved to the
Tauri app with one Rust outbox shared by every collector
(`crates/virtues-reach-client/src/outbox.rs`), and that rewrite applied the
fixes. The findings stay as failure classes for any delivery path.

## Findings

- **F1. One retry counter for transient and permanent failures deletes data
  that was never rejected.** Every failed exchange, including a timeout or
  a lost ack, counted toward five attempts. After five the row was never
  sent again, and it was deleted three days later.
- **F2. A random id per send duplicates on every retry.** The server
  dedupes on `source_stream_id`, and a record with no stable id got a new
  random UUID each time it was sent. Location and HealthKit had no id, and
  their duplicates inflated sums in the day summary.
- **F3. A source cursor that advances before the data is durable loses data
  at the source.** The HealthKit anchor was saved right after the query,
  before the samples were confirmed in the local queue.
- **F4. A client timeout shorter than an unbounded server run reports
  failure for work that succeeded.** The phone gave up at 30 seconds and
  the ingest run had no timeout, so the server logged `success` while the
  app showed that it could not reach the server. The next post was skipped
  behind the run in progress, and a hung run kept its lock until the server
  restarted.
- **F5. Ingest is not atomic.** Each stream and batch commits on its own. A
  mid-batch error makes the device resend the whole batch, which duplicates
  every record that has no stable id.
- **F6. An in-app tunnel cannot carry OS background uploads.** iOS runs
  background transfers out of process, where they never see the app's
  socket. The app depended on continuous location to stay awake, and Low
  Power Mode stopped uploads entirely.
- **F7.** A checkpoint field, a checkpoint table and a device-facing runs
  API existed and were unused.

## Rules the fixes follow

Deliver at least once to an idempotent receiver. Generate an id once and
reuse it on every retry. Advance a cursor only on a durable ack. Bound local
storage by refusing new data, because unacknowledged data is the only copy.

## Outcome

- **F1:** a row is deleted only on a durable ack. Every failure is a
  backoff from 30 seconds up to 5 minutes. The one exception is a row whose
  payload no longer parses.
- **F2:** a record with no natural id gets `UUIDv5(device + stream +
  canonical record)` on the device. The server derives an id the same way
  for a record that arrives without one (`stream_id_or_hash` in
  `crates/virtues-helpers/src/ios.rs`).
- **F3:** the HealthKit anchor does not advance when an enqueue fails
  (`apps/web/plugins/health/ios/Sources/HealthKit.swift`).
- **F4:** a run has a wall-clock ceiling (300 seconds unless set), a
  `running` row older than `RUN_STALE_TTL_SECS` (600) counts as dead
  (`scheduler/skills.rs`), and a webhook run finishes on its own task after
  the device stops listening.
- **F5:** `ios_ingest` is still not one transaction. Deterministic ids make
  that harmless, because a resent half-written batch dedupes.
- **F6:** the tunnel is gone and the phone reaches the server over iroh. On
  cellular or in Low Power Mode the background drain batches instead of
  stopping. Past 1 GiB of queued audio the outbox refuses new microphone
  chunks and evicts nothing.

Still open, in
[`../plan/ios-durability-plan.md`](../plan/ios-durability-plan.md): the
outbox retries a permanent failure forever, and one rejected record fails
the good rows in its batch.
