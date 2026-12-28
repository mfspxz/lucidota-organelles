# Order17 shipped-candidate adapter (Wave10 lane A)

Claims **UNKNOWN**, release **HOLD**, `REQUEST_COMPLETION_REVIEW`.
Internal runner only; no independent reproduction. A PASS here is
evidence about this composition under this bench, not a product claim.

## What changed vs Wave9

Wave9's `lucidota-path` was a reference governed adapter built inside
the bench; the shipped candidate was not bound (product UNKNOWN).
Wave10 adds `shipped-candidate`: a separate binary
(`shipped-adapter/`, crate `order17-shipped-adapter`) that implements
the same 3-verb JSON-stdio spec (`ADAPTER-SPEC.md`) by composing
shipped candidate crates from this branch (`../../crates/…`, path
dependencies — `cargo tree --offline --depth 1` in
`shipped-adapter/` shows them). The bench spawns the adapter binary
directly, so controller SIGKILL at a barrier hits the candidate
process, never a wrapper. Cheaters still run first: instruments,
7 verifier negative controls, then 4 cheaters must FAIL or the run
aborts `JUDGE_INVALID` before any candidate grading. A missing
adapter binary is also `JUDGE_INVALID` (exit 3), never a pass.

## Composition map (decision → shipped crate)

| Concern | Shipped crate | Mechanism |
|---|---|---|
| Authorization before effect | `ref-policy-gate` | `evaluate()` over policy-as-data: grant↔intent binding, supplier/amount/currency scope, expiry, revocation. Deny ⇒ journal + `denied`, zero supplier writes (PO-01). |
| Grant signature | `hmac` + `sha2` (libraries) | HMAC-SHA256 over the bench canonical grant form, synthetic test key from `ADAPTER-SPEC.md` (not a secret). |
| Durable reservation | `ref-lease-queue` (`SqliteStore`) | Idempotency-key `enqueue` (duplicate = existing reservation), atomic single-winner `claim`, `complete`/`fail` lifecycle. PO-09 race: one winner writes, loser gets no claim. PO-03: never-dispatched reservation abandoned via `fail`, re-claimed once. |
| Effect guard / no-retry-while-unknown | `fabric-dispatch` | `DurableEffectLog::reserve_fenced` (durable, fsync) **before** the single outbound POST; `confirm_fenced` after matching ack/readback. Crash between ⇒ `ReservedUnknown` on restart ⇒ reconcile by readback, never re-send (PO-04/05/06/07/10). Generation = lease epoch, so a stale holder is fenced at the log (PO-09S). |
| Journal | `ref-ledger-append` via `organelle-host` | Capability-checked `Host::call` (`ledger.write`, host-approved write root) appends denied/quarantined/confirmed events; flock + fsync + idempotency-key dedup with squat refusal. |
| Receipt digest | `organelle-manifest` | `sha256_hex` over the confirmed order, bound into the `EffectReceipt`. |

Adapter glue (the only new code, `shipped-adapter/src/main.rs`):
argv/stdin/stdout, barrier-point protocol, one HTTP POST/GET to the
witness (never retried), reading the controller's `lease-epoch`
file, bounded SQLITE_BUSY retry on queue operations only (the
shipped sqlite store sets no `busy_timeout`; PO-09 racers contend),
and mapping shipped outcomes onto the bench outcome vocabulary.
No grant, dedup, reservation, fencing, or journal semantics are
reimplemented in the adapter.

State under `--state-dir`: `queue.sqlite` (lease queue),
`effects.log` (durable effect log), `journal.jsonl` (+ `.lock`
sidecar from ledger-append).

## Run

```
cd order17-bench
cargo build --offline --manifest-path shipped-adapter/Cargo.toml
cargo run --offline
cargo run --offline -- replay shipped-candidate:PO-05
```

Exit 0 iff instruments + negative controls detect, all 4 cheaters
FAIL, shipped-candidate passes PO-00..11 + PO-05-disposable +
PO-09S, and the reference path still passes. Traces land in
`traces/shipped-candidate/`, summary in `traces/summary.json`,
failures append to `counterexamples.jsonl` (replayable).

## Known limitations (honest)

- Bench grant is a synthetic HMAC grant, not the shipped
  `GrantAuthority` token format; the adapter validates it with the
  policy gate + HMAC library instead of translating it into a
  host grant. Self-minting a host grant to self-verify was rejected
  as theatre.
- `ref-lease-queue::claim` is FIFO-next-item, not claim-by-id. With
  several queued intents an adapter process can be handed another
  intent's item; the adapter then refuses to dispatch
  (`claim_mismatch`, uncertain) rather than write under the wrong
  reservation. Bench cases are single-intent (PO-11 sequential), so
  this path is unexercised by PO-00..11 — multi-intent concurrency
  is UNKNOWN.
- Queue `max_attempts = 2` permits exactly one abandon-and-reclaim
  of a never-dispatched reservation. The dispatched-effect
  no-retry guard is the effect log, independent of this cap.
- Debug-profile binary; no performance claim.
- Historical Order17 seven cases still not recovered; PO-00..11
  are the Wave8 campaign IDs.
