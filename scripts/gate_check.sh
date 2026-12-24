#!/usr/bin/env bash
# Fail-closed gate check, shield edition (2026-12-23).
# Fixes vs the paste: offline+locked cargo (no network fetch),
# clean-tree enforced (not merely printed), pattern scan scoped
# to code constructs so prose/test fixtures cannot false-fire,
# and absent SHA256SUMS reported UNKNOWN instead of silently
# passing. Scope is the epistemic-gate crate; whole-workspace
# gates are CI's job (pow-gate), not this script's claim.
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")/.."

echo "=== [1/5] Identity & working tree ==="
git rev-parse HEAD
if [ -n "$(git status --porcelain=v1)" ] && [ "${ALLOW_DIRTY:-0}" != "1" ]; then
  echo "FAIL_CLOSED: dirty tree (set ALLOW_DIRTY=1 only for local iteration)" >&2
  git status --porcelain=v1 >&2
  exit 1
fi

echo "=== [2/5] Format + clippy (crate scope, offline) ==="
cargo fmt --check -p ref-epistemic-gate
cargo clippy --offline --locked -j1 -p ref-epistemic-gate --all-targets -- -D warnings

echo "=== [3/5] Ban stub constructs in production code ==="
# Code constructs only: macros and insecure-allow flags. HMAC/stub
# *signers* are unrepresentable in the shield type (deny_unknown_fields
# + alg constant) and covered by tests, not by grep theatre.
if rg -n "todo!|unimplemented!|allow_insecure" \
     --glob '!**/target/**' crates/ref-epistemic-gate/src/; then
  echo "FAIL_CLOSED: prohibited construct found" >&2
  exit 1
fi

echo "=== [4/5] Offline locked tests (includes manifest lint) ==="
cargo test --offline --locked -j1 -p ref-epistemic-gate

echo "=== [5/5] Release integrity ==="
if [ -f SHA256SUMS ]; then
  sha256sum -c SHA256SUMS
else
  echo "UNKNOWN: no SHA256SUMS at repo root (push/CI lane owns it)"
fi

echo "GATE_CHECK: PASS (crate scope; workspace/CI claims not made)"
