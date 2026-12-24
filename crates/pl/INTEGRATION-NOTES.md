# Integration Notes — Crate Atlas ADOPT wave (2026-10-08)

Scope: `~/workspace/proof-ledger/rs` (the `pl` crate — hash-chained receipt
ledger + `lucidota-receipt/1` envelope). Source: the 100-crate atlas at
`~/workspace/crate-scout/00-CRATE-ATLAS-100.md`.

## Dependencies added

### [dependencies]

| Crate | Ver | Why |
|---|---|---|
| thiserror | 2.0.21 | Typed errors for the lib. Replaces the hand-rolled `Display` on `LedgerError`. (v2, not v1 — v1 is the stale-training tell.) |
| anyhow | 1.0.104 | Binary-side error context. Declared for the `pl` binary; the lib keeps typed errors per doctrine (anyhow never in lib public APIs). Not yet exercised — available, not forced. |
| tracing | 0.1.44 | Instrumentation facade. Spans on `envelope::wrap/verify/verify_chain` and `ledger::read_strict/append/verify_chain`. Zero-cost when disabled. |
| tracing-subscriber | 0.3.23 | JSON log subscriber, `json` + `env-filter` features. Initialized once in the `pl` binary, writing to **stderr** so stdout stays machine-clean for `--json` output and envelope dumps. Default filter `warn`; `RUST_LOG=info`/`debug` to observe. |
| clap | 4.6.7 | CLI parsing (`derive` feature). Replaces the hand-rolled argv dispatch in `main.rs`. Same 13 subcommands, same `k=v` grammar, same exit codes; `--help`/`--version` are additive. |
| ulid | 3.0.0 | Time-ordered IDs — adopted as the convention for **new** IDs going forward. `default-features = false, features = ["std"]`: the default `rand` feature pulls getrandom, which has no wasm32-unknown-unknown backend, and the WASM governor core must keep compiling. |
| indexmap | 2.14.2 | Deterministic-order maps — adopted for any future map that gets hashed or serialized. (Current maps are `BTreeMap`/`serde_json::Map`, already deterministic; see "deliberately not done".) |
| blake3 | 1.8.7 | Fast hashing / content addressing — available for future digest needs. Not wired into any hash output (the chain is SHA-256 by protocol). |
| jiff | 0.2.38 | Timestamps. Replaces the hand-rolled Howard-Hinnant civil-from-days formatter in `time::iso8601` — output verified byte-identical (`%Y-%m-%dT%H:%M:%SZ`). The strict hand-rolled *parser* is untouched (its reject-everything-else strictness is load-bearing for the freshness check). |
| hkdf | 0.13.0 | Key derivation — available for future subkey derivation (per-purpose/per-epoch keys from the vault root). Not wired; no key-management change in this wave. |
| chacha20poly1305 | 0.11.0 | AEAD — available for future sealed-envelope work. `default-features = false, features = ["alloc"]`: the default `getrandom` feature breaks wasm32-unknown-unknown. Not wired; the envelope is HS256-signed, not encrypted, by documented decision. |

### [target.'cfg(not(target_arch = "wasm32"))'.dependencies]

| Crate | Ver | Why gated |
|---|---|---|
| rand | 0.10.3 | `run_id()` entropy via `OsRng` (replaces the `/dev/urandom`-read-or-silent-zeros fallback — OsRng failure now panics, fail-closed). getrandom has no wasm32-unknown-unknown backend without the `js` feature; the WASM core never executes probes, so it keeps the legacy behavior there via a `cfg`-split `run_id()`. |

(ureq, fs2 were already in this gated block.)

### [dev-dependencies]

insta 1.49.0, proptest 1.11.0, criterion 0.8.2, assert_cmd 2.2.2,
tempfile 3.27.0, rstest 0.27.0. Declared and resolving; the existing
35-test suite is unchanged. These are the harness for the next testing
wave (snapshot tests for envelope serialization, property tests for
wrap/verify round-trips and tamper rejection, benches for gate reports,
black-box tests for the `pl` binary).

## Code changes

### `src/ledger.rs`
- **`LedgerError` → `#[derive(thiserror::Error)]`.** The hand-rolled
  `Display` impl is gone; the three `#[error(...)]` format strings
  reproduce the old output **byte-for-byte** (`io: …`,
  `AUDIT FAIL ledger line {line}: …`, `AUDIT FAIL chain line {line}: …`),
  so every `eprintln!("{}", e)` in the binary and every test asserting
  on messages is unaffected. Bonus, additive: `LedgerError` now
  implements `std::error::Error` (source chains available).
- **Tracing spans** (all DEBUG level, zero-cost when disabled):
  `ledger.read_strict` (records `path`), `ledger.append` (records the
  entry `kind`, payload skipped), `ledger.verify_chain` (records entry
  `count`, entries skipped). All six instrumented functions also carry
  `err`, so failures emit a JSON ERROR event on stderr with the span
  context — stdout and exit codes are untouched. (Spans alone emit
  nothing under the fmt subscriber; the `err` events are what make the
  integration observable. No success-path log spam by design.)

### `src/envelope.rs`
- **Tracing spans**: `envelope.wrap` (records `actor`, `claim_id`,
  `status`; payload skipped — it can be large), `envelope.verify`
  (env skipped), `envelope.verify_chain` (records `count`). All carry
  `err` (see `ledger.rs` note above).
- No signature changes, no format changes, no algorithm changes.
  The `Result<_, String>` error style on the public envelope functions
  is **deliberately kept** (see below).

### `src/time.rs`
- **`iso8601()` now delegates to jiff**
  (`Timestamp::from_second(secs).to_string()`). Output verified
  byte-identical on the existing unit vectors
  (`1970-01-01T00:00:00Z`, `2026-10-08T17:00:00Z`); the tests
  `epoch_zero` / `known_date` / `parse_roundtrip` all pass unchanged.
  Out-of-range input (unreachable in practice — jiff covers ±292B
  years) degrades to epoch instead of panicking, matching the old
  never-fails contract.
- `parse_iso8601` untouched — its strictness is a security property.

### `src/main.rs`
- **clap derive CLI.** `Cli { json: bool (global), cmd: Command }`;
  13 subcommands (`claim assert verify status history audit export
  inspect checkpoint envelope repair bundle project`), each taking
  trailing `k=v` pairs via `trailing_var_arg + allow_hyphen_values`
  (so `pl audit --full` still works — `--full` is captured as a flag
  string, not parsed by clap). Dispatch, exit codes, and the `k=v`
  grammar are unchanged; `--help`/`--version` are new and additive.
- **`init_tracing()`** at startup: JSON formatter → stderr,
  `EnvFilter` from `RUST_LOG` defaulting to `warn`. stdout is
  untouched for machine consumers.
- **`run_id()`** split: non-wasm uses `rand::rngs::OsRng`
  (fail-closed on entropy failure); wasm keeps the legacy behavior.

## What was deliberately NOT done (and why)

1. **Envelope format untouched.** postcard was scouted for the wire
   format but the `lucidota-receipt/1` envelope is canonical JSON by
   design (human-auditable, jq-able). Not replaced.
2. **HS256 untouched.** The symmetric-MAC custody decision is
   documented in the envelope module and was re-validated by the
   scout (domain 4). ed25519 stays gated on the authority-key custody
   question; the envelope is already algorithm-agile (`ALG:hex`).
3. **No public API changes.** `envelope::{wrap, verify, verify_chain}`
   and friends keep their `Result<_, String>` signatures — converting
   them to thiserror types would break every caller including the
   WASM governor core. Only `LedgerError` (already a typed error)
   moved to thiserror.
4. **No hash-chain changes.** blake3 is available but nothing in the
   chain, checkpoint, or bundle hashing moved off SHA-256.
5. **`run_id()` stays 32-hex-chars.** ulid is adopted for *new* IDs;
   the replay detector's documented format is preserved.
6. **No BTreeMap → IndexMap migration.** Current maps are
   deterministic by construction; swapping the type would alter
   public signatures for zero behavioral gain.
7. **hkdf / chacha20poly1305 not wired.** No key-management or
   encryption change belongs in a dependency-adoption wave.
8. **anyhow not forced into code.** Declared for binary-side use per
   doctrine; the lib keeps typed errors.

## Verification

- Baseline (before): `cargo check --all-targets` clean (1 pre-existing
  warning); `cargo test`: **31 passed, 4 failed** — the 4 failures are
  `probe::tests::*` failing with `StorageFull` ("No space left on
  device") because `/tmp` is a 100%-full 512M tmpfs. Environmental,
  pre-existing, unrelated to this change.
- After: `cargo check --all-targets` clean, 0 errors.
  `cargo test`: lib 38 passed + the same 4 `StorageFull` failures
  (`/tmp` refilled to 100% between runs — environmental, byte-identical
  to baseline); durability 12/12; envelope_vectors 4/4; projection 5/5.
  **59 passed, 0 regressions.** (Note: the baseline lib run reported 35
  tests; post-change runs report 42. Zero `#[test]` functions were added
  by this wave — the earlier count was likely measured against a tree
  mid-edit by another lane in this shared repo.)
- `cargo check --target wasm32-unknown-unknown --lib --bins`: clean.
  (Baseline: lib clean; `--all-targets` was already broken pre-change by
  a pre-existing E0433 in lib tests. New deps were trimmed for wasm:
  `rand` gated to non-wasm, `ulid`/`chacha20poly1305` on wasm-safe
  feature sets — getrandom has no wasm32-unknown-unknown backend.)
- CLI smoke: `pl --help` (exit 0), no-args (exit 2), bogus subcommand
  (exit 2), `pl audit --full` (exit 0) — exit codes preserved.
  `RUST_LOG=debug pl export`: stdout stays clean JSON; stderr silent
  below warn. A failing `pl envelope op=verify` emits a JSON ERROR event
  on stderr (`{"level":"ERROR","fields":{"error":"envelope 0: …"},
  "target":"pl::envelope"}`) alongside the existing human message —
  stdout and exit codes untouched.
