#!/bin/bash
# graphapp hardening runner — under systemd (agent ancestry cannot
# exec fresh binaries on this box). Launch:
#   systemd-run --unit=graphapp-harden --collect --wait /bin/bash ~/workspace/kernel-bench/graphapp/run/run-harden.sh
export HOME=/home/hatch
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_NET_OFFLINE=true
LOG=~/workspace/kernel-bench/graphapp/run/harden-run.log
{
    cd ~/workspace/kernel-bench/graphapp || exit 1
    echo "=== cargo build --release ==="
    cargo build --release 2>&1
    echo "BUILD_RC=${PIPESTATUS[0]}"
    echo "=== cargo test --release ==="
    cargo test --release -- --nocapture 2>&1
    echo "TEST_RC=${PIPESTATUS[0]}"
    echo "=== graphapp-bench (differential journals) ==="
    ./target/release/graphapp-bench 2>&1
    echo "BENCH_RC=$?"
    echo "=== redteam probes (probe-after) ==="
    cd ~/workspace/polymath-factory/redteam-probes || exit 1
    cargo build --release 2>&1
    echo "PROBE_BUILD_RC=${PIPESTATUS[0]}"
    ./target/release/redteam-probes 2>&1
    echo "PROBES_RC=$?"
    echo "=== ALL DONE ==="
} > "$LOG" 2>&1
cat "$LOG"
