# Lucidota Organelles · v0.1.0-rc2

The public Linux client runs the same Rust host over MCP stdio, loopback REST
and Unix sockets. The fourth binary, `e2e-consumer`, verifies receipts offline.
The client excludes the private estate services `wg`, `wp` and `ts`.
The [CI history](https://github.com/mfspxz/lucidota-organelles/actions/workflows/ci.yml)
records the result for each commit.

## Build and verify

Use Linux x86-64, Rust 1.101.0 with Clippy and rustfmt, Bash, jq, Git,
coreutils and a native C build toolchain. Start at the repository root.
The fetch step needs network access on a cold cache. All checks use the
locked cache. The CANON test data and its license are in `fixtures/canon/`.

```bash
set -euo pipefail
host="$(rustc -vV | sed -n 's/^host: //p')"
for manifest in Cargo.toml order17-bench/Cargo.toml order17-bench/shipped-adapter/Cargo.toml; do
  CARGO_NET_OFFLINE=false cargo fetch --locked --target "$host" --manifest-path "$manifest"
done
./proof-cute-city.sh
./verify_wargod.sh
./scripts/package-client.sh "$PWD/target/dist"
```

For an existing release, download the archive, `SOURCE` and `SHA256SUMS`
together. Run `sha256sum -c SHA256SUMS`, extract the archive and run the
same command inside the extracted directory. These digests check file
integrity. They are unsigned.

## Try local MCP

From the extracted package, this example uses a new state directory and
denies outbound requests. It initializes the host and tests its ping response.
The directory retains the receipt log. A privileged call needs a host-issued
grant. See [receipt verification](docs/VERIFIER.md) in the source repository.

```bash
state="$(mktemp -d)"
export ORGANELLE_PROFILE=mcp13 ORGANELLE_EGRESS_ALLOWLIST=none
export ORGANELLE_WRITE_ROOTS="$state" ORGANELLE_RECEIPT_LOG="$state/receipts"
export ORGANELLE_EFFECT_LOG="$state/effects" ORGANELLE_REPLAY_LOG="$state/replay"
export NOTIFY_OUTBOX="$state/outbox" FILE_CAS_DIR="$state/cas"
./bin/organelle-mcp-stdio <<'INPUT'
{"jsonrpc":"2.0","id":1,"method":"initialize"}
{"jsonrpc":"2.0","id":2,"method":"ping"}
INPUT
```

See [chat turn receipts](docs/CHAT-TURNS.md) for speaker IDs, timestamps,
continuations and offline inspection with `e2e-consumer turns`.

## Architecture

Origin: scaffold slice **org-001 … org-024** (2026-10-07), since grown to the
full workspace counted below. Rust-first; surfaces are std-only.

Grounded in Zackary's surviving `ToolOrganelle` trait (pt-organelle-core,
from the repomix pack) and `ORGANELLES_6_0y0q.md`: codon dispatch,
`handle(ctx, input)`, `mutation_class` (ReadOnly/Write/ExternalEffect),
`declared_valence` (Disproven/Candidate/Proven), `requires_capability`,
`input_schema`. Fail-closed everywhere; every host action emits a
content-addressed, hash-chained receipt (org-010).

## Crates

| Crate | Item | What |
|---|---|---|
| `organelle-manifest` | org-001 | Manifest schema v1: types, `validate_manifest_json` (Write/ExternalEffect without capability = invalid), JSON-Schema-subset runtime validator, canonical JSON, sha256, UTC clock |
| `organelle-host` | org-002/008/009/010/011/012 | Registry, fail-closed router (profile → codon → op → capability → schema → handle), receipts w/ `verify_chain`, profiles + rollback, organelle→organelle authority boundary (`granted_capabilities`), hot-swap (Pinned/Latest/Split) + rollback. `Host::call` **is** the native surface (org-003) |
| `surface-unix` | org-004 | JSON-lines over unix socket |
| `surface-mcp` | org-005 | Manifest → MCP tools generator; JSON-RPC 2.0 stdio server; `organelle-mcp-stdio` bin exposes the reference organelles |
| `surface-rest` | org-006 | Manifest → routes + OpenAPI 3.0; std-only HTTP/1.1; `/api/organelles`, `/api/organelle/call`, `/openapi.json`, `/api/receipts` |
| `organelle-equivalence` | org-007 | Same 19-scenario suite on all 4 transports; byte-diff = fail |
| `ref-common` | — | std-only http:// client + HTML extractor (shared) |
| `ref-*` | org-013…024 origin | Reference organelles; current count in generated block below |

Honesty notes: `notify` queues to a local outbox (`queued`, never `sent`);
`model-call` runs a labeled deterministic stub unless `MODEL_API_URL` is set;
`http-fetch`/`scrape-extract` refuse https:// (reference client is http-only);
`time-oracle` declares Candidate (unverified clock); pure organelles declare
Proven (recomputable).

## Counts (generated)

<!-- BEGIN GENERATED COUNTS (scripts/readme_counts.py --write) -->
Generated from the tree at HEAD `1731dcc` by `scripts/readme_counts.py --write`; `--check` fails if stale.

| Metric | Count |
|---|---|
| Workspace crates (`crates/`) | 234 |
| `ref-*` crates | 197 |
| `#[test]` attributes (static count, not a pass count) | 2511 |

CI: `.github/workflows/ci.yml` (fmt, clippy `-D warnings`, workspace tests) and `pow-gate.yml` (spine crates). A passed-test number is only quoted with a run receipt naming sha and date.
<!-- END GENERATED COUNTS -->

## Decisions (also on the ledger, seq 526…714)

- Rust installed via rustup ($0); offline build from the local cargo cache.
- Lock is never held across `handle()` — organelle→host callbacks can't deadlock.
- Receipt id = sha256 over canonical JSON of the receipt body (content-addressed, not a UUID); chain verified offline by recomputation.
- **R-2 bound (2026-10-10):** the receipt chain is in-memory only
  (`Vec<Receipt>` behind an `RwLock`, no persistence); it is a
  process-integrity structure, NOT tamper-evidence — anyone holding the
  `Host` can rewrite history. Honestly unsigned (see AUDIT-APPLICATION.md
  R-8). No hardening past this bound without an out-of-band anchor.
- Denied vs Rejected are distinct verdicts (authz vs schema), both receipted.
- MCP `dispatch()` is a pure function shared by the stdio loop and the harness — one JSON-RPC implementation, two membranes.
- Valence mapping: pure/deterministic → Proven; stateful/unverified/external → Candidate. Documented per organelle.
