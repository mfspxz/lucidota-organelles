# NIM-296 lane A remaining rows receipt (2026-12-24)

- Row 179 router-empirical (`aggravated-98-wave2/louisiana-recovered/src/crates/router-empirical`, not a git tree): `cargo test --offline -j1` 12/12 pass.
- Row 192 luci2ota-forge (same recovered tree): `cargo test --offline -j1` 4/4 pass.
- Row 281 ref-guards: new `crates/ref-guards/tests/nim296_row281.rs` 2/2; existing suite 7 lib + 31 acceptance + 30 audit_regressions pass.
- Row 282 guardwire: new `crates/guardwire/tests/nim296_row282.rs` 2/2 (clean COMPLETED llm_calls=0; injection/foreign-mint DENIED; tamper BLOCKED_AT_REPLAY); existing 4 lib + 6 host + 13 runner pass.
- Row 293 sun-eater/arcade-c4: SPECIFIED only, nothing built (spec says so itself). Blocker receipt committed in sun-eater repo; prerequisite = separately-justified implementation lane extending organelle-equivalence or new crate.
- Row 296 abolish-bureaucracy/starve: `governance_loop.py` py_compile OK; new `test_nim296_row296.py` C1 activation permitted, C2 7/7 blocked cases fail closed. Signed-pack production activation NOT executed (operator-held wsig signing) — blocker noted in ledger.
