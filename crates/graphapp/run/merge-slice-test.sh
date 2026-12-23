#!/bin/bash
# MERGE-SLICE-1 test run — full graphapp suite under systemd ancestry.
export HOME=/home/hatch
export PATH="$HOME/.cargo/bin:$PATH"
cd ~/workspace/kernel-bench/graphapp || exit 1
cargo test 2>&1 | tee run/merge-slice-test.log
echo "TEST_RC=${PIPESTATUS[0]}"
