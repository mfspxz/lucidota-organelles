#!/usr/bin/env bash
# Workflow now lives in organelle-composition. surface-mcp owns its stdio transport.
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=1
command -v jq >/dev/null
proof=$(mktemp -d)
trap 'rm -rf -- "$proof"' EXIT
spine=(-p ontology-core -p receipt-choke -p workflow-organelle -p organelle-composition -p surface-mcp)
flags=(--offline --locked -j 1)

rustc --version
cargo --version
cargo metadata --offline --locked --no-deps --format-version 1 >/dev/null
cargo test "${flags[@]}" "${spine[@]}" -- --format pretty | tee "$proof/tests.log"
# The real wf operation must succeed and its forbidden promotion must fail.
# An unknown-tool response alone cannot show that the host enforces this.
grep -Fxq 'test workflow::tests::evaluate_preset_and_list_through_host_with_receipts ... ok' "$proof/tests.log"
if grep -Eq '^test result: .* [1-9][0-9]* (ignored|filtered out)' "$proof/tests.log"; then
    echo 'proof requires unfiltered tests and no ignored cases' >&2
    exit 1
fi
cargo clippy "${flags[@]}" "${spine[@]}" --all-targets -- -D warnings

# Include the implementation owner in the invariant. Missing paths and grep
# errors must also block the proof, even when another crate still matches.
definitions=$(grep -rH --include='*.rs' -E '^[[:space:]]*pub[[:space:]]+fn[[:space:]]+sha256[[:space:]]*\(' \
    crates/{ontology-core,receipt-choke,workflow-organelle,organelle-composition,surface-mcp})
if [[ $definitions != crates/ontology-core/src/lib.rs:* || $definitions == *$'\n'* ]]; then
    echo 'expected exactly one public sha256 definition owned by ontology-core' >&2
    exit 1
fi
echo 'dedupe sha256 ok'

# Read Cargo's actual path, including custom target directories. No inherited
# operator grants, write roots or egress policy may influence the child.
binary=$(cargo build "${flags[@]}" -p surface-mcp --bin organelle-mcp-stdio \
    --message-format=json-render-diagnostics | jq -ers '
    [.[] | select(.reason == "compiler-artifact" and .target.name == "organelle-mcp-stdio") |
      .executable | strings] | if length == 1 then .[0] else error("missing or ambiguous MCP binary") end')
serve() {
    timeout 30s env -i ORGANELLE_PROFILE=mcp13 ORGANELLE_EGRESS_ALLOWLIST=none \
    ORGANELLE_WRITE_ROOTS="$proof" ORGANELLE_RECEIPT_LOG="$proof/receipts.log" \
    ORGANELLE_EFFECT_LOG="$proof/effects.log" ORGANELLE_REPLAY_LOG="$proof/replay.log" \
    NOTIFY_OUTBOX="$proof/outbox" FILE_CAS_DIR="$proof/cas" \
    "$binary"
}
serve >"$proof/wire.jsonl" <<'INPUT'
{"jsonrpc":"2.0","id":1,"method":"initialize"}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"promote_unverified","arguments":{}}}
{"jsonrpc":"2.0","id":3,"method":"tools/list","params":{}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"kv-store.put","arguments":{"caller":"proof","key":"a","value":1}}}
Content-Length: 42
{"jsonrpc":"2.0","id":5,"method":"ping"}
INPUT

# Parse each NDJSON record separately. Require error-only replies for the
# unregistered tool, unauthenticated discovery and rejected header framing.
jq -Re -s '
    def refusal($code): has("error") and (has("result")|not) and .error.code == $code;
    split("\n") | if last == "" then .[:-1] else error("missing final newline") end |
    map(fromjson) |
    length == 6 and all(.[]; .jsonrpc == "2.0" and has("id")) and
    map(.id) == [1,2,3,4,null,5] and
    (.[0] | (has("error")|not) and .result.serverInfo.name == "parkwreck-organelle-host") and
    (.[1] | refusal(-32602) and .error.message == "unknown tool promote_unverified") and
    (.[2] | refusal(-32001) and .error.message == "tools/list requires a valid grant") and
    (.[3] | (has("error")|not) and .result.isError == true and
        (.result.content[0].text | startswith("Denied:")) and
        (.result.receipt | type == "string" and length > 0)) and
    (.[4] | refusal(-32700) and (.error.message | startswith("parse error:"))) and
    (.[5] | (has("error")|not) and .result == {})
' "$proof/wire.jsonl" >/dev/null
# Validate both returned receipt IDs against the durable chain after a real
# process restart. Check a contradictory claim fails for the expected reason.
first=$(jq -er 'select(.id == 4) | .result.receipt' "$proof/wire.jsonl")
serve >"$proof/restart.jsonl" <<'INPUT'
{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"kv-store.put","arguments":{"caller":"proof","key":"a","value":2}}}
INPUT
second=$(jq -ers 'if length == 1 and .[0].id == 6 and .[0].result.isError == true
  then .[0].result.receipt | strings else error("expected refusal after restart") end' "$proof/restart.jsonl")
[[ -n "$first" && -n "$second" && "$first" != "$second" ]]
verify=$(cargo build "${flags[@]}" -p e2e-consumer --bin e2e-consumer \
    --message-format=json-render-diagnostics | jq -ers '
    [.[] | select(.reason == "compiler-artifact" and .target.name == "e2e-consumer") |
      .executable | strings] | if length == 1 then .[0] else error("missing or ambiguous verifier") end')
for id in "$first" "$second"; do
    "$verify" verify --receipt-log "$proof/receipts.log" --receipt-id "$id" --codon kv --op put --verdict denied
done
if "$verify" verify --receipt-log "$proof/receipts.log" --receipt-id "$first" \
    --codon kv --op put --verdict ok >"$proof/contradiction.log"; then
    echo 'contradictory claim was accepted' >&2
    exit 1
fi
grep -F 'verdict Denied != claimed Ok' "$proof/contradiction.log"
sha256sum "$proof"/{wire.jsonl,restart.jsonl,receipts.log}
echo 'MCP refusal, denial receipt, framing recovery and restart ok'
echo 'PROOF PASS'
