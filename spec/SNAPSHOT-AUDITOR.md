# Snapshot for auditor — 2026-12-23
Standalone: ~/workspace/cute-city-core-2026-12-23
Production: ~/workspace/organelles/crates/{ontology-core,receipt-choke,workflow-organelle,organelle-mcp}
  + ~/workspace/organelles/{presets,spec}/ ; Cargo.toml members added, Cargo.lock updated, uncommitted.
Tests 34/34 offline both places. Bench n=20,000 MCP frames 45,043/s release.
Clippy 3 warnings. Zero external deps. One sha256, one EpistemicState.
JSON-RPC strict, promote_unverified -32001, notifications silent.
UNKNOWN: durable crash-resume, DSSE signing, coverage fuzz, Cedar proofs,
planned crates manifest-parser/policy-cedar/crypto-provider/durable-ledger (spec only),
NIM lanes 1/3/4 pending. Hash manifest in zip listing; verify sha256sum.
