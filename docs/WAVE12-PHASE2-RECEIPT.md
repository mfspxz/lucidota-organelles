# Wave12 Phase2 receipt — client boundary build/boot/test

Claims **UNKNOWN**, release **HOLD**, `REQUEST_COMPLETION_REVIEW`.
Internal runner only; no independent reproduction. A PASS here is
evidence about this composition under these runs, not a product claim.

- Branch: `client/wave7-wave8-order17-2026-12-27`
- Phase1 base: `0dd0d0a4736f4ba788aed77d8b6a8e01772b6b5f`
  (proprietary-wreck boundary, Full36 215 client / 218 estate labelled)
- Run: 2026-12-28T01:08–01:25Z, cargo/rustc 1.99.0, `-j1`, `--offline`

## Build

`cargo build --offline -j1 -p e2e-consumer -p surface-rest -p surface-unix -p surface-mcp`
— PASS, exit 0, 11m27s (warnings only, pre-existing dead-code).

## Scoped tests

`cargo test --offline -j1 --no-fail-fast -p organelle-composition
-p surface-rest -p surface-unix -p surface-mcp -p e2e-consumer`

First run: boundary-caused failure only —
`surface-mcp nim296_full36_wire_e2e`: "codon ts registered in Full36"
(row 37 assumed estate registration in a client build).

Fix (boundary labelling only, this commit): MCP + REST Full36 wire
tests derive client vs estate from the wire itself. Client build
(215 labelled codons): wg/wp/ts asserted absent, ts call asserted
denied (MCP unknown-tool -32602; REST receipted Denied
"unknown organelle codon ts"), row-37 case skipped with explicit
estate-only (218) label, no wg/wp/ts receipts in the MCP chain.
Estate build (218): row 37 runs in full, unchanged. REST codon
check uses the exact manifest `codon` field, not substring (other
fields carry a quoted "ts"). e2e `wp` cases are fixture-manifest
preflight refusals, not boundary registration — untouched, passing.

Final scoped run: **163 passed, 0 failed, 0 ignored** (33 suites).
No other failing traces in scope; nothing else fixed or frozen here.

## Boot smoke (full36, throwaway all-zero keys, temp roots)

- MCP stdio: initialize OK; `truth-store.upsert` → -32602 unknown
  tool; stderr: "proprietary-wreck OFF (client build): wg/wp/ts
  unavailable/DENY … Full36 registers 215 client codons (estate
  denominator 218); supplied wreck_seal_key unused".
  (`tools/list` without a grant returns 0 tools — grant-filtered.)
- REST: `GET /api/organelles` → 215 organelles, 215 distinct
  codons, wg/wp/ts absent; same startup line; ts call denied
  (malformed-grant in smoke, unknown-codon with grant in tests).
- Unix: socket mode 0600, listening, same startup line;
  grant-less calls receipted Denied.

## Order17 bench

Adapter rebuild: sha256
`820c4bd2abcc9764cdcac8e804898425cde3dec07ee80c62732a8ba9f00d94d8`
(identical to wave10 receipt; adapter crates unchanged by boundary).
`cargo run --offline -j1` in `order17-bench/` — exit 0:
shipped-candidate 14/14 PASS, lucidota-path 14/14, naive 3/13,
negative controls 7/7, cheaters 4/4 caught. Bench cargo test 3/3,
adapter cargo test 2/2. Bench-generated trace files restored to
HEAD after capture; not part of this commit.

## Secret scan

Pattern scans over the diff and tracked tree (GitHub/AWS/Slack
token shapes, private-key headers, `key/secret/password = "…"`
assignments, secret filenames): no hits. `crates/fabric-registry/
src/credentials.rs` is source code, not a credential file.
No gitleaks/trufflehog/detect-secrets installed — scanner-grade
scan UNKNOWN.

## UNKNOWN / frozen / not conflated

- Estate build (`proprietary-wreck` on, private overlay): NOT
  built or tested here; estate row-37 path preserved by construction,
  unproven in this run.
- Full workspace test suite: not run (scoped only).
- Stranger bundle `c4c994c` RunA/B build+examples PASS and
  equivalence `hostile_matrix` FAIL frozen 2/2 are separate
  artifacts — not this client tip, not re-run, not conflated.
- Claims UNKNOWN, HOLD, `REQUEST_COMPLETION_REVIEW`.
