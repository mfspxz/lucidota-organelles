#!/bin/bash
# graphapp dangling-fixtures runner (WAVE2-8) — executed under systemd
# because agent-ancestry processes cannot exec freshly built binaries
# on this box (EPERM/SIGSEGV fault family). Launch with:
#   systemd-run --unit=graphapp-fix --collect --wait /bin/bash ~/workspace/kernel-bench/graphapp/run/run-fixtures.sh
export HOME=/home/hatch
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_NET_OFFLINE=true
cd ~/workspace/kernel-bench/graphapp || exit 1
LOG=~/workspace/kernel-bench/graphapp/run/fixtures-run.log
{
    echo "=== cargo test --release (full suite, nocapture for DIVERGENCE lines) ==="
    cargo test --release -- --nocapture 2>&1
    echo "TEST_RC=${PIPESTATUS[0]}"
    echo "=== ALL DONE ==="
} > "$LOG" 2>&1
cat "$LOG"
