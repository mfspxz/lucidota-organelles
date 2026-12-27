# Lucidota Organelles — Jan 1 2027 monorepo release (freeze-rehearsal snapshot)

Source commit: `c4c994c7b3fd954c88f5fac4ce2484026fe5b607` (2026-12-27T13:56:40+00:00), 1505 tracked files, 228 crate dirs under `crates/`.
Built deterministically from `git archive c4c994c` + overlay files in `MANIFEST.sha256`.
Working-tree changes not in the pin are NOT in this snapshot. This is a rehearsal
snapshot, not a public release.

## Licence — dual licence (operator decision 2026-12-27)

Zack's code is **dual-licensed**:
1. **Free licence:** read / build / modify / share freely. **No commercial use.**
   ('Commercial' scope is the operator's to define.) Full text: `LICENCE-OPERATOR.md`.
2. **Commercial licence:** available from Zack (Zachary Cameron) — terms and
   pricing are his to set; contact him before any commercial use. No commercial
   rights are granted by this bundle itself.

Licence audit 2026-12-27 (`LICENCE-AUDIT-2026-12-27.md` in this bundle):
**no third-party source is vendored in-tree** — all 6 in-tree MIT `LICENSE`
files are © 2026 Zachary Cameron (root + fabric-{dispatch,quota,registry,
types} + pl, snapshot-imported from Zack's own repos); the one Apache-2.0
`LICENSE` (`crates/graphapp/`) covers Zack's own crate (fold-in decision
open). Dual-licence drafts ship in this bundle: `LICENCE.md`,
`LICENCE-COMMERCIAL.md`, `THIRD-PARTY-NOTICES.md`,
`DECISION-SHEET-commercial-licence.md` — DRAFTS, bracketed items are Zack's
to set, not in force until he ratifies and they replace the in-tree MIT
`LICENSE` in a release. Do not rely on the MIT text for commercial use of
Zack's code. Build-time crates.io dependencies are not shipped here and
keep their own licences.

## Cross-platform artifacts — NOT in this bundle (named exclusion)

This is a source bundle. Prebuilt binaries exist separately in the estate
(cross-platform-release/, wave5-android/) but were built at older commits,
were NOT rebuilt at this pin, and are excluded here: Linux e2e-consumer
(built+ran, PROVEN at its older pin); Windows canonical .exe (built,
LockFileEx wired, run UNKNOWN — no wine/Windows host); Android DEBUG APK
(debug-signed only, no release signing key, install/run UNKNOWN). Do not
treat any of them as artifacts of this pin. Includes canon deploy_issue
latency fix 35b5349 (ancestor of pin; wave5 05761bd bundle predated it).

## Honest coverage (generated from the frozen capability list, not hand-typed)

Source: `CAPABILITIES.md` in this snapshot (content_hash `a373b1755935be17796b405dea0ee5b14ae0070044aa97044c0b429bca540962`).
Live profiles at pin: full36=199 codons, mcp13=13 codons; manifest crates parsed=202.
Sections overlap (an op, its crate, its registry rows are the same capability at
different grains) — **never sum sections into one capability count**.
PROVEN = production-invocation receipt only; tests/existence never promote.
Receipt chains are CHAIN-CONSISTENT (unsigned) unless anchored with an operator
key — unsigned is never PROVEN.

| section | total | PROVEN | UNKNOWN | BLOCKED |
|---|---:|---:|---:|---:|
| algo | 336 | 134 | 84 | 118 |
| gpt-order | 9 | 0 | 0 | 9 |
| membrane-op | 726 | 710 | 5 | 11 |
| organelle-crate | 228 | 190 | 10 | 28 |
| rea | 56 | 0 | 53 | 3 |
| registry-capability | 345 | 99 | 33 | 213 |
| **all sections (overlapping, arithmetic only)** | 1700 | 1133 | 185 | 382 |

## Build (clean machine)

Prereqs: Rust toolchain (verified rustc 1.99.0; recent stable UNPROVEN, no toolchain
pin ships), python3, curl, openssl (examples only). `Cargo.lock` pins 579
packages, 351 from crates.io — first build needs network or a pre-populated
cargo cache. Tree ships `.cargo/config.toml` offline=true; override on clean machine:

```bash
cargo build --locked -j1 --config net.offline=false \
  -p e2e-consumer -p surface-rest -p surface-unix
```

## Run the functional examples (6 chains, real invocation)

```bash
bash examples/run-examples.sh
```

Builds bins if missing, throwaway dev-only keys in scratch (never operator keys),
starts organelle-rest (full36) + organelle-unix, runs 6 chains via e2e-consumer:
seal-doc, code-graph, wreck-lifecycle (unix), geo-stats, dedup-claim,
search-fingerprint-belief (tg/sx/ds); cn also carries context_receipt/deploy_issue/deploy_verify (registry rows 73/74). Fail-closed. See examples/README.md,
INSTALL.md, COVERAGE.md.

## Verify this snapshot

```bash
sha256sum -c MANIFEST.sha256
```
