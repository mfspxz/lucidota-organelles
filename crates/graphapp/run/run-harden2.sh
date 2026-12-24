#!/bin/bash
export HOME=/home/hatch
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_NET_OFFLINE=true
LOG=~/workspace/kernel-bench/graphapp/run/harden-run2.log
{
    cd ~/workspace/kernel-bench/graphapp || exit 1
    echo "=== cargo test --release ==="
    cargo test --release -- --nocapture 2>&1
    echo "TEST_RC=${PIPESTATUS[0]}"
    echo "=== graphapp-bench ==="
    ./target/release/graphapp-bench 2>&1
    echo "BENCH_RC=$?"
    echo "=== ALL DONE ==="
} > "$LOG" 2>&1
cat "$LOG"
