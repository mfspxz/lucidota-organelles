# release-integrity — deterministic SBOM + build manifest

Wave-4 item 4.7 / harvest H-16. Closes register findings S02/S03/S04
(SBOM generation was NOT FOUND over all estate read ground).

Python 3.11+ **stdlib only** — zero third-party dependencies, no network.
Not a cargo workspace member (the organelles `members` list is explicit);
it is a build-time tool and never touches the composed crates' sources.

## Usage

    python3 release_integrity.py generate --tree <build-tree> --out <dir>
    python3 release_integrity.py verify   --tree <build-tree> --manifest <build-manifest.json>

`generate` emits into `<dir>`:

| file | what |
|---|---|
| `sbom.spdx.json` | SPDX 2.3 JSON; package set == the tree's Cargo.lock closure |
| `sbom.cyclonedx.json` | CycloneDX 1.6 JSON; same component set |
| `build-manifest.json` | per-file SHA-256 + size for every file in the tree, PL Canonical JSON v1 bytes |
| `build-manifest.json.sha256` | sidecar digest of the manifest |
| `generation-receipt.json` | counts/provenance; the only file allowed a timestamp |

`verify` re-walks the tree and exits 1 naming the first (path-order)
drifted / missing / added file; exits 0 with a PASS line otherwise.

## Rules baked in

- **Determinism:** two generations over the same tree are byte-identical.
  No timestamps, UUIDs, or host paths inside the hashed artifacts
  (SPDX `creationInfo.created` is the fixed epoch; the real generation
  time lives only in `generation-receipt.json`).
- **Licenses** come from crate metadata only (tree manifests, then the
  local cargo registry cache). Silent metadata ⇒ `NOASSERTION`, never
  guessed. A `license-file`-only crate is NOASSERTION with the fact
  recorded in the receipt.
- **Scope:** the six build-workspace lockfiles listed in
  `release_integrity.py:INCLUDE_LOCKS`. Two packaged locks are excluded
  by name (a probe fixture and mutation-test scratch). The build
  manifest covers **every** file in the tree regardless.
- **Signing is an operator step**, not this tool's: sign
  `build-manifest.json` with the estate wsig1 key (see the wave-4
  report for the exact command shape). The tool generates and verifies;
  it never holds a key.

## Tests

    python3 -m unittest        # 15 tests: canonical bytes, dep-string
                               # parsing, license resolution, drift /
                               # missing / added detection, SBOM shape
