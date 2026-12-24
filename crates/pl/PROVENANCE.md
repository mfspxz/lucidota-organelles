# Provenance — pl

Snapshot-imported 2026-12-23 (OPERATION AUTOCATALYSIS lane B) via `git archive`
of the committed source HEAD only; source working tree verified clean before
import. This copy in `lucidota-organelles/crates/pl` is the canonical
implementation from this import onward; the source tree is history/fallback,
not a second editable copy.

- Source: `~/workspace/proof-ledger/rs (own git repo, master, ahead 7/behind 2 vs origin at import; working tree clean)`
- Source HEAD: `af33b6661c22a5b8997fae3f6c152aa76632e224`
- Licence as imported: MIT (parent proof-ledger/LICENSE, © 2026 Zachary Cameron; explicit license field + LICENSE copy added on import)
- Exclusions / import edits: Cargo.lock and probe-cjson-pin/ excluded (probe stays with source tree, not part of pl build); organelle-host/manifest paths rewritten to ../ siblings; edition 2024 kept; .secrets-allowlist reviewed (regexes only, no secret material) and retained; .sig files retained unmodified
- Audit: `~/workspace/md-only/autocatalysis-deps-fixtures.md` §6;
  import receipt: `~/workspace/md-only/autocatalysis-vendor-closure-2026-12-23.md`

- Test fixture `tests/fixtures/envelope-vectors.json` (284,022 B, sha256
  `5d03ea3903ab590ac3e2e6d1f363adbab995906377149703918a51551a1dacd3`)
  snapshot-imported from `~/workspace/proof-ledger` HEAD
  `4b8ca90` (tracked, clean) — the test previously reached `../fixtures/`
  outside the crate; path rewritten to the in-crate fixture. This external
  reach was not in the audit's §3 list; found by the import test run.
- Test fixtures `tests/fixtures/projection.py` + `tests/fixtures/ledger.jsonl`
  snapshot-imported from `~/workspace/proof-ledger` HEAD (tracked, clean);
  `tests/projection.rs` previously reached `../projection.py` and the live
  `../ledger.jsonl` outside the crate. Paths rewritten to the in-crate
  fixtures; t009_2 is now a snapshot differential, not a live-ledger one.
  The optional `~/ledger/ledger-0001.jsonl` campaign stress remains
  skip-if-absent by its original design.
