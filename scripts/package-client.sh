#!/usr/bin/env bash
# Build four public client binaries from one clean, locked Linux checkout.
set -euo pipefail
cd "$(dirname "$0")/.."
host=$(rustc -vV | sed -n 's/^host: //p')
[[ "$host" == x86_64-unknown-linux-gnu ]]
rev=$(git rev-parse HEAD)
[[ "$rev" == "${GITHUB_SHA:-$rev}" ]]
git diff --exit-code HEAD -- Cargo.lock Cargo.toml crates .cargo scripts fixtures
out=$(mkdir -p "${1:?output directory required}" && cd "$1" && pwd)
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
name="lucidota-v0.1.0-rc2-$host"
dir="$stage/$name"
mkdir -p "$dir/bin"
cargo build --locked --offline -j 1 --release --bins \
    -p surface-mcp -p surface-unix -p surface-rest -p e2e-consumer \
    --message-format=json-render-diagnostics > "$stage/build.jsonl"
for bin in organelle-mcp-stdio organelle-unix organelle-rest e2e-consumer; do
    path=$(jq -ers --arg bin "$bin" '
        [.[] | select(.reason=="compiler-artifact" and .target.name==$bin)
        | .executable | strings] | if length == 1 then .[0] else error("binary missing or ambiguous") end' "$stage/build.jsonl")
    install -m 755 "$path" "$dir/bin/$bin"
done
cp LICENSE README.md Cargo.lock "$dir/"
install -Dm644 docs/CHAT-TURNS.md "$dir/docs/CHAT-TURNS.md"
for license in crates/*/LICENSE; do
    install -Dm644 "$license" "$dir/licenses/$license"
done
printf 'commit %s\ntree %s\n' "$rev" "$(git rev-parse 'HEAD^{tree}')" > "$dir/SOURCE"
rustc -vV >> "$dir/SOURCE"
cargo -V >> "$dir/SOURCE"
(cd "$dir" && sha256sum bin/* Cargo.lock LICENSE licenses/crates/*/LICENSE README.md docs/CHAT-TURNS.md SOURCE > SHA256SUMS)
tar -C "$stage" -czf "$out/$name.tar.gz" "$name"
mkdir "$stage/extracted"
tar -C "$stage/extracted" -xzf "$out/$name.tar.gz"
cd "$stage/extracted/$name"
sha256sum -c SHA256SUMS
mkdir "$stage/state"
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize"}' \
    '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}' \
    '{"jsonrpc":"2.0","id":3,"method":"ping"}' | \
    timeout 30 env -i ORGANELLE_PROFILE=full36 ORGANELLE_EGRESS_ALLOWLIST=none \
    ORGANELLE_PL_LEDGER="$stage/state/ledger.jsonl" \
    ORGANELLE_WRITE_ROOTS="$stage/state" ORGANELLE_RECEIPT_LOG="$stage/state/receipts" \
    ORGANELLE_EFFECT_LOG="$stage/state/effects" ORGANELLE_REPLAY_LOG="$stage/state/replay" \
    NOTIFY_OUTBOX="$stage/state/outbox" FILE_CAS_DIR="$stage/state/cas" \
    ./bin/organelle-mcp-stdio | jq -es '
      map(.id)==[1,2,3] and .[0].result.serverInfo.name=="parkwreck-organelle-host" and
      .[1].error.code == -32001 and (.[1]|has("result")|not) and .[2].result=={}'
cp SOURCE "$out/SOURCE"
(cd "$out" && sha256sum "$name.tar.gz" SOURCE > SHA256SUMS && sha256sum -c SHA256SUMS)
