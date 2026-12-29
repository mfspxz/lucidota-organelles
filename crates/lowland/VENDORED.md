# Vendored: lowland

Source: `aggravated-98-wave2/louisiana-recovered/src/crates/lowland` (repomix
recovery of luci-louisiana; see that tree's PROVENANCE.md), vendored
verbatim wave8 registry residual (row 188) into organelles so the
clone is self-contained (luci2ota-core/fabric-records precedent),
WITHOUT merging the Louisiana tree (merge-target remains Zack's gate).
Scratch copy at `scratch-f04-mutants/src/crates/lowland/src` is byte-identical
to this recovered source (diff -rq empty, wave8) — that identity is what
makes the row honestly mappable; rows whose scratch/recovered copies
diverge stay BLOCKED-SNAPSHOT-SCRATCH. Only additions: src/organelle.rs
membrane adapter + lib.rs `pub mod organelle` + Cargo.toml host deps.
CLI main.rs deliberately not vendored (file-state entry point).
Divergence must be reconciled explicitly; do not silently drift.

Original src file sha256:
- src/claim.rs sha256:77d5e812704c82675a59b960be8ef92cdf4df853f65562f8fcc02df09b0039e8
- src/json.rs sha256:e524f14fe60f7bff14d1b064c3525cbd79985e183ca60ce39ba3d6b0f21a791d
- src/key.rs sha256:d5d485103394ab0de0d15bedef663fe9e95dc07178efffe27c421341456009d2
- src/lib.rs sha256:44bf130bbe489463085955259a3622dab32ed77b9c56ff783ef6a0a03f4be46e
- src/record.rs sha256:c8c9db93bf388dcbb17b558532da9dc09d17d456437c7b725e75b2185fa1e0a2
- src/recovery.rs sha256:6b616c890e1681d2c2bc8b4860f20d9fbe4202fdc6f7059231c690b6a3c7af69
- src/tail.rs sha256:a5535884f09886e904cb1136e98b68ec83c02d72a3dab056596c56287ebdc85a
