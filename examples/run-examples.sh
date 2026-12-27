#!/usr/bin/env bash
# Functional examples: 6 real chains via e2e-consumer chain against real
# organelle-rest / organelle-unix bins (full36 profile). Dev-only throwaway
# keys are generated in the scratch dir — never operator keys, delete after.
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="$ROOT/target/debug"
WORK="${EXAMPLE_WORK:-$(mktemp -d "${TMPDIR:-/tmp}/organelle-examples.XXXXXX")}"
mkdir -p "$WORK/outbox" "$WORK/cas" "$WORK/host-rest" "$WORK/host-unix" "$WORK/templates"
cp "$ROOT/examples/templates/report.md" "$WORK/templates/"
echo "scratch: $WORK"

if [ ! -x "$BIN/e2e-consumer" ] || [ ! -x "$BIN/organelle-rest" ] || [ ! -x "$BIN/organelle-unix" ]; then
  echo "building bins (-j1, locked; online override for clean machines)..."
  (cd "$ROOT" && cargo build --locked -j1 --config net.offline=false \
     -p e2e-consumer -p surface-rest -p surface-unix) || exit 1
fi

# throwaway dev keys (64 hex), 600, scratch only
umask 077
openssl rand -hex 32 > "$WORK/dev-grant.key"
openssl rand -hex 32 > "$WORK/dev-seal.key"
export ORGANELLE_PROFILE=full36
export ORGANELLE_WRITE_ROOTS="$WORK"
export ORGANELLE_EGRESS_ALLOWLIST=none
export NOTIFY_OUTBOX="$WORK/outbox" FILE_CAS_DIR="$WORK/cas"
export ORGANELLE_PL_LEDGER="$WORK/pl-ledger.jsonl"
ORGANELLE_GRANT_KEY="$(cat "$WORK/dev-grant.key")"
WRECK_SEAL_KEY="$(cat "$WORK/dev-seal.key")"
export ORGANELLE_GRANT_KEY WRECK_SEAL_KEY
PORT="${EXAMPLE_PORT:-18742}"

for ex in example1-seal-doc example2-code-graph example3-wreck-lifecycle example4-geo-stats example5-dedup-claim example6-search-fingerprint-belief; do
  # python replace, not sed: $WORK may contain sed metacharacters (&, |)
  WORK="$WORK" python3 -c "import os,sys;open(sys.argv[2],'w').write(open(sys.argv[1]).read().replace('__WORK__',os.environ['WORK']))" \
    "$ROOT/examples/$ex.spec.json" "$WORK/$ex.spec.json"
done

ORGANELLE_RECEIPT_LOG="$WORK/host-rest/receipts.orl1" \
ORGANELLE_EFFECT_LOG="$WORK/host-rest/effects.log" \
ORGANELLE_REPLAY_LOG="$WORK/host-rest/replay.log" \
ORGANELLE_REST_PORT="$PORT" \
  "$BIN/organelle-rest" > "$WORK/host-rest/stdout.log" 2>&1 &
REST_PID=$!
for i in $(seq 1 100); do curl -sf "http://127.0.0.1:$PORT/api/organelles" -o "$WORK/manifests.json" && break; sleep 0.2; done
if ! kill -0 "$REST_PID" 2>/dev/null || [ ! -s "$WORK/manifests.json" ]; then
  echo "ERROR: organelle-rest did not start on port $PORT (port taken? mixed-version bins?). Log:" >&2
  tail -n 20 "$WORK/host-rest/stdout.log" >&2; exit 1
fi
python3 -c "import json;d=json.load(open('$WORK/manifests.json'));print('discovery codons:',len(d['organelles']))"

fail=0
for ex in example1-seal-doc example2-code-graph example4-geo-stats example5-dedup-claim example6-search-fingerprint-belief; do
  "$BIN/e2e-consumer" chain --spec "$WORK/$ex.spec.json" --out "$WORK/$ex.record.json" \
    --base "http://127.0.0.1:$PORT" --receipt-log "$WORK/host-rest/receipts.orl1" \
    --caller newcomer-examples --key-file "$WORK/dev-grant.key" \
    > "$WORK/$ex.stdout.json" 2> "$WORK/$ex.stderr.log"
  rc=$?; echo "$ex exit=$rc verdict=$(python3 -c "import json;print(json.load(open('$WORK/$ex.record.json')).get('verdict'))" 2>/dev/null)"
  [ $rc -ne 0 ] && fail=1
done
kill "$REST_PID" 2>/dev/null; wait "$REST_PID" 2>/dev/null

# Unix socket paths are capped (~108 chars, SUN_LEN): a deep $EXAMPLE_WORK
# makes organelle-unix refuse to bind. Fall back to a short /tmp socket dir.
SOCK="$WORK/host-unix/organelle.sock"
if [ ${#SOCK} -ge 100 ]; then
  SOCK_DIR="$(mktemp -d /tmp/organelle-sock.XXXXXX)"; SOCK="$SOCK_DIR/organelle.sock"
  echo "note: scratch path too long for a unix socket; using $SOCK"
fi
rm -f "$SOCK"
ORGANELLE_RECEIPT_LOG="$WORK/host-unix/receipts.orl1" \
ORGANELLE_EFFECT_LOG="$WORK/host-unix/effects.log" \
ORGANELLE_REPLAY_LOG="$WORK/host-unix/replay.log" \
ORGANELLE_UNIX_SOCKET="$SOCK" \
  "$BIN/organelle-unix" > "$WORK/host-unix/stdout.log" 2>&1 &
UNIX_PID=$!
for i in $(seq 1 100); do [ -S "$SOCK" ] && break; sleep 0.2; done
if ! kill -0 "$UNIX_PID" 2>/dev/null || [ ! -S "$SOCK" ]; then
  echo "ERROR: organelle-unix did not start (socket $SOCK). Log:" >&2
  tail -n 20 "$WORK/host-unix/stdout.log" >&2; exit 1
fi
"$BIN/e2e-consumer" chain --spec "$WORK/example3-wreck-lifecycle.spec.json" \
  --out "$WORK/example3-wreck-lifecycle.record.json" \
  --socket "$SOCK" --manifests "$WORK/manifests.json" \
  --receipt-log "$WORK/host-unix/receipts.orl1" \
  --caller newcomer-examples --key-file "$WORK/dev-grant.key" \
  > "$WORK/example3-wreck-lifecycle.stdout.json" 2> "$WORK/example3-wreck-lifecycle.stderr.log"
rc=$?; echo "example3-wreck-lifecycle exit=$rc verdict=$(python3 -c "import json;print(json.load(open('$WORK/example3-wreck-lifecycle.record.json')).get('verdict'))" 2>/dev/null)"
[ $rc -ne 0 ] && fail=1
kill "$UNIX_PID" 2>/dev/null; wait "$UNIX_PID" 2>/dev/null

echo "records: $WORK/*.record.json  (receipt ids + offline verification inside)"
[ $fail -eq 0 ] && echo "ALL EXAMPLES OK" || echo "EXAMPLES FAILED — see $WORK/*.stderr.log"
exit $fail
