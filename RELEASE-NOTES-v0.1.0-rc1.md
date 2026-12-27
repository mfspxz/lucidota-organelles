# Lucidota v0.1.0-rc1 — Developer Preview

Governed, composable Rust execution runtime: typed capabilities assembled
into compositions, verified before execution, unauthorized execution refused
with receipted denials. Developer Preview — not a turnkey enterprise platform.
Trust enrollment, full transport parity, and crash consistency are incomplete
and named in COVERAGE.md.

## Proven (receipts, not roadmap)
Coverage ledger: `coverage-ledger.json` (machine-readable, pin c4c994c,
content_hash in file). Sections overlap — never sum.
- membrane-op: 710/726 PROVEN, 5 UNKNOWN, 11 BLOCKED
- organelle-crate: 190/228 PROVEN, 10 UNKNOWN, 28 BLOCKED
- registry-capability: 99/345 PROVEN, 33 UNKNOWN, 213 BLOCKED
- algo: 134/336 PROVEN, 84 UNKNOWN, 118 BLOCKED
PROVEN = production-invocation receipt exists. The runtime refuses to
authorize outside the proven/granted set; denials are receipted.
Review-cited "240/271" and commit "9f6fcfb" were not found in this estate
(94 repos searched 2026-12-27) and are NOT claimed here.

## Install / prove it
See INSTALL.md. Examples: `examples/run-examples.sh` (6 compositions).
Unauthorized-refusal and restart/recovery proofs: see ACCEPTANCE.md.

## Licence
Dual: free read/build/modify/share, no commercial use (LICENCE.md, draft
pending operator ratification of bracketed terms) + commercial licence from
Zachary Cameron (LICENCE-COMMERCIAL.md). In-tree MIT LICENSE predates the
dual decision; do not rely on it for commercial use.

## Satellites
Monorepo boundary: this repo is the release unit. Satellites (exchange,
compute, watchtower, CivicOS, etc.) stay separate repos pinned by interface
(manifest schema, MCP/REST/Unix surfaces), not vendored here.
