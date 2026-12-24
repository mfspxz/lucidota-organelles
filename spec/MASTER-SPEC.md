# Master spec — cute-city-core / organelles spine (MD snapshot, 2026-12-23)

## Three planes
1. **Kernel plane** (deterministic, std-only): ontology-core,
   receipt-choke, workflow-organelle evaluator. No network, no vendor
   crates, UNKNOWN never promoted, judge outside composition.
2. **Plugin plane** (adapters): organelle-mcp stdio bridge today;
   WIT-component adapters spec'd below. Plugins propose, kernel decides.
3. **World plane** (data): presets/presets_v1.toml, world.toml contract,
   capability registry, receipt chain. Data tightens, never loosens.

## Kernel/plugin separation — WIT adapters (spec, not built)
- Each plugin declares a WIT world: imports = kernel capabilities
  (cap.ledger.append, cap.preset.evaluate), exports = typed tool fns.
- Adapter boundary: plugin types never leak into kernel; every call
  crosses as content-addressed envelope + receipt; failure = Quarantined.
- Drift survival: WIT interface hash pinned in manifest; interface
  change = new version, old adapter quarantined until differential
  tests vs kernel truth tables pass. No silent ABI drift.
- Containment: plugins get no cwd authority, no raw ledger path, no
  promote tool; Cedar policy (below) gates capability grants.

## Onboarding contract — world.toml (spec ONLY: no world.toml file exists in either tree and no validator reads one; presets/presets_v1.toml is the only world-plane data, parsed by workflow-organelle::parse_presets_toml. Do not claim onboarding wired.)
```toml
[world]
id = "cute-city"
schema_version = 1
kernel = "organelles"            # production spine path recorded in snapshot
require_quarantine = true
forbid_self_promote = true
[planes]
kernel = ["ontology-core","receipt-choke","workflow-organelle"]
plugin = ["organelle-mcp"]
world_data = ["presets/presets_v1.toml"]
[anti_drift]
interface_hash_pinned = true
unknown_keys_reject = true
floors_tighten_only = true
receipt_schema_identity = "8343f12e…"  # full hash in README/evaluator
```
Onboarding = add world.toml + preset row + manifest; validator rejects
unknown keys, loosened floors, unpinned interfaces. Anti-drift: drift
reconcile stamps edges PROVEN/PARTIAL/UNWIRED; docs cannot lie.

## Real crate swaps — verified offline availability (2026-12-23)
| Crate | Latest seen (cargo search) | In local cache | Offline proof |
|---|---|---|---|
| cedar-policy | 4.16.0 | **2.4.2** (+core/validator 2.4.2) | `cedar-policy = "=2.4.2"` built offline, exit 0, 1m55s serialized |
| cargo_metadata | 0.23.1 | absent (camino missing) | offline build FAILS: failed to download camino v1.2.6 |
| sigstore | 0.16.0 (experimental) | absent | offline resolution FAILS |
Swap rule: Cedar containment may adopt cached 2.4.2 behind policy-cedar
boundary only after truth-table differential tests; 4.16.0 needs fetch
+ re-proof. cargo_metadata/sigstore stay spec-only until vendored with
checksums. No mixed build graphs: vendor crates enter one adapter crate,
never kernel.

## Proof command sequence
```bash
export PATH=$HOME/.cargo/bin:$PATH
cd ~/workspace/cute-city-core-2026-12-23
CARGO_BUILD_JOBS=1 cargo test --workspace --offline        # 34/34
CARGO_BUILD_JOBS=1 cargo clippy --workspace --offline      # 3 warnings recorded
cargo metadata --offline --no-deps --format-version 1      # 4 packages
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize"}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"promote_unverified"}}' \
  | cargo run --offline -q -p organelle-mcp                # stdout frames, stderr logs
cd ~/workspace/organelles
CARGO_BUILD_JOBS=1 cargo test --offline -p ontology-core -p receipt-choke \
  -p workflow-organelle -p organelle-mcp                   # 34/34 in spine
grep -rn "pub fn sha256" crates/ontology-core crates/receipt-choke crates/workflow-organelle
```

## WO lineage
WO = work-order lineage: every change carries parent receipt hash,
preset id + dial, zoom, verdict, schema identity (RECEIPT_SCHEMA_V1).
NIM attacker/mutator propose; deterministic judge promotes; killed
exploits graduate to ratchet corpus. Cutover/rollback in
PRODUCTION-WIRING.md. Auditor snapshot: SNAPSHOT-AUDITOR.md.

## Rating delta (2026-12-23, evidence-bound)
| Axis | Before (per-crate dirs) | After (cute-city-core in organelles) | Evidence |
|---|---|---|---|
| Dedupe | sha256 in receipt-choke, copies elsewhere estate | 1 sha256, 1 EpistemicState in integrated crates | grep proof |
| MCP framing | substring dispatch paste | strict parser, id preserved, notifications silent | 2 tests + smoke |
| Offline | per-crate offline | workspace 34/34 offline, zero kernel deps | cargo test |
| Cedar | spec only | 2.4.2 cached + offline build proven; 4.16.0 latest not cached | scratch build exit 0 |
| cargo_metadata/sigstore | assumed | offline FAIL proven, spec-only | camino/resolution errors |
| Production | sandbox dirs | organelles spine members, uncommitted | git status |
| Durable/crypto/fuzz proofs | UNKNOWN | still UNKNOWN | no claim upgraded |
Net: integration + framing + dedupe proven; external verifiability,
durable crash-resume, policy proofs unchanged UNKNOWN. No rating
number invented; delta is the table.
