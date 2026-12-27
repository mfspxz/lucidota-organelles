# Install — Lucidota Organelles snapshot c4c994c

You need: a Linux machine, ~5 GB free disk for build artifacts, python3,
curl, openssl, and Rust (install via https://rustup.rs if `cargo` is absent;
verified rustc 1.99.0, recent stable UNPROVEN — report `rustc --version` on
failure). First build downloads crates.io packages unless your cargo cache
is pre-populated; expect tens of minutes on a slow/shared machine at -j1
(raise -j if RAM allows; debug host bins are ~300 MB each).

Verify the download BEFORE extracting: compare
`sha256sum lucidota-organelles-c4c994c.tar.gz` with the hash published
alongside the download (it cannot live inside the bundle it hashes).
Then:

```bash
tar xzf lucidota-organelles-c4c994c.tar.gz
cd lucidota-organelles-c4c994c
sha256sum -c MANIFEST.sha256
cat SOURCE-COMMIT.txt
```

Prereqs: Rust (verified 1.99.0; stable UNPROVEN), python3/curl/openssl for
examples. Cargo.lock: 579 packages, 351 crates.io — network or
pre-populated cache on first build. Tree ships offline=true; override:

```bash
cargo build --locked -j1 --config net.offline=false \
  -p e2e-consumer -p surface-rest -p surface-unix
bash examples/run-examples.sh   # 6 chains, prints ALL EXAMPLES OK
```

Examples use throwaway dev keys in a scratch dir they print (delete it
after; never operator keys), REST port 18742 by default
(`EXAMPLE_PORT=<port>` if taken), and a unix socket for example3.
Success = `discovery codons: 199`, six `exit=0 verdict=ok` lines,
`ALL EXAMPLES OK`. If cargo errors on offline mode you forgot the
`--config net.offline=false` override above (estate policy ships
offline=true). Full-workspace build/test is not part of this proof.

## Licence — dual licence (operator decision 2026-12-27)

Zack's code is **dual-licensed**:
1. **Free licence:** read / build / modify / share freely. **No commercial use.**
   ('Commercial' scope is the operator's to define.) Full text: `LICENCE-OPERATOR.md`.
2. **Commercial licence:** available from Zack (Zachary Cameron) — terms and
   pricing are his to set; contact him before any commercial use. No commercial
   rights are granted by this bundle itself.

Licence audit 2026-12-27 (`LICENCE-AUDIT-2026-12-27.md` in this bundle):
**no third-party source is vendored in-tree** — all 6 in-tree MIT `LICENSE`
files are © 2026 Zachary Cameron (root + fabric-{dispatch,quota,registry,
types} + pl, snapshot-imported from Zack's own repos); the one Apache-2.0
`LICENSE` (`crates/graphapp/`) covers Zack's own crate (fold-in decision
open). Dual-licence drafts ship in this bundle: `LICENCE.md`,
`LICENCE-COMMERCIAL.md`, `THIRD-PARTY-NOTICES.md`,
`DECISION-SHEET-commercial-licence.md` — DRAFTS, bracketed items are Zack's
to set, not in force until he ratifies and they replace the in-tree MIT
`LICENSE` in a release. Do not rely on the MIT text for commercial use of
Zack's code. Build-time crates.io dependencies are not shipped here and
keep their own licences.

## Cross-platform artifacts — NOT in this bundle (named exclusion)

This is a source bundle. Prebuilt binaries exist separately in the estate
(cross-platform-release/, wave5-android/) but were built at older commits,
were NOT rebuilt at this pin, and are excluded here: Linux e2e-consumer
(built+ran, PROVEN at its older pin); Windows canonical .exe (built,
LockFileEx wired, run UNKNOWN — no wine/Windows host); Android DEBUG APK
(debug-signed only, no release signing key, install/run UNKNOWN). Do not
treat any of them as artifacts of this pin. Includes canon deploy_issue
latency fix 35b5349 (ancestor of pin; wave5 05761bd bundle predated it).
