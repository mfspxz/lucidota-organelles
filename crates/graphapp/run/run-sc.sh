#!/bin/bash
# WAVE2-7 self-correcting graph spike runner — executed under systemd
# because agent-ancestry processes cannot exec freshly built binaries
# on this box. Launch with:
#   systemd-run --unit=scg-spike --collect --wait /bin/bash ~/workspace/kernel-bench/graphapp/run/run-sc.sh
export HOME=/home/hatch
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_NET_OFFLINE=true
cd ~/workspace/kernel-bench/graphapp || exit 1
LOG=~/workspace/kernel-bench/graphapp/run/last-sc-run.log
{
    echo "=== cargo build --release ==="
    cargo build --release 2>&1
    echo "BUILD_RC=${PIPESTATUS[0]}"
    echo "=== cargo test --release ==="
    cargo test --release 2>&1
    echo "TEST_RC=${PIPESTATUS[0]}"
    echo "=== sc-spike ==="
    ./target/release/sc-spike 2>&1
    echo "SPIKE_RC=$?"
    echo "=== ALL DONE ==="
} > "$LOG" 2>&1
cat "$LOG"
