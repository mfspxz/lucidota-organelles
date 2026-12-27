# Vendored: router-capindex

Source: `aggravated-98-wave2/louisiana-recovered/src/crates/router-capindex` (repomix
recovery of luci-louisiana; see that tree's PROVENANCE.md), vendored
verbatim wave8 registry residual (row 182) into organelles so the
clone is self-contained (luci2ota-core/fabric-records precedent),
WITHOUT merging the Louisiana tree (merge-target remains Zack's gate).
Scratch copy at `scratch-f04-mutants/src/crates/router-capindex/src` is byte-identical
to this recovered source (diff -rq empty, wave8) — that identity is what
makes the row honestly mappable; rows whose scratch/recovered copies
diverge stay BLOCKED-SNAPSHOT-SCRATCH. Only additions: src/organelle.rs
membrane adapter + lib.rs `pub mod organelle` + Cargo.toml host deps.
CLI main.rs deliberately not vendored (file-state entry point).
One documented divergence: rusqlite pinned 0.32 (workspace standard)
instead of upstream 0.37 — both link libsqlite3-sys/sqlite3 and cannot
co-resolve in one workspace graph (proven wave8 build failure).
Divergence must be reconciled explicitly; do not silently drift.

Original src file sha256:
- src/lib.rs sha256:f5d7ffe21a983f65f70c1f2dcc55219c3670cc6c4ab6fdeccd022efb76965321
