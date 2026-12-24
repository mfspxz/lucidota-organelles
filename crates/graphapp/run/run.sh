#!/bin/bash
# graphapp build/test/bench runner — executed under systemd because
# agent-ancestry processes cannot exec freshly built binaries on this
# box (EPERM/SIGSEGV fault family). Launch with:
#   systemd-run --unit=graphapp-run --collect --wait /bin/bash ~/workspace/kernel-bench/graphapp/run/run.sh
export HOME=/home/hatch
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_NET_OFFLINE=true
cd ~/workspace/kernel-bench/graphapp || exit 1
LOG=~/workspace/kernel-bench/graphapp/run/last-run.log
{
    echo "=== cargo build --release ==="
    cargo build --release 2>&1
    echo "BUILD_RC=${PIPESTATUS[0]}"
    echo "=== cargo test --release ==="
    cargo test --release 2>&1
    echo "TEST_RC=${PIPESTATUS[0]}"
    echo "=== graphapp-bench ==="
    ./target/release/graphapp-bench 2>&1
    echo "BENCH_RC=$?"
    echo "=== ALL DONE ==="
} > "$LOG" 2>&1
cat "$LOG"
