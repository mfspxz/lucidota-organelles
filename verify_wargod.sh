#!/usr/bin/env bash
# Wargod gates verifier. Receipt is sha256-bound; HOLD until external reproduction.
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 CARGO_NET_OFFLINE=true
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
umask 077
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir "$tmp/canon"
export CANON_DIR="$tmp/canon"
files=(constitution.jsonl contracts.jsonl decisions.jsonl supersessions.jsonl)
for file in "${files[@]}"; do
    [[ -f "fixtures/canon/$file" && ! -L "fixtures/canon/$file" ]]
    cp -- "fixtures/canon/$file" "$CANON_DIR/"
done
pin=$(cd "$CANON_DIR" && sha256sum "${files[@]}" | sha256sum | cut -d ' ' -f1)
[[ "$pin" == 1fd00d6a38919df0cbd1e36c0eb85a429da0c2248fa368a851a3798e308f1896 ]]
LOG="$tmp/run.log"
FAIL=0
run(){ echo "== $* ==" | tee -a "$LOG"; local rc=0; "$@" >>"$LOG" 2>&1 || rc=$?; echo "exit=$rc" | tee -a "$LOG"; [ $rc -ne 0 ] && FAIL=1; return 0; }
echo "commit=$(git rev-parse HEAD 2>/dev/null || echo UNKNOWN)" | tee -a "$LOG"
run cargo fmt --all -- --check
run cargo clippy --workspace --all-targets --locked --offline -- -D warnings
run cargo check --workspace --all-targets --locked --offline
export PL_SIG_KEY="$tmp/PL_SIG_KEY.test"
[ -s "$PL_SIG_KEY" ] || printf '%s' '000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f' > "$PL_SIG_KEY"
run cargo test --locked --offline -p organelle-host --test fail_closed --test grant_confinement --test receipt_omission_sweep
run cargo test --locked --offline -p organelle-equivalence --test comparator_mutation --test hostile_matrix
run cargo test --locked --offline -p pl --test wsign_guard_stress --test checkpoint_ed25519 --test durability
run cargo test --workspace --locked --offline
run ./scripts/check-order17.sh
echo "sha256_handrolled_copies=$(grep -rl '0x428a2f98' crates --include='*.rs' | wc -l) (expect 1: ontology-core)" | tee -a "$LOG"
echo "tracked_logs=$(git ls-files '*.log' | grep -c graphapp/run || true) graphapp-run (expect 0)" | tee -a "$LOG"
for f in crates/guardwire-graph/src/bin/dispatcher.rs crates/organelle-host/src/lib.rs crates/organelle-typed/src/lib.rs crates/graphapp/src/merge.rs; do echo "godfile $f $(wc -c <"$f")" | tee -a "$LOG"; done
echo "RESULT fail=$FAIL HOLD REQUEST_COMPLETION_REVIEW" | tee -a "$LOG"
cp "$LOG" wargod-receipt.log
sha256sum wargod-receipt.log | tee wargod-receipt.sha256
exit $FAIL
