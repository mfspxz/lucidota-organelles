# proof-ledger/rs — organelle mapping decisions

Nested Rust crate (`pl` binary + library). Tier A native. Decomposed from
the actual code (13 CLI subcommands in `src/main.rs` + 9 library modules).

## Capability units found

| Unit | Source | Organelle op(s) | Decision |
|---|---|---|---|
| Record claim (I7 dup-text invariant) | `main.rs::cmd_claim` → `ledger::append` | `claim` (Write, pl.write) | **Bespoke** (`pl`). Justification: `ref-ledger-append` appends generic JSON lines; a pl claim is a PL-1 evidence record with typed invariants (duplicate-id-with-different-text is illegal). Adopting the ref would discard the protocol semantics. |
| Record assertion (I4 orphan check, optional probe contract) | `main.rs::cmd_assert` → `ledger::append`, `probe::from_kv` | `assert` (Write, pl.write) | **Bespoke** (`pl`). Same reason: typed evidence record, not a generic line. |
| §22 verify flow (chain-verify → contract → execute → append) | `main.rs::cmd_verify` → `probe::execute` | `verify` (ExternalEffect, pl.probe) | **Bespoke** (`pl`). No ref organelle executes subprocesses or HTTP probes. |
| Audit-gated status fold | `main.rs::cmd_status` → `audit`, `model::fold` | `status` (ReadOnly) | **Bespoke** (`pl`). Evidence boundary: refuses to fold when audit fails (RT-2026-10-08-STALE-EXEC). Domain-specific. |
| Per-claim history | `main.rs::cmd_history` | `history` (ReadOnly) | **Bespoke** (`pl`). |
| Audit gates (integrity/semantics/evidence/full) | `main.rs::cmd_audit` → `audit::*` | `audit` (ReadOnly) | **Bespoke** (`pl`). Split from reprobe (below) — the honest seam is probe execution, not the audit mode flag. |
| Deep binding re-execution | `main.rs::cmd_audit --reprobe` → `audit::reprobe` | `audit_reprobe` (ExternalEffect, pl.probe) | **Bespoke** (`pl`). Re-executes verification probes = subprocess execution; gates separately from read-only audit. |
| Ledger dump | `main.rs::cmd_export` | `export` (ReadOnly) | **Bespoke** (`pl`). |
| Record inspection | `main.rs::cmd_inspect` | `inspect` (ReadOnly) | **Bespoke** (`pl`). |
| Chain-root checkpoint | `main.rs::cmd_checkpoint` → `ledger::append` | `checkpoint` (Write, pl.write) | **Bespoke** (`pl`). Typed checkpoint record, not a generic line. |
| RECEIPT-ENVELOPE v1 wrap/verify | `main.rs::cmd_envelope` → `envelope::{wrap,verify_chain}` | `envelope` (ReadOnly) | **Bespoke** (`pl`). Justification: `ref-hash-seal` seals a value with sha256; the envelope is the `lucidota-receipt/1` spec (prev_hash chain, manifest-hash pin, signatures). Genuinely different computation. |
| Tail repair | `main.rs::cmd_repair` → `ledger::repair` | `repair` (Write, pl.write) | **Bespoke** (`pl`). Amputation + in-chain repair record; no ref equivalent. |
| Claim bundle create/verify | `main.rs::cmd_bundle` → `bundle::{create,verify_bundle}` | `bundle` (Write, pl.write — conservative) | **Bespoke** (`pl`). Tamper-evident packaging with fail-closed `record_count` (wave-41). `verify` is read-only but inherits the Write gate rather than splitting the op — documented conservative choice. |
| RFC 6902 projection build/check | `main.rs::cmd_project` → `projection::{build_incremental,check}` | `project` (Write, pl.write — conservative) | **Bespoke** (`pl`). Incremental tail-replay projection; no ref equivalent. `check` inherits the Write gate. |

## Why one organelle, not fourteen

All 14 ops share one indivisible core: the ledger store at `PL_LEDGER`
(`ledger::read_strict`/`append`/`verify_chain`), the envelope crypto, and
the projection cache. Splitting per subcommand would duplicate the fs
allowlist, the PL-1 invariant set, and the receipt chain across organelles
that always co-deploy. The decomposition follows the code's actual seams
(library modules + the §22/probe-execution boundary), not the CLI's
subcommand list — the one split made is `audit`/`audit_reprobe`, where
the mutation class genuinely differs. Precedent: `lt-tools` (14 ops, one
organelle, codon `lt`).

## Reference-organelle check (all 12 considered, none adopted)

- `ref-ledger-append` (codon `la`): generic JSONL append. Our appends are
  typed PL-1 records with protocol invariants — adopting it would lose the
  evidence semantics. Not adopted.
- `ref-hash-seal`: sha256 seal of a value. Our envelope is the
  `lucidota-receipt/1` spec — different computation. Not adopted.
- `ref-file-cas` (codon `fc`): content-addressed file store. Bundles are
  claim-scoped tamper-evident packages, not a CAS. Not adopted.
- `ref-time-oracle`: `time::now_iso` is internal plumbing, not an exposed
  capability — deliberately excluded, not an op.
- `ref-kv-store`, `ref-http-fetch`, `ref-json-validate`, `ref-text-transform`,
  `ref-geo-point`, `ref-notify`, `ref-scrape-extract`, `ref-model-call`: no
  overlap with any unit.
- Verdict: genuinely bespoke. Nothing reinvented that already existed.

## Deliberate exclusions

- `time::now_iso`: internal timestamp helper, not a consumer-facing
  capability. (ref-time-oracle covers clocks; we don't expose one.)
- `canon.rs` (canonical JSON): internal serialization used by envelope;
  not independently callable.
- The `--json` CLI flag: presentation concern, not a capability.

## Execution facts

- Valence **Candidate**: stateful ledger file + subprocess/HTTP probe
  execution + wall-clock timestamps. Not Proven.
- fs: the `PL_LEDGER` ledger file + per-call paths (`bundle` out=/file=,
  `envelope` file=, `project` ledger=/out=). Ledger dir is the allowlist;
  per-call paths are caller-supplied.
- Network: none for the organelle core. `verify`/`audit_reprobe` inherit
  the *probe contract's* network behavior (Http probes egress) — the
  organelle does not add network of its own.
- No secrets. State is file-backed: suspend = no-op, kill = abort
  in-flight probe, final receipt always.
- Envelope: 2 cpu / 1024 MB / 300 s wall-time (probe execution bounds).
- Receipts: content-addressed sha256, chained; `verify_chain` green in tests.
- Codon `pl`: checked unique against the migration-wide registry (no
  collision with existing `pa`/`pc`/`pj`/`pv` etc.).
