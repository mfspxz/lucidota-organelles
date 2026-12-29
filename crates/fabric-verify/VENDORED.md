# Vendored: fabric-verify

Source: `dispatch-fabric/crates/fabric-verify` at dispatch-fabric HEAD 1741674 (night lane I),
vendored verbatim wave7 registry residual (row 54) into organelles so the
clone is self-contained (pl/fabric precedent). Only additions: src/organelle.rs
membrane adapter + lib.rs `pub mod organelle` + Cargo.toml license/host deps.
fabric-types divergence vs dispatch-fabric was rustfmt + additive `unverified`
module only (diff-proven wave7), so no type fork. Divergence must be
reconciled explicitly; do not silently drift.

Original src file sha256:
- src/artifacts.rs sha256:c00b62123afdb92b0ecf092fb0f0302821e07ca71eee319945bc5241fe311058
- src/attest.rs sha256:fc1425287ce7c1f992655182b8a6d5ce0a59c68bd726df39ca11b8b95ef14aee
- src/bundle.rs sha256:dad43584b1c612e3db251ec42d47c0bfc2a62eeff1e64bdf041c36c4e7ef32bc
- src/cache.rs sha256:faab283861f7e6750fab97eb3fc281065e45ab51fba0c421c97fe712036dd0b1
- src/coverage.rs sha256:d0a9b1db10e5170ec34308cb4eb557608b8f400376f01d45b1b20ed0d5a88495
- src/exec.rs sha256:29c9d84280a7590b08e46fda427fc9ee64b07ca554ce1d57a9e43b9e87619441
- src/findings.rs sha256:ddde4bd8481b3ad52c0a270c3ed36e0527a20eb23a1480b983293f9ac7450d0e
- src/lib.rs sha256:0f684c8c6f0684e05d98f358b5278d91843b85a1073938296d8d496d2140178a
- src/linkage.rs sha256:8536e6ef88ed509817095432d1ae9fee6a3b08d00aef0d5bf11b7ec2a41d0f10
- src/normalize.rs sha256:036445f3f52206bdd901521b48c63a5260ab34028a19e50016fbd77fd28d8b35
- src/predicates.rs sha256:11e76efa8cb7b5314f347ac57ab28888c57b3bd738c9059023ee65ed8fd8deb1
- src/redact.rs sha256:3817d4466e2a652e9b6a66afdea4a9bb8b1d30380d50ea6839581d1557269478
- src/registry.rs sha256:eb2b7822654867278a3a0e297ad8ed44d3a4b3053c1538a60b6465f3abe65632
- src/review.rs sha256:85f9231c8295159c8cae412ddf60b3a878d1a656921af71e8656c07702054b2c
- src/slsa.rs sha256:25d444b49c53b2e776877c737d6e83f5f5716466b3df7d88f1dccbc3ae525063
- src/verdict.rs sha256:7ddc7e99a3e74edaf823e94648058a22b344d105ab20cbd5a871857fdc163586
