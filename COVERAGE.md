# Honest coverage — freeze-rehearsal snapshot c4c994c

Pinned: `c4c994c7b3fd954c88f5fac4ce2484026fe5b607` (2026-12-27T13:56:40+00:00). Numbers generated from `CAPABILITIES.md`
(content_hash `a373b1755935be17796b405dea0ee5b14ae0070044aa97044c0b429bca540962`), generated 2026-12-27 against this pin extract
(full36=199 codons; membrane-op row in table below).

Status law: PROVEN = production-invocation receipt only. UNKNOWN = no receipt
yet (not inferiority). BLOCKED = exact named blocker. Sections overlap — never sum.

| section | total | PROVEN | UNKNOWN | BLOCKED |
|---|---:|---:|---:|---:|
| algo | 336 | 134 | 84 | 118 |
| gpt-order | 9 | 0 | 0 | 9 |
| membrane-op | 726 | 710 | 5 | 11 |
| organelle-crate | 228 | 190 | 10 | 28 |
| rea | 56 | 0 | 53 | 3 |
| registry-capability | 345 | 99 | 33 | 213 |
| **all sections (overlapping, arithmetic only)** | 1700 | 1133 | 185 | 382 |

## What is NOT proven
- Full-workspace build/test NOT run in this rehearsal; only the 3 example bins
  (e2e-consumer, surface-rest, surface-unix) from a clean extract, offline.
- Stable-toolchain build UNPROVEN (rustc 1.99.0); no rust-toolchain pin.
- Registry acceptance/signing operator-gated; registry rows not closed by this snapshot.
- Receipt chains unsigned = CHAIN-CONSISTENT, never PROVEN.
- Clean-machine proof here = isolated dir + empty target on this VM with local
  cargo cache; a truly clean online machine still needs crates.io fetch
  (351 registry packages) — that path is documented, not executed here.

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
