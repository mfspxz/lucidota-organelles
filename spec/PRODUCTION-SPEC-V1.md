# Production spec v1 — cute-city-core in organelles spine (2026-12-23)

Production spine: `~/workspace/organelles` (51 crates pre-integration,
surface-mcp/rest/unix, organelle-host receipts, capability registry at
`~/workspace/capability-registry/registry.jsonl`). Integrated members:
ontology-core, receipt-choke, workflow-organelle, organelle-mcp +
presets/presets_v1.toml + spec/. Standalone mirror:
`~/workspace/cute-city-core-2026-12-23` (resolver=3, edition 2024).

## Planned crates (spec, NOT built — UNKNOWN until tests exist)
| Crate | Contract | Gate before merge |
|---|---|---|
| manifest-parser | Strict parse organelle manifests; unknown fields reject; Write/ExternalEffect without capability invalid | Differential vs organelle-manifest validator, fuzz corpus |
| policy-cedar | Cedar-shaped permit/forbid, forbid-overrides, implicit deny, NoDecision first-class; compile dial caps to typed checks | Truth-table exhaustive, no expression parser hand-roll without proof |
| crypto-provider | AlgId dispatch, Active/VerifyOnly/Revoked/Expired, quorum m-of-n distinct; UnsupportedAlg fail-closed until audited backend | Known-answer vectors, revoked_at/epoch/replay tests, no forgeable backend in prod profile |
| durable-ledger | Atomic temp+fsync+rename+dir-fsync append, hash chain, witness recompute, crash-resume from receipt head | Kill-mid-write recovery test, chain splice/replay rejection |

Vendor rule: Temporal/Cedar/ClusterFuzz/DSSE are spec refs only
(spec/UPSTREAM-GAPS.md); no mixed build graphs, no vendor crates.

## Gates (measured 2026-12-23)
- Tests: `CARGO_BUILD_JOBS=1 cargo test --workspace --offline` standalone
  34/34; in organelles spine `-p ontology-core -p receipt-choke
  -p workflow-organelle -p organelle-mcp` 34/34.
- Clippy/metadata: run before merge; warnings = findings, not passes.
  (Record exact command + output in snapshot; do not claim unrun.)
- Bench denominators: MCP evaluate_preset release, single process,
  n=20,000 frames, 0.444s, 45,043 frames/s, stderr 20,000 log lines.
  Box loaded; order-of-magnitude, not stable tail.
- Dedupe: one `pub fn sha256`, one `EpistemicState` in integrated crates.
- JSON-RPC: strict parse, id preserved, notifications silent,
  -32700/-32600/-32601/-32602/-32001, stdout frames only.
