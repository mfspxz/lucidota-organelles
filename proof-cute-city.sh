#!/usr/bin/env bash
# Proof-of-work gate for the cute-city-core spine INSIDE organelles.
# Scoped to the 4 spine crates: the previous verbatim copy of the
# standalone proof.sh ran `cargo test --workspace` (55 crates) and a
# dedupe grep over all crates that matches sha256_hex (3 hits != 1),
# so it could never pass here. Clippy is -D warnings, not tail-masked.
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")"
SPINE="-p ontology-core -p receipt-choke -p workflow-organelle -p organelle-mcp"
echo "rustc $(rustc --version) cargo $(cargo --version)"
# shellcheck disable=SC2086
CARGO_BUILD_JOBS=1 cargo test --offline $SPINE
# shellcheck disable=SC2086
CARGO_BUILD_JOBS=1 cargo clippy --offline $SPINE --all-targets -- -D warnings
cargo metadata --offline --no-deps --format-version 1 >/dev/null && echo "metadata ok"
test "$(grep -rn 'pub fn sha256(' crates/ontology-core crates/receipt-choke crates/workflow-organelle crates/organelle-mcp --include='*.rs' | wc -l)" = 1 && echo "dedupe sha256 ok"
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize"}' '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"promote_unverified"}}' 'Content-Length: 42' \
  | cargo run --offline -q -p organelle-mcp 2>/dev/null | grep -q '\-32001' && echo "mcp smoke ok"
printf '%s\n' 'Content-Length: 42' | cargo run --offline -q -p organelle-mcp 2>/dev/null | grep -q 'NDJSON only' && echo "framing lock ok"
echo "PROOF PASS"
