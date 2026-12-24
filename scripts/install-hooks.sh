#!/usr/bin/env bash
# Point git at the tracked .githooks/ (pre-commit README regen +
# post-commit drift warning). Idempotent; per-clone opt-in by design
# (git never auto-installs hooks from a repo).
set -euo pipefail
cd "$(dirname "$0")/.."
git config core.hooksPath .githooks
echo "hooks installed: core.hooksPath=.githooks"
git config --get core.hooksPath
