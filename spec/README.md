# cute-city-core — unified Rust core (2026-12-23)

Workspace resolver="3", edition 2024, zero external deps, offline.
Crates: ontology-core (single SHA-256/hex + EpistemicState),
receipt-choke (quarantine, hash chain, atomic_write temp+fsync+rename),
workflow-organelle (DialPresetV1 evaluator, bidir compiler, ratchet,
zoom, drift, DSSE stub, presets TOML strict parser),
organelle-mcp (MCP stdio JSON-RPC, strict parser, stdout frames only).

Production integration: same 4 crates + presets/ + spec/ copied into
~/workspace/organelles (production spine, 51 crates, surface-mcp) as
workspace members; 34/34 tests pass there and standalone.
Original per-crate dirs untouched.

Verify:
  CARGO_BUILD_JOBS=1 cargo test --workspace --offline   # 34 tests
  printf frames | cargo run --offline -p organelle-mcp  # stderr logs
Bench: evaluate_preset MCP release n=20,000 frames 0.444s 45,043/s.
Clippy: 3 warnings workflow-organelle (collapsible_if, manual_checked_ops) — findings, not passes.
Metadata packages: ontology-core, receipt-choke, workflow-organelle, organelle-mcp.

Specs: spec/PRODUCTION-WIRING.md, spec/UPSTREAM-GAPS.md,
spec/PRODUCTION-SPEC-V1.md, spec/SNAPSHOT-AUDITOR.md.
Presets: presets/presets_v1.toml (data only, floors tighten never loosen).

NIM granular lanes: lane2 GLM-5.3-Flash done (reasoning-truncated,
findings: feature unification, MSRV resolver, offline!=sandboxed,
dedupe illusion, SHA domain-separation/canonical-serialization/MAC
misuse, TOML unknown-fields/DoS, ratchet bypass + no correction path).
Our parser already rejects unknown TOML keys; domain separation exists
in receipt-schema identity, raw sha256 API remains a named risk.
Lanes 1/3/4 pending at packaging — UNKNOWN, not claimed.
