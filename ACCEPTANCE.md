# Acceptance — v0.1.0-rc1 (2026-12-27)

Tag is cut LAST, on the final tested SHA, never moved. Failure = rc2.

1. Integration branch `release/v0.1.0-rc1` pushed at a783250 (ls-remote
   verified). Review-cited commit 9f6fcfb: NOT FOUND in 94 workspace repos
   or release docs — not claimed, not tagged.
2. Branch protection: API 404 for collaborator token (push-only, no admin).
   CI gates exist: ci.yml (fmt, clippy -D warnings, workspace tests,
   SHA-pinned actions, contents:read), pow-gate.yml. Protection itself is
   an operator/admin action — BLOCKED here, named.
3. Clean-extract E2E: bundle extract (c4c994c) examples 6/6 exit=0
   verdict=ok, discovery codons 199, ALL EXAMPLES OK (2026-12-27 rerun).
   Cold offline build proof: wave6 stranger lane (424 crates, exit 0).
   Clean-machine/container: NOT run (no container runtime verified) —
   UNKNOWN, not claimed.
4. Unauthorized refusal + restart/recovery: commercial_audit_fixture
   (scoped discovery, denial receipted, single-use replay denied after
   restart, SIGKILL crash-restart) — result recorded in release report.
5. Scrub: secret-pattern scan 0 hits / 1524 tracked files, 0 secret-named
   files. cargo-deny licenses+bans+sources: ok (deny.toml added; 8
   workspace crates marked publish=false). gitleaks not installed —
   pattern-scan equivalent used, named.
6. Ledger: coverage-ledger.json pin c4c994c, membrane-op 710/726 PROVEN.
   "240/271" not found anywhere — not claimed.
