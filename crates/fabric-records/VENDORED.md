# Vendored: fabric-records

Source: `dispatch-fabric/crates/fabric-records` at dispatch-fabric HEAD 1741674 (night lane I),
vendored verbatim wave7 registry residual (row 51) into organelles so the
clone is self-contained (pl/fabric precedent). Only additions: src/organelle.rs
membrane adapter + lib.rs `pub mod organelle` + Cargo.toml license/host deps.
fabric-types divergence vs dispatch-fabric was rustfmt + additive `unverified`
module only (diff-proven wave7), so no type fork. Divergence must be
reconciled explicitly; do not silently drift.

Original src file sha256:
- src/chain.rs sha256:7dc6075b92214a419276d19d05651bfdc1321921b50f114a66f6f75a1963660a
- src/events.rs sha256:de7f7d5a6a10843136e171dabd94e97ac5e73d569752cabf2d49f03dc497ba28
- src/gitpolicy.rs sha256:fb871c4306f00b9b96d6f802e59359552daf29c2e1fa90c059673094e8986b39
- src/lib.rs sha256:f89a126d844be355077e6b19e0b79a7e5e1371fab4acf4fc2549fbc4f57d6d33
- src/promptstore.rs sha256:3c11e193e537dde0bb6853ceb190ad8826db68074c4957d8e9d184c712254fec
- src/provenance.rs sha256:bb2d1832552f76d6b781d5ce07c831f200cd121378d3f302650747561a63090a
- src/receipts.rs sha256:74d125994ab4514d67ebfcc8daafaec3f33887b811dfec6ad7b31c6bfa3b6fb9
- src/store.rs sha256:57fbb8b40cc415cc8831d57158b5348b59398c923a8354824c0aa8e900069766
