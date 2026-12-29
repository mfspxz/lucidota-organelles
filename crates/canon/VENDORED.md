# Vendored: canon

Source: `/home/hatch/workspace/canon` at 0475c9c night lane L: canon rows73-75 composition root (context.build, deploy.issue/verify, organelle.call wire e2e)
Registry present-nonmembrane lane 2026-12-27. Re-codoned ca->cn in vendored copy only (ca collides with ref-capybara); ca.write -> cn.write. Bin (main.rs) not vendored.
Vendored (not path-dep) to keep the organelles clone self-contained, following the pl/wreck precedent. Divergence from source must be reconciled explicitly; do not silently drift.

- src/lib.rs sha256:8e08e8537a7d099cd9b3b33ae5db35e6f45be6d02c6c4677d1d78e03e46b38a2
- src/api.rs sha256:65dabe170669f5ae24b92cc39e61152105e78e0e067965cfe28be13aac84fe83
- src/bm25.rs sha256:b11102d0123844909761be953c19719af5254884bbaf15e86b85cc4547363e87
- src/cjson.rs sha256:08e028633efeb9355b0a22404798e7312db4ed85a743ea6c042336843a05a23c
- src/command.rs sha256:ee332224290e08a44a74c76b1fef62d21b5efc6fa508fa747dea53f9c8960b20
- src/context.rs sha256:04a4bdde5c050b86a157f8967fd1bccf90e644ff4521133b7ca85308024f3f96
- src/deploy.rs sha256:f9d8094fd4736b13f5f72b140798a39fdbe5f019341f9beca939bb693d8ab006
- src/lineage.rs sha256:5783c2e9e5e5abf34fa297b1933e1e1af7e4a5e56935a0ae4f169aeba15a0022
- src/organelle.rs sha256:9e5a1acc861cb3d101417d6326e81de22b160c45dda674e5325d6220228d778d
- src/store.rs sha256:7181237e114cc6f04533598f5f422b256fa7efc1e3a19e35b28910592f3d5a44
- src/time.rs sha256:fd1e6832a6a08ee941a5041a1e57e05d424731c92773ccabd5ecae731a6e1f43
- organelles/canon.manifest.json sha256:5028cf5e8796cc2f7f1c4c5ae80fa1dbff34363933ab99a7fb2fc4ff5b69ab2d
- build.rs sha256:789b96b9d48f3176630fad6d780bbac192bd04c0fb7a141386c6f924e972f552
- DIVERGENCE (pn143): src/cjson.rs sorts object keys explicitly; upstream
  relied on serde_json BTreeMap ordering, broken by workspace
  preserve_order unification (hash mismatch vs frozen stores). Fix
  restores byte parity; upstream should adopt it.
- DIVERGENCE (wave5 laneE): src/organelle.rs adds context_receipt /
  deploy_issue (gated cn.deploy) / deploy_verify ops over existing
  context.rs/deploy.rs (registry rows 73/74); src/deploy.rs binary_sha256
  is streamed + OnceLock-cached + prewarmed at organelle construction
  (debug sha2 over the ~300MB host binary exceeded the 30s chain client
  timeout; provenance value unchanged, verify never decides on it).
