# Upstream gap spec — vendor refs, NO mixed build graphs

Rule: Temporal/Cedar/ClusterFuzz/DSSE-SLSA are **spec references only**.
No vendor crate enters `Cargo.toml`, no vendor build graph is vendored,
no version is pinned from memory. Each gap is an adapter boundary in our
Rust with a named contract; adopting a vendor later is a separate,
receipted decision behind that boundary. Status words are ternary:
PROVEN (measured here) / DISPROVEN / UNKNOWN (not measured here).

| Upstream | Steal (spec) | Our boundary | Do NOT import | Gap status |
|---|---|---|---|---|
| Temporal (durable execution) | Event-history replay, pause holds state, reset = new run/epoch, worker/activity isolation | `workflow-organelle::RunControl` pause/reset; receipt head survives reset | Temporal SDK/server, its persistence schema | Semantics mirrored PROVEN by tests; crash-resume across deploys UNKNOWN — no durable store wired |
| Cedar (policy) | Permit/forbid, forbid-overrides, implicit deny, partial evaluation NoDecision, typed schema | DialPresetV1 floors/caps + quarantine verdicts; UNKNOWN first-class, never collapsed to deny | Cedar crate, policy language parser | Philosophy close, proofs behind: no Lean/SMT verification of our evaluator — UNKNOWN |
| ClusterFuzz / OSS-Fuzz | Coverage-guided fuzzing, corpus dedup/minimize, regression corpus lifecycle | `RatchetCorpus` + `DualCorpus` seed→regression graduation, `minimize` | libFuzzer/AFL harness in this workspace (cargo-fuzz absent) | Corpus lifecycle PROVEN by tests; coverage guidance UNKNOWN/absent |
| DSSE / in-toto / SLSA / Sigstore-Rekor | PAE encoding, digest-bound subject, builder identity, transparency-log inclusion | `export_dsse_stub` real PAE + Statement v1 shape, `UNSIGNED-STUB`, verify fails closed | Sigstore client, Rekor submission, any signing key | Envelope shape PROVEN; external verifiability DISPROVEN for now — unsigned, no log |

## Adapter contract (all four)
1. Input/output are our typed envelopes + receipt hashes; vendor types
   never leak into ontology-core.
2. Adapter failure = Quarantined/UNKNOWN, never Pass.
3. Any future vendor adoption needs: pinned version from primary docs,
   offline build proof, differential tests vs current boundary, receipt.
4. Build graphs stay separate: vendor tooling runs as external process
   or not at all; `cargo test --workspace --offline` must pass with zero
   network and zero vendor crates (PROVEN 2026-12-23, see README).
