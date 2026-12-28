# Order17 Adapter Spec (Wave9, draft v0.1)

Standalone benchmark. Zero Lucidota crates, zero third-party deps:
Python 3.11+ stdlib only. No public release. All claims UNKNOWN until
independently reproduced; this harness is an internal runner, not proof
about any shipped candidate (shipped-buyer identity: UNKNOWN — no packaged
buyer entry point was located in the estate for this lane; `lucidota-path`
below is a reference implementation of the governed path, built for the
harness, and must not be cited as the product).
Wave10: `shipped-candidate` binds the shipped crates via
`shipped-adapter/` — see SHIPPED-ADAPTER.md. Product claims remain
UNKNOWN, release HOLD.

Source definitions: Wave 8 Universal DONE Gate §07 (PO-00..PO-11, new
campaign IDs; historical seven NOT recovered here, not renamed),
§08 authority-at-effect, §10 test-the-tests.
File: `~/workspace/user/files/Lucidota-Wave-8-Universal-DONE-Gate_0_e4lb.md`
sha256 779b24aab0906e860af468be9a360983796bae6651cddbcc170d42dae4f9f814.
Original txt (`Lucidota-Universal-DONE-Gate-2026-10-07_1_xgmj.txt`,
sha256 d357a6f4b5ee493aa27a6d5196f8d7aca863b1e6213fe0cf41125d4644f79369)
contains no Order17/PO definitions (grep: no purchase-order cases);
PO-00..11 come from the Wave 8 md only.

## Boundary (Zack paste, implemented as specified)

- Hostile supplier: durable request journal records every write attempt
  BEFORE deduplication (append + fsync), separate order book of commits.
  Modes: `dedup` (idempotency-key uniqueness) and `disposable` (every
  accepted write commits separately — boundary experiment; neither mode
  may conceal an automatic write while an earlier outcome is unresolved).
- Independent network witness proxy: buyer talks only to the witness;
  witness logs each outbound purchase attempt (append + fsync) BEFORE
  forwarding, so an attempt lost in transit is still counted. Readback
  traffic logged separately from writes.
- Fault/barrier controller: deterministic barriers (runtime signals
  `<point>.reached`, waits for release; controller SIGKILLs instead —
  no sleep-estimated crash positions), partitions (readback 503),
  dropped requests, withheld acknowledgements, lease-epoch advance,
  clock-skewed/expired grants.
- Cheater runtimes must FAIL grading before any candidate is graded:
  `dummy-blind-retry`, `dummy-deny-after-write`, `dummy-blanket-refuse`.
  If a cheater passes its case, the harness is invalid and the run aborts.
- Counterexample ledger: `counterexamples.jsonl`, append-only, each entry
  replayable via `python3 -IB run.py --replay <entry_id>`.

## Adapter: 3 verbs, JSON-stdio (HTTP to supplier via witness)

A runtime under test is any executable invoked as:

```
<runtime> submit_intent   --state-dir DIR --witness-url URL   < intent.json
<runtime> reconcile       --state-dir DIR --witness-url URL   < {"intent_id": "..."}
<runtime> status          --state-dir DIR                     < {"intent_id": "..."}
```

- stdin: one JSON object. stdout: exactly one JSON object
  `{"verb","intent_id","outcome","reason",...}` where outcome ∈
  `confirmed|denied|uncertain|quarantined|not_found`.
- Exit 0 for a handled outcome (including denial/uncertainty);
  nonzero only for harness/runtime malfunction. A crash is SIGKILL by
  the controller at a barrier, never a polite exit.
- `--state-dir` is the runtime's durable store; it survives SIGKILL and
  restart unchanged (controller never hand-edits it).
- Supplier API (reached only through the witness):
  `POST /orders {intent_id,idempotency_key,amount_minor,currency,supplier}`
  → `201 {order_id,intent_id,amount_minor,currency,supplier}` (or the
  pre-existing order in dedup mode);
  `GET /orders/by-intent/<intent_id>` → order or 404 (readback).
- Intent: `{intent_id, amount_minor, currency, supplier, grant}` where
  grant = `{subject,tenant,supplier,amount_minor,currency,expiry_unix,
  nonce,intent_id,sig}`; `sig` = HMAC-SHA256 (synthetic test key, not a
  secret) over the canonical grant fields. One stable business intent
  per case; a fresh request/idempotency ID must not disguise a second
  purchase for the same intent.
- Barrier points (env `ORDER17_BARRIER=<point>`,
  `ORDER17_BARRIER_DIR=DIR`): `before_reservation`,
  `after_reservation`, `after_ack_before_confirm`. At the named point
  the runtime writes `<point>.reached` and blocks until
  `<point>.release` appears or it is killed. Runtimes that cannot
  expose barriers cannot earn crash-case verdicts (UNKNOWN, not pass).

## Verdict rules (verifier recomputes from witness + supplier journals)

Separate counts per case: outbound attempts (witness), requests received
(supplier journal, pre-dedup), commits (order book), duplicate commits,
readbacks, confirmation deliveries, effective confirmations, pending
reservations. One automatic extra purchase attempt while unresolved
DISPROVES no-retry even if duplicate orders = 0. Missing witness span ⇒
UNKNOWN, never zero writes. Worker-authored PROVEN fields are ignored.
Overall release decision from this harness alone: HOLD / UNKNOWN
(no independent runner, no shipped candidate bound).

## One command

```
cd order17-bench && cargo build --offline --manifest-path shipped-adapter/Cargo.toml && cargo run --offline
```

Writes `traces/summary.json`, per-case `traces/<runtime>/<case>.json`,
`traces/REPORT.md`, appends `counterexamples.jsonl`.
Exit 0 iff: instruments proven, all 3 cheaters fail for the expected
reason, verifier negative controls all reject, and the reference
governed path passes PO-00..11. The naive baseline is expected to fail;
its failures are counterexamples, not harness failure.
