#!/usr/bin/env bash
# Wargod gates verifier. Receipt is sha256-bound; HOLD until external reproduction.
set -uo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
TARGET="${CARGO_TARGET_DIR:-$HOME/workspace/wargod-target}"
mkdir -p "$TARGET"
LOG="$(mktemp)"; FAIL=0
run(){ echo "== $* ==" | tee -a "$LOG"; "$@" >>"$LOG" 2>&1; rc=$?; echo "exit=$rc" | tee -a "$LOG"; [ $rc -ne 0 ] && FAIL=1; return 0; }
echo "commit=$(git rev-parse HEAD 2>/dev/null || echo UNKNOWN)" | tee -a "$LOG"
run cargo fmt --all -- --check
run cargo clippy --workspace --all-targets --locked --offline -- -D warnings
run cargo check --workspace --all-targets --locked --offline
export PL_SIG_KEY="${PL_SIG_KEY:-$(mktemp)}"
[ -s "$PL_SIG_KEY" ] || printf '%s' '000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f' > "$PL_SIG_KEY"
run cargo test --locked --offline -p organelle-host --test fail_closed --test grant_confinement --test receipt_omission_sweep
run cargo test --locked --offline -p organelle-equivalence --test comparator_mutation --test hostile_matrix
run cargo test --locked --offline -p pl --test wsign_guard_stress --test checkpoint_ed25519 --test durability
run cargo test --workspace --locked --offline
run cargo build --locked --offline --manifest-path order17-bench/shipped-adapter/Cargo.toml
run bash -c 'cd order17-bench && cargo run --locked --offline'
echo "sha256_handrolled_copies=$(grep -rl '0x428a2f98' crates --include='*.rs' | wc -l) (expect 1: ontology-core)" | tee -a "$LOG"
echo "tracked_logs=$(git ls-files '*.log' | grep -c graphapp/run || true) graphapp-run (expect 0)" | tee -a "$LOG"
for f in crates/guardwire-graph/src/bin/dispatcher.rs crates/organelle-host/src/lib.rs crates/organelle-typed/src/lib.rs crates/graphapp/src/merge.rs; do echo "godfile $f $(wc -c <"$f")" | tee -a "$LOG"; done
echo "RESULT fail=$FAIL HOLD REQUEST_COMPLETION_REVIEW" | tee -a "$LOG"
sha256sum "$LOG" | tee wargod-receipt.sha256
cp "$LOG" wargod-receipt.log
exit $FAIL
