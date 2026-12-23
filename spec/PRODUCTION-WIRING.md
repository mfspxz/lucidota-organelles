# Production wiring spec — cute-city-core (MD only, 2026-12-23)

## Strict JSON-RPC (organelle-mcp, stdio)
- Transport: newline-delimited JSON-RPC 2.0 on stdin/stdout. Stdout is
  frames ONLY; all diagnostics to stderr. One frame per line, flushed.
- Parsing is structural (strict JSON parser, depth cap 64, trailing
  bytes rejected). Substring dispatch is DISPROVEN/forbidden: a tool name
  inside a string argument cannot dispatch (regression test).
- `id` preserved verbatim (string or number). Notifications (no `id`)
  get NO response and mutate nothing.
- Errors: parse `-32700` (id null), invalid request `-32600`,
  method/tool not found `-32601`, invalid params `-32602`,
  promote_unverified `-32001` FORBIDDEN.
- Methods: `initialize` (protocolVersion 2025-06-18), `ping`,
  `tools/list`, `tools/call` {`evaluate_preset`, `preset_list`}.
  `evaluate_preset` calls the real `workflow_organelle::evaluate_preset`;
  verdict PASS/FAIL/QUARANTINED + reasons + schema_identity returned.
  No tool promotes UNKNOWN; the deterministic judge is outside MCP.

## NIM roles (bounded, quarantined)
- ATTACKER: NIM mutates inputs/envelopes, proposes exploits. No writes.
- MUTATOR: NIM proposes patches as data. No writes.
- JUDGE: deterministic Rust only (`cargo test --workspace --offline`,
  preset evaluator, receipt chain). Only judge promotes.
- Bounds: max_depth 3 (hard cap 4 in preset parser), call budget per
  preset, content-hash cycle breaker, quarantine-by-default staging,
  stop after 2 hops with zero new falsifications.
- Every NIM finding is UNKNOWN until reproduced by a deterministic test;
  killed exploits graduate into the ratchet/regression corpus.
- Granular lanes this build: MCP framing, workspace/dedupe, upstream
  gaps, receipt/cwd — findings folded into README, models named there.

## Cutover sequence
1. Freeze: hash current crate zips; originals untouched.
2. Workspace builds offline: `CARGO_BUILD_JOBS=1 cargo test --workspace --offline`
   (34 tests, 2026-12-23). Zero external deps; `cargo fetch` is a no-op need.
3. Dedupe proof: exactly one `pub fn sha256` in workspace
   (ontology-core); receipt-choke/workflow re-export.
4. MCP smoke: initialize → notification (silent) → tools/list →
   evaluate_preset QUARANTINED on cap breach → promote_unverified
   -32001 → malformed -32700. Stdout frames only, stderr logs.
5. Presets: `presets/presets_v1.toml` parsed by strict validator;
   loosened floors / dial≠100 / depth>4 / unknown keys reject.
6. Shadow: run organelle-mcp beside existing lanes read-only;
   compare verdicts, ledger divergences, no promotion path enabled.
7. Cutover: point clients at organelle-mcp; old per-crate dirs become
   DEPRECATED_SHADOW (kept, diff-receipted, never silently merged).
8. Rollback: clients back to prior binaries; receipt chain head and
   corpus are content-addressed, so rollback loses no lineage.
9. Post-cutover gates still UNKNOWN until measured: durable crash-resume,
   DSSE signing/Rekor, coverage-guided fuzz, Cedar-grade policy proofs.
   See spec/UPSTREAM-GAPS.md — vendor refs only, no mixed build graphs.
