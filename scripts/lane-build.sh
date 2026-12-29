#!/usr/bin/env bash
# lane-build.sh — per-lane CARGO_TARGET_DIR isolation + bounded build queue.
#
# Why: one shared target/ + one global flock (allnight cargo.lock) serializes
# every lane, even for disjoint crates: cap301-303 composition+build was
# 148s wall vs ~23s CPU. Cargo's own build-directory lock does the same to
# anyone sharing a target dir. This script removes that tax without letting
# N lanes stampede a 4-CPU / 8GB box:
#
#   * each lane gets a PERSISTENT target dir
#       $LANE_BUILD_ROOT/<workspace>/<lane>   (default ~/workspace/.lane-targets)
#     so deps stay warm across acquisitions (the acquisition-cost cut), and
#     cargo's target-dir lock only ever contends within the lane;
#   * same-lane builds serialize on a per-lane flock (explicit queue, and a
#     waiting same-lane build holds NO slot);
#   * different lanes run in parallel up to LANE_BUILD_SLOTS (default 2)
#     slot flocks — admission is serialized, execution is not;
#   * a MemAvailable floor (LANE_BUILD_MIN_AVAIL_MB, default 512) makes a
#     build wait instead of OOMing the box;
#   * every run appends one JSON line (wait_s / build_s / slot / exit) to
#     $LANE_BUILD_ROOT/receipts.jsonl, so queue wait is measured, not vibes.
#
# Optional seeding: LANE_BUILD_SEED_FROM=<dir> reflink-copies (btrfs
# copy-on-write, near-free) a quiescent warm target dir into an EMPTY lane
# dir before its first build, so a new lane does not pay a cold dep build.
# Never seed from a target dir another build is writing.
#
# Usage:
#   scripts/lane-build.sh <lane> -- cargo test --offline --locked -j1 -p <crate>
#   scripts/lane-build.sh --target-dir <lane>   # print the lane's target dir
#   scripts/lane-build.sh --status              # slots/lanes held or free
#
# Env: LANE_BUILD_ROOT, LANE_BUILD_SLOTS, LANE_BUILD_TIMEOUT (s, default
# 1800), LANE_BUILD_MIN_AVAIL_MB, LANE_BUILD_SEED_FROM, LANE_BUILD_RECEIPTS.
# Exit code is the command's; 75 = queue timeout, 64 = usage.
set -uo pipefail
export PATH="$HOME/.cargo/bin:$PATH"

ROOT="${LANE_BUILD_ROOT:-$HOME/workspace/.lane-targets}"
SLOTS="${LANE_BUILD_SLOTS:-2}"
TIMEOUT="${LANE_BUILD_TIMEOUT:-1800}"
MIN_AVAIL_MB="${LANE_BUILD_MIN_AVAIL_MB:-512}"
RECEIPTS="${LANE_BUILD_RECEIPTS:-$ROOT/receipts.jsonl}"

die() { echo "[lane-build] $*" >&2; exit "${2:-64}"; }
now() { date +%s.%N; }
elapsed() { awk -v a="$1" -v b="$2" 'BEGIN{printf "%.3f", b-a}'; }
sanitize() { printf '%s' "$1" | tr -c 'A-Za-z0-9_.-' '_' ; }

WS_ROOT="$(git rev-parse --show-toplevel 2>/dev/null || pwd)"
WS="$(sanitize "$(basename "$WS_ROOT")")"
LOCKDIR="$ROOT/.locks"
mkdir -p "$LOCKDIR" "$(dirname "$RECEIPTS")"

case "${1:-}" in
  --target-dir)
    [ $# -eq 2 ] || die "usage: lane-build.sh --target-dir <lane>"
    printf '%s/%s/%s\n' "$ROOT" "$WS" "$(sanitize "$2")"; exit 0 ;;
  --status)
    for i in $(seq 0 $((SLOTS-1))); do
      if flock -n "$LOCKDIR/slot-$i.lock" true 2>/dev/null; then s=free; else s=held; fi
      echo "slot $i: $s"
    done
    for f in "$LOCKDIR/$WS"-*.lock; do
      [ -e "$f" ] || continue
      if flock -n "$f" true 2>/dev/null; then s=free; else s=held; fi
      echo "lane ${f##*/}: $s"
    done
    exit 0 ;;
esac

[ $# -ge 3 ] && [ "$2" = "--" ] || die "usage: lane-build.sh <lane> -- <cmd...>"
LANE="$(sanitize "$1")"; shift 2
[ -n "$LANE" ] || die "empty lane name"
TARGET_DIR="$ROOT/$WS/$LANE"
T0="$(now)"

# 1. Per-lane lock: same lane serializes here, holding no slot while waiting.
exec 9>"$LOCKDIR/$WS-$LANE.lock"
flock -w "$TIMEOUT" 9 || die "lane $LANE queue timeout (${TIMEOUT}s)" 75

# 2. Seed an empty lane dir from a quiescent warm target (reflink if possible).
if [ -n "${LANE_BUILD_SEED_FROM:-}" ] && [ ! -e "$TARGET_DIR/.lane-seeded" ] \
   && [ ! -d "$TARGET_DIR/debug" ] && [ -d "$LANE_BUILD_SEED_FROM" ] \
   && [ "$(readlink -f "$LANE_BUILD_SEED_FROM")" != "$(readlink -f "$TARGET_DIR" 2>/dev/null || echo "$TARGET_DIR")" ]; then
  echo "[lane-build] lane=$LANE seeding $TARGET_DIR from $LANE_BUILD_SEED_FROM" >&2
  mkdir -p "$TARGET_DIR"
  cp -a --reflink=auto "$LANE_BUILD_SEED_FROM/." "$TARGET_DIR/" \
    && touch "$TARGET_DIR/.lane-seeded" \
    || echo "[lane-build] seed copy failed; continuing cold" >&2
fi
mkdir -p "$TARGET_DIR"

# 3. RAM floor: wait rather than OOM. Holds only the lane lock.
while :; do
  avail_kb="$(awk '/^MemAvailable:/{print $2}' /proc/meminfo)"
  [ $((avail_kb / 1024)) -ge "$MIN_AVAIL_MB" ] && break
  [ "$(awk -v a="$T0" -v b="$(now)" -v t="$TIMEOUT" 'BEGIN{print (b-a>t)}')" = 1 ] \
    && die "MemAvailable ${avail_kb}kB < ${MIN_AVAIL_MB}MB for ${TIMEOUT}s" 75
  echo "[lane-build] lane=$LANE waiting RAM avail=$((avail_kb/1024))MB < ${MIN_AVAIL_MB}MB" >&2
  sleep 2
done

# 4. Slot admission: bounded parallelism across lanes. Poll slots in fixed
#    order; flock itself is the queue (kernel-held, released on any exit).
SLOT=-1
while [ "$SLOT" -lt 0 ]; do
  for i in $(seq 0 $((SLOTS-1))); do
    exec 8>"$LOCKDIR/slot-$i.lock"
    if flock -n 8; then SLOT=$i; break; fi
    exec 8>&-
  done
  if [ "$SLOT" -lt 0 ]; then
    [ "$(awk -v a="$T0" -v b="$(now)" -v t="$TIMEOUT" 'BEGIN{print (b-a>t)}')" = 1 ] \
      && die "slot queue timeout (${TIMEOUT}s, slots=$SLOTS)" 75
    sleep 0.2
  fi
done

T1="$(now)"; WAIT_S="$(elapsed "$T0" "$T1")"
echo "[lane-build] lane=$LANE slot=$SLOT wait=${WAIT_S}s target=$TARGET_DIR cmd=$*" >&2

# 5. Run with the lane's target dir forced (caller's CARGO_TARGET_DIR is
#    overridden on purpose: sharing it is the contention being removed).
CARGO_TARGET_DIR="$TARGET_DIR" "$@"
RC=$?
T2="$(now)"; BUILD_S="$(elapsed "$T1" "$T2")"
echo "[lane-build] lane=$LANE slot=$SLOT wait=${WAIT_S}s build=${BUILD_S}s exit=$RC" >&2

cmd_esc="$(printf '%s' "$*" | sed 's/\\/\\\\/g; s/"/\\"/g')"
printf '{"ts":"%s","workspace":"%s","lane":"%s","slot":%d,"wait_s":%s,"build_s":%s,"exit":%d,"target_dir":"%s","cmd":"%s"}\n' \
  "$(date -u +%FT%TZ)" "$WS" "$LANE" "$SLOT" "$WAIT_S" "$BUILD_S" "$RC" \
  "$TARGET_DIR" "$cmd_esc" >> "$RECEIPTS"
exit "$RC"
