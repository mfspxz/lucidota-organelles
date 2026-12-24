# AUDIT-APPLICATION — proof-ledger/rs (brutal-audit rollout, slice 1/8)

**Date:** 2026-10-10 ~15:25 PDT. **Lane:** brutal-audit slice 1/8.
Parent doc: `~/workspace/proof-ledger/AUDIT-APPLICATION.md` (most
findings are repo-level and recorded there). This note covers only
what is specific to the Rust crate.

## What applied here
- **R-7 (property vs change-detection):** `tests/projection.rs`
  `t009_2_real_ledger_differential` pinned `claims.len() == 0` against
  the live `~/ledger/ledger-0001.jsonl`. Other lanes have since
  appended claims there; the assertion failed while the py-vs-rs
  differential (the real property) still agreed. Fixed by deleting
  the stale count assertion with a rationale comment — not by
  re-pinning the new count. This is the exact failure class R-7
  names: a change-detection assertion masquerading as a property.
- **R-9 (frozen schema):** `audit.rs` enforces I1/I2/I3 (JSON validity,
  schema, hash chain, canonical form) on read; envelope schema is
  `lucidota-receipt/1` per RECEIPT-ENVELOPE.md. No schema drift found.
- **R-8:** the `sig` layer (HS256, fail-closed, no unsigned path for
  new envelopes) is implemented here (`src/envelope.rs`,
  wrap/verify/verify_chain); unsigned envelopes are integrity-only by
  construction. Compliant, no change.

## N/A with reason
- **R-1:** no fix-claim loop in this crate (evidence protocol only).
- **R-2:** the honest bound (HMAC because sign+verify share a custody
  boundary; key-custody question open) is documented in
  RECEIPT-ENVELOPE.md; nothing to freeze in code.
- **R-3:** the ledger head copy lives at the repo level
  (`~/workspace/dogfood/audit/oob-heads/proof-ledger.json`); the
  crate's `checkpoint` subcommand is the in-band pointer (unsigned,
  declared).
- **R-4:** no defect backlog in this crate.
- **R-5:** no denylist/strip machinery (sig = authentication, not a
  pattern game).
- **R-6:** no detectors/tripwires in this crate.
- **R-10:** no scoreboards; `pl audit` is the live record (run this
  pass: OK, 141 records).
- **R-12:** no oral footnotes.

## UNKNOWN list (crate-specific)
- Whether the vendored/audited `sha2` crate version pinned in
  Cargo.lock matches what was reviewed: UNKNOWN to this lane
  (Cargo.lock present; no independent re-audit done).
- Fuzz coverage of envelope edge cases beyond the committed vectors:
  UNKNOWN (envelope_vectors.rs exists; coverage not measured).

## Tests
- `cargo test --offline`: 92/92 green — measured this pass
  (51 + 3 + 12 + 4 + 5 + 13 + 4 across unit/integration/durability
  suites; durability suite ~209s incl. t010_4/t010_5, which the
  RIGOR-AUDIT flagged as flaky under parallel load — green this run,
  single run only, not a flake disproof).

## Commits
- d62267f — R-7 fix + this file (this pass; rs/ is its own repo;
  committed at rs root, proof-ledger root commit 016150e covers only
  the parent-level AUDIT-APPLICATION.md).

## Wont-fix list
- (none)
