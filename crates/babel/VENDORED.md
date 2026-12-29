# Vendored: babel

Source: `aggravated-98-wave2/louisiana-recovered/src/crates/babel` (repomix
recovery of luci-louisiana; see that tree's PROVENANCE.md), vendored
verbatim wave8 registry residual (row 184) into organelles so the
clone is self-contained (luci2ota-core/fabric-records precedent),
WITHOUT merging the Louisiana tree (merge-target remains Zack's gate).
Scratch copy at `scratch-f04-mutants/src/crates/babel/src` is byte-identical
to this recovered source (diff -rq empty, wave8) — that identity is what
makes the row honestly mappable; rows whose scratch/recovered copies
diverge stay BLOCKED-SNAPSHOT-SCRATCH. Only additions: src/organelle.rs
membrane adapter + lib.rs `pub mod organelle` + Cargo.toml host deps.
CLI main.rs deliberately not vendored (file-state entry point).
Divergence must be reconciled explicitly; do not silently drift.

Also vendored: karate_matrix.txt (include_str! by graph.rs; byte-identical
in recovered and scratch copies) sha256:bf37966a3b25bc62020b6360d4f7d47089bf5f587bac881c6627f391ef1e2c03

Original src file sha256:
- src/checker.rs sha256:f517f59fe35cc4794338b17799c04007e500f559a75f304f909ae3b8454be631
- src/graph.rs sha256:7d891afb83d3638b0e9e6c1df13b056b66e7b2cb427325510e0f97441ac8c2a8
- src/lib.rs sha256:e15023b99451ad213caa03d4718c86310b138a02b22704ea80bdae897f671186
- src/rng.rs sha256:2842da6b4a10c31436b3151f8381fc479fcebf5ef1af74976683e125d798e46f
- src/runner.rs sha256:6fe8f87efd99f61b8fbe0ce4c1790854af59f6f0c885e448e15e87a2e64b7fb4
- src/sha256.rs sha256:8c39ca3372a98a734a94db20863813e828a0eeb1b489185ac58163c17667bdb7
- src/subjects.rs sha256:c63b0625c17d93c79cbfb52dbf6e0667c00abe72da1dde9c85758a9e4d89cc8d
- src/transforms.rs sha256:ddd25d5b08dae3be2001c734bf8b4b511d54415b01049f13d3e30a20c0be129a
