#!/usr/bin/env bash
# Use the executable reported by Cargo, including non-default target directories.
set -euo pipefail
cd "$(dirname "$0")/../order17-bench"
adapter=$(cargo build --offline --locked -j 1 --manifest-path shipped-adapter/Cargo.toml \
    --message-format=json-render-diagnostics | jq -ers '
    [.[] | select(.reason=="compiler-artifact" and .target.name=="order17-shipped-adapter")
    | .executable | strings] | if length == 1 then .[0] else error("expected one adapter") end')
test -x "$adapter"
ORDER17_SHIPPED_ADAPTER="$adapter" cargo run --locked --offline -j 1
jq -e '.instruments_ok == true and .negative_controls_detected == 7 and
       .negative_controls_total == 7 and .cheaters_caught == 4 and
       .shipped_candidate_total == 14 and .shipped_candidate_pass == 14' traces/summary.json
