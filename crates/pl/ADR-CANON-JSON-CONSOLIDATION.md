# ADR-CANON-JSON-CONSOLIDATION — NIH-FIND-1 design decision

**Status:** PROPOSED (design lane; decision is the DRIVER's / operator's call)
**Date:** 2026-10-08
**Author:** lane nih-find-1-cjson-design (wave-21)
**Context:** NIH-FIND-1 — `canon/src/cjson.rs` and `proof-ledger/rs/src/canon.rs`
duplicate the canonical-JSON primitive with no shared crate. The NIH audit
flagged structural divergence risk, explicitly noting *no evidence of
divergence today*. This ADR measures the claim and recommends a path.

## 1. Measured inventory (executed, not code-read)

Probe: `~/workspace/scratch/cjson-diff/` — a Rust crate with path
dependencies on both `canon` (crate `canon`, module `cjson`) and `pl`
(crate `pl`, module `canon`), running both `canonical()` implementations
over 21 differential cases plus `hash_record()` over the 13 object cases.
Raw output: `~/workspace/full-send/waves/wave-21/cjson-differential-output.txt`.

### Function-by-function

| Function | canon (`cjson.rs`) | pl (`canon.rs`) | Executed verdict |
|---|---|---|---|
| `canonical(v: &Value) -> Result<String,String>` | 72-line module; top-level must be object; sorted keys; compact; floats rejected | 86-line module; identical contract | **Byte-identical on all 21 cases** |
| `canonical_value` (private, recursive) | object→sorted, array→mapped, Number→reject if `is_f64`, else clone | Same | Byte-identical |
| `hash_record` | SHA-256 hex of canonical bytes | Same | **Identical digests on all 13 cases** |
| `canonical_any` | **absent** | present: canonical bytes for ANY JSON value (used for hashing proof-bundle arrays) | API surface delta |

### Edge-case results (each executed on both)

- Key ordering (nested, byte-vs-lowercase sort): AGREE
- UTF-8 keys/values preserved (not escaped): AGREE
- Control chars escaped per serde_json (`\n`, `\u0001`, `\"`, `\\`): AGREE
- Compact separators (no insignificant whitespace): AGREE
- Int extremes (i64::MIN/MAX), u64 beyond i64 (18446744073709551615): AGREE
- Floats rejected at every depth (object, nested array, `-0.0`, `1e3`): AGREE
  on rejection; **error strings differ**: `"floats are not permitted in CANON
  records"` vs `"...in PL records"` — cosmetic, never hashed.
- Non-object top-level (array/number/string/null): both reject with
  identical string `"canonical: top-level must be an object"`.
- `hash_record` digests byte-identical across all 13 cases, e.g.
  `{"b":2,"a":1}` → same SHA-256 from both crates.

### Bottom line

**Zero functional divergence measured.** The two `canonical` implementations
are behaviorally one primitive today; the only deltas are an error-message
noun and PL's extra `canonical_any`. The NIH audit's "no evidence of
divergence" is confirmed by execution.

## 2. Option set

**A. Shared crate** (e.g. `lucidota-cjson`): extract one implementation
(including `canonical_any`), both repos depend on it.
- Pros: single source of truth; kills the drift class permanently.
- Cons: needs a crate-distribution story. Path deps across two independent
  git repos (`canon` and `proof-ledger/rs` are separate repos with separate
  cadences) are fragile — a relative path breaks the moment either repo
  moves. Git deps need shared remote infra. crates.io publish is an external
  publish (operator-gated). Also moves canon's `invariants.json` line
  citations (NIH-FIND-9: citations already stale-risk).

**B. One-directional delegation**: `canon/src/cjson.rs` becomes a thin
re-export over `pl::canon` via a path/git dependency (PL §23 is the
authority the canon header already cites).
- Pros: smallest code change; authority flows the right way.
- Cons: same cross-repo dep fragility as A; canon builds now pull pl's full
  dependency tree; `canonical_any` still needs a decision (expose or not).

**C. Leave duplicated + pin test**: commit the executed differential as a
CI test (a small probe crate or script in CI) that fails on ANY byte-level
divergence of `canonical`/`hash_record` outputs, including error-string
drift if desired.
- Pros: zero coupling between independent repos; zero behavior change;
  drift becomes a red CI signal instead of a silent hazard. Costs ~1 CI job.
- Cons: duplication persists as a design smell; two places to fix if the
  primitive ever intentionally changes (the pin test forces them to change
  together — which is the point).

**D. Vendored copy with GENERATED-FROM header**: strictly worse than C —
  same duplication, weaker enforcement.

## 3. Recommendation

**C now; A when a crate-distribution story exists.**

Rationale: consolidation buys nothing functionally today (measured
byte-parity), while A/B buy real coupling costs between two repos that
ship independently. The canonical-bytes boundary is the safety property
either way: any future swap is drop-in safe iff the pin test stays green.

### Safe-swap plan (when A is taken)

1. Pin test (option C) lands first and is green — this is the byte contract.
2. Extract `lucidota-cjson` with identical signatures (`canonical`,
   `canonical_any`, `hash_record`); its test suite is the pin test verbatim.
3. Swap ONE repo (canon first — smaller surface), re-run pin + full suites.
4. Swap the other. Green pin test at each step = byte-safe by construction.
5. Update canon's `invariants.json` line citations to the new home.
6. Unify the error-message noun ("records" → pick one; the string is not
   hashed, so this is cosmetic but ends the last behavioral delta).

## 4. Decision required

**DECIDED — driver decision 2026-10-08 (ledger seq 1519): option C ADOPTED;
option A DEFERRED pending a crate-distribution story.**

## 5. Implementation (wave-26 lane cjson-pin-ci, 2026-10-08)

Option C is pinned as follows:

- **Probe crate** `proof-ledger/rs/probe-cjson-pin/` (committed): two bins.
  `cjson-diff` runs the 21-case + `hash_record` differential between
  `canon::cjson` and `pl::canon`, exits 1 on ANY divergence (ERR-vs-ERR
  counts as agree — error strings are cosmetic, never hashed).
  `cjson-emit` is the cross-language half: stdin JSON lines →
  `pl::canon::canonical` bytes, for comparison against the Python port.
- **CI driver** `proof-ledger/rs/ci/cjson-pin.py` (committed): builds the
  probe, runs the Rust/Rust differential, then compares
  `compute/envelope.py::canonical` against `pl::canon` byte-for-byte over
  18 object-top-level parity vectors. Exit 0 = all agree.
- **Known-divergence list**: divergences that are deliberate contract state
  (not drift) are asserted by name with an owner; a listed case that stops
  diverging fails the pin as STALE so the list can never go silently stale.
- **Nightly**: `proof-ledger/rust-nightly.sh` runs `ci/cjson-pin.py` (the
  campaign's CI); the rust-nightly cron body records it.

### Live contract catch (2026-10-08)

The pin caught a REAL divergence on its first run: the in-flight
`pl-ximpl-1` lane added the i64-range rejection (`"canonical: integer
outside i64 interop range"`, PL-REQ-019/XIMPL-2) to `pl::canon`, while
`canon::cjson` still accepts u64-beyond-i64. The wave-21 differential
predates that change, so its "21/21 AGREE" no longer holds. The u64 case
is carried as a KNOWN-PENDING divergence (owner: pl-ximpl-1/driver) until
`canon` is aligned or the contract is amended. This is option C working
as designed: drift became a red signal instead of a silent hazard.

**DRIVER / operator call.** Consolidation crosses repo boundaries; no
contract changes (bytes are identical), so this is a coupling-vs-smell
judgment, not a correctness fix. If the operator wants A or B now, it
becomes an implementation lane; if C, the next lane writes the pin test
into CI.
