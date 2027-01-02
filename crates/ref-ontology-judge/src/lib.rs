//! Reference organelle: ontology-judge (codon `oj`).
//!
//! The fixed ontology judge (pointer resolution + typed denominator
//!   + interval endorsement) as a host organelle, wired per the
//!     ontology-wiring lane-C consumer plan.
//!
//! Two ops. `judge_v2` is the endorsable path: evidence-pointer
//! resolution (shell) composed with the lane-B denominator core
//! (`judge_v2`: derived e, independence, exact interval). `judge`
//! is the legacy asserted-e op, retained for compatibility and
//! capped: it never endorses — a would-be endorsement is returned
//! `withheld` (`legacy-asserted-e-not-endorsable-use-judge_v2`,
//! would-be interval attached for audit), because asserted e was
//! proven attackable (e=0 minting [950,950] over an honest
//! [760,960]). Authority posture, deliberate:
//! - `mutation_class: ReadOnly` — judging mutates nothing.
//! - `required_capability: Some("ontology.judge")` at both contract
//!   and authority level — stricter than the epistemic gate (`eg`,
//!   `None`): an endorsement is authority-bearing output even though
//!   it is read-only, and ungranted callers must not be able to mint
//!   endorsed intervals. Host denial is the only `Err` path.
//! - `declared_valence: Candidate`, not Proven: endorsement is an
//!   interval over a denominator, not a Candidate→Proven promotion;
//!   that remains `eg.promote`'s job, quorum over signed receipts.
//! - `granted_capabilities: []` — the judge calls no other organelle.
//!
//! Verdicts are outputs, not errors:
//! `{"verdict":"endorsed","lo_permille":N,"hi_permille":N}` |
//! `{"verdict":"withheld","reason":"…"}` |
//! `{"verdict":"malformed","reason":"…"}`. Conflating withheld with
//! host denial would destroy the receipt distinction.
//!
//! Evidence-store seam: [`organelle`] is the fail-closed empty-store
//! constructor (every pointer withheld `unresolved-pointer`);
//! [`organelle_with_store`] takes a provisioned
//! [`EvidenceResolver`]. Who may write evidence, persistence, and
//! revocation stay unsettled — the seam makes that explicit.
//!
//! Everything below the re-exports is organelle glue (manifest +
//! trait surface); the judge core is `judge.rs`.

mod judge;

pub use judge::{
    combine_v2, derive_e, epistemic_state, fixed_judge, independence, interval_v2, judge_v2,
    normalize_id, resolve_claim_pointers, Claim, ClaimBinding, CombinedVerdict, Denominator,
    DenominatorV2, DerivedVerdict, EMode, ESource, Evidence, EvidenceResolver,
    InMemoryEvidenceStore, ProvenanceGraph, Stratum, Verdict, THRESHOLD_PERMILLE,
};

// ---------------------------------------------------------------------------
// Organelle trait surface (glue)
// ---------------------------------------------------------------------------

#[cfg(feature = "organelle")]
mod organelle_impl {
    use super::{
        fixed_judge, judge_v2, resolve_claim_pointers, Claim, ClaimBinding, Denominator,
        DenominatorV2, DerivedVerdict, EMode, ESource, EvidenceResolver, InMemoryEvidenceStore,
        ProvenanceGraph, Verdict,
    };
    use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
    use organelle_manifest::{
        Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
        MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
    };
    use serde::Deserialize;
    use serde_json::Value;
    use std::sync::Arc;

    pub const CAPABILITY: &str = "ontology.judge";

    fn manifest() -> OrganelleManifest {
        OrganelleManifest {
            schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
            name: "ontology-judge".to_string(),
            codon: "oj".to_string(),
            version: "0.1.0".to_string(),
            description: "strict invisible/missing-null-mistyped/unknown-field handling; ontology judge: judge_v2 lane-B denominator core (derived e, independence, exact interval) composed with evidence-pointer resolution; legacy judge op retained, never endorses (fail-closed empty evidence store by default)"
                .to_string(),
            contracts: vec![Contract {
                op: "judge".to_string(),
                description: "LEGACY asserted-e judge, compatibility only, NEVER endorses: resolve artifact/probe pointers, require typed denominator provenance; a would-be endorsement returns withheld legacy-asserted-e-not-endorsable-use-judge_v2 with the would-be interval attached. Use judge_v2 for endorsable verdicts (verdicts are outputs, not errors)"
                    .to_string(),
                // The denominator property deliberately declares NO
                // "type" and NO "required": the host schema subset
                // supports a single type per property, so
                // `{"type":"object"}` would make the host reject
                // `denominator: null` pre-execution (Rejected)
                // instead of letting the judge return its Malformed
                // verdict — destroying the verdict/denial
                // distinction. With no type, null/absent reaches
                // the judge (denominator-missing); the declared
                // properties still type-check present fields when
                // the denominator is an object, and no value-domain
                // bounds (minimum/minLength) are declared on fields
                // the judge itself adjudicates (population 0,
                // empty selection, e > 1000, satisfied > 1000 all
                // reach the judge as Malformed, not host Rejected).
                input_schema: serde_json::json!({
                    "type": "object",
                    "required": ["artifact", "probe", "witness", "scope", "subject", "now", "satisfied_permille", "denominator"],
                    "properties": {
                        "artifact": {"type": "string"},
                        "probe": {"type": "string"},
                        "witness": {"type": "string"},
                        "scope": {"type": "string"},
                        "subject": {"type": "string"},
                        "now": {"type": "integer"},
                        "satisfied_permille": {"type": "integer"},
                        "denominator": {
                            "description": "typed denominator object, or null (null/absent is judged Malformed denominator-missing)",
                            "properties": {
                                "population": {"type": "integer"},
                                "selection": {"type": "string"},
                                "start": {"type": "integer"},
                                "end": {"type": "integer"},
                                "dedup": {"type": "boolean"},
                                "excluded_strata": {"type": "string"},
                                "leavers_recorded": {"type": "boolean"},
                                "e_permille": {"type": "integer"},
                                "expiry": {"type": "integer"}
                            }
                        }
                    }
                }),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: Some(CAPABILITY.to_string()),
            }, Contract {
                op: "judge_v2".to_string(),
                description: "endorsable lane-B judge: resolve claim artifact/probe pointers against the evidence store, derive e from denominator counts (asserted e must match in derived mode; asserted_compat is explicit, audited via e_source, and never endorses on asserted e alone), require binding + independence over the supplied provenance graph, return endorsed interval or withheld/malformed verdict with e_permille/e_source (verdicts are outputs, not errors). Provenance graph is caller-supplied: independence is proven over the supplied graph, not over ground truth"
                    .to_string(),
                // No top-level "required" and no value-domain bounds,
                // same rationale as the legacy contract: missing or
                // malformed sections must reach the judge and return
                // Malformed verdicts, not host Rejected. Declared
                // properties still type-check present fields. Array
                // item shapes are adjudicated by the judge (the host
                // schema subset has no items support relied on here).
                input_schema: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "claim": {
                            "description": "evidence pointer binding; missing/null is judged Malformed claim-missing",
                            "properties": {
                                "artifact": {"type": "string"},
                                "probe": {"type": "string"},
                                "witness": {"type": "string"},
                                "scope": {"type": "string"},
                                "subject": {"type": "string"}
                            }
                        },
                        "binding": {
                            "description": "gate/audience/window binding; missing/null is judged Malformed claim-binding-missing",
                            "properties": {
                                "gate_id": {"type": "string"},
                                "affected_audience": {"type": "array"},
                                "window_start": {"type": "integer"},
                                "window_end": {"type": "integer"},
                                "now": {"type": "integer"}
                            }
                        },
                        "denominator": {
                            "description": "count-based DenominatorV2; missing/null is judged Malformed denominator-missing",
                            "properties": {
                                "included": {"type": "integer"},
                                "excluded_strata": {"type": "array"},
                                "leavers": {"type": "integer"},
                                "leavers_recorded": {"type": "boolean"},
                                "dedup": {"type": "boolean"},
                                "satisfied_permille": {"type": "integer"},
                                "asserted_e_permille": {"type": "integer"},
                                "selection_mechanism": {"type": "string"},
                                "selection_label": {"type": "string"},
                                "gate_id": {"type": "string"},
                                "gate_mechanism": {"type": "string"},
                                "denominator_operators": {"type": "array"},
                                "gate_operators": {"type": "array"},
                                "denominator_sources": {"type": "array"},
                                "audience": {"type": "array"},
                                "start": {"type": "integer"},
                                "end": {"type": "integer"},
                                "expiry": {"type": "integer"}
                            }
                        },
                        "provenance": {
                            "type": "array",
                            "description": "provenance entries [{id, parents[]}]; missing/null is judged Malformed provenance-missing"
                        },
                        "e_mode": {
                            "type": "string",
                            "description": "derived (default when absent/null) or asserted_compat (explicit, never endorses on asserted e alone); anything else is judged Malformed e-mode-unknown"
                        }
                    }
                }),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: Some(CAPABILITY.to_string()),
            }],
            authority: Authority {
                mutation_class: MutationClass::ReadOnly,
                declared_valence: Valence::Candidate,
                required_capability: Some(CAPABILITY.to_string()),
                granted_capabilities: vec![],
            },
            transports: Transport::all().to_vec(),
            receipt_policy: ReceiptPolicy {
                content_addressed: true,
                algorithm: RECEIPT_ALGORITHM.to_string(),
                chain: true,
            },
        }
    }

    pub struct OntologyJudge {
        manifest: OrganelleManifest,
        store: Arc<dyn EvidenceResolver>,
    }

    /// Fail-closed constructor: empty evidence store, so every claim
    /// withholds `unresolved-pointer` until a store-provisioning
    /// seam exists. Denial semantics are live immediately: ungranted
    /// `oj.judge` calls are refused by the host before the judge runs.
    pub fn organelle() -> Arc<dyn Organelle> {
        organelle_with_store(Arc::new(InMemoryEvidenceStore::new()))
    }

    /// Provisioned constructor: the composing host supplies the
    /// evidence resolver (fixtures seed an `InMemoryEvidenceStore`).
    pub fn organelle_with_store(store: Arc<dyn EvidenceResolver>) -> Arc<dyn Organelle> {
        Arc::new(OntologyJudge {
            manifest: manifest(),
            store,
        })
    }

    /// Claim fields other than the denominator, which is adjudicated
    /// separately so a null/absent/wrong-typed denominator is a
    /// Malformed verdict rather than a parse error.
    #[derive(Deserialize)]
    struct ClaimInput {
        artifact: String,
        probe: String,
        witness: String,
        scope: String,
        subject: String,
        now: u64,
        satisfied_permille: u32,
    }

    fn verdict_json(v: Verdict) -> Value {
        match v {
            Verdict::Endorsed {
                lo_permille,
                hi_permille,
            } => serde_json::json!({
                "verdict": "endorsed",
                "lo_permille": lo_permille,
                "hi_permille": hi_permille,
            }),
            Verdict::Withheld(reason) => serde_json::json!({
                "verdict": "withheld",
                "reason": reason,
            }),
            Verdict::Malformed(reason) => serde_json::json!({
                "verdict": "malformed",
                "reason": reason,
            }),
        }
    }

    impl OntologyJudge {
        fn judge(&self, input: Value) -> Value {
            let mut obj = match input {
                Value::Object(map) => map,
                Value::Array(_) => {
                    return verdict_json(Verdict::Malformed("claim-malformed-array"))
                }
                Value::Null => return verdict_json(Verdict::Malformed("claim-malformed-null")),
                _ => return verdict_json(Verdict::Malformed("claim-malformed")),
            };
            // Wave163: unknown fields were silently ignored.
            const JUDGE_FIELDS: [&str; 8] = [
                "artifact",
                "probe",
                "witness",
                "scope",
                "subject",
                "now",
                "satisfied_permille",
                "denominator",
            ];
            if obj.keys().any(|k| !JUDGE_FIELDS.contains(&k.as_str())) {
                return verdict_json(Verdict::Malformed("unknown-field"));
            }
            if let Some(Value::Object(d)) = obj.get("denominator") {
                const DENOM_FIELDS: [&str; 9] = [
                    "population",
                    "selection",
                    "start",
                    "end",
                    "dedup",
                    "excluded_strata",
                    "leavers_recorded",
                    "e_permille",
                    "expiry",
                ];
                if d.keys().any(|k| !DENOM_FIELDS.contains(&k.as_str())) {
                    return verdict_json(Verdict::Malformed("unknown-field"));
                }
            }
            let denominator = match obj.remove("denominator") {
                None | Some(Value::Null) => None,
                Some(v @ Value::Object(_)) => match serde_json::from_value::<Denominator>(v) {
                    Ok(d) => Some(d),
                    Err(_) => return verdict_json(Verdict::Malformed("denominator-malformed")),
                },
                Some(_) => return verdict_json(Verdict::Malformed("denominator-malformed")),
            };
            let claim_input: ClaimInput = match serde_json::from_value(Value::Object(obj)) {
                Ok(c) => c,
                Err(_) => return verdict_json(Verdict::Malformed("claim-malformed")),
            };
            let claim = Claim {
                artifact: claim_input.artifact,
                probe: claim_input.probe,
                witness: claim_input.witness,
                scope: claim_input.scope,
                subject: claim_input.subject,
                now: claim_input.now,
                satisfied_permille: claim_input.satisfied_permille,
                denominator,
            };
            // Legacy cap: asserted e is not endorsable evidence.
            // The interval is attached for audit/migration, the
            // verdict is withheld, and only judge_v2 (derived e)
            // can endorse.
            match fixed_judge(self.store.as_ref(), &claim) {
                Verdict::Endorsed {
                    lo_permille,
                    hi_permille,
                } => serde_json::json!({
                    "verdict": "withheld",
                    "reason": "legacy-asserted-e-not-endorsable-use-judge_v2",
                    "would_be_lo_permille": lo_permille,
                    "would_be_hi_permille": hi_permille,
                }),
                v => verdict_json(v),
            }
        }

        fn judge_v2_op(&self, input: Value) -> Value {
            fn malformed(reason: &str) -> Value {
                verdict_json(Verdict::Malformed(match reason {
                    // Reasons are &'static str in Verdict; map the
                    // finite set this op can produce.
                    "claim-missing" => "claim-missing",
                    "claim-malformed" => "claim-malformed",
                    "claim-binding-missing" => "claim-binding-missing",
                    "claim-binding-malformed" => "claim-binding-malformed",
                    "denominator-missing" => "denominator-missing",
                    "denominator-malformed" => "denominator-malformed",
                    "provenance-missing" => "provenance-missing",
                    "provenance-malformed" => "provenance-malformed",
                    "e-mode-unknown" => "e-mode-unknown",
                    "unknown-field" => "unknown-field",
                    "claim-malformed-array" => "claim-malformed-array",
                    "claim-malformed-null" => "claim-malformed-null",
                    _ => "claim-malformed",
                }))
            }
            let mut obj = match input {
                Value::Object(map) => map,
                Value::Array(_) => return malformed("claim-malformed-array"),
                Value::Null => return malformed("claim-malformed-null"),
                _ => return malformed("claim-malformed"),
            };
            // Wave163: unknown top-level/nested fields were
            // silently ignored.
            {
                const TOP: [&str; 5] = ["claim", "binding", "denominator", "provenance", "e_mode"];
                const CLAIM: [&str; 5] = ["artifact", "probe", "witness", "scope", "subject"];
                const BINDING: [&str; 5] = [
                    "gate_id",
                    "affected_audience",
                    "window_start",
                    "window_end",
                    "now",
                ];
                const DENOM: [&str; 17] = [
                    "included",
                    "excluded_strata",
                    "leavers",
                    "leavers_recorded",
                    "dedup",
                    "satisfied_permille",
                    "asserted_e_permille",
                    "selection_mechanism",
                    "selection_label",
                    "gate_id",
                    "gate_mechanism",
                    "denominator_operators",
                    "gate_operators",
                    "denominator_sources",
                    "audience",
                    "start",
                    "end",
                ];
                // expiry is the 18th denominator field.
                let unknown = obj.keys().any(|k| !TOP.contains(&k.as_str()))
                    || ["claim", "binding"].iter().any(|sec| {
                        let allowed: &[&str] = if *sec == "claim" { &CLAIM } else { &BINDING };
                        matches!(obj.get(*sec), Some(Value::Object(m))
                            if m.keys().any(|k| !allowed.contains(&k.as_str())))
                    })
                    || matches!(obj.get("denominator"), Some(Value::Object(m))
                        if m.keys().any(|k| !DENOM.contains(&k.as_str()) && k != "expiry"))
                    || matches!(obj.get("provenance"), Some(Value::Array(rows))
                        if rows.iter().any(|r| matches!(r, Value::Object(m)
                            if m.keys().any(|k| k != "id" && k != "parents"))));
                if unknown {
                    return malformed("unknown-field");
                }
            }
            // e_mode: explicit, never inferred from record shape.
            let mode = match obj.remove("e_mode") {
                None | Some(Value::Null) => EMode::Derived,
                Some(Value::String(s)) if s == "derived" => EMode::Derived,
                Some(Value::String(s)) if s == "asserted_compat" => EMode::AssertedCompat,
                Some(_) => return malformed("e-mode-unknown"),
            };
            #[derive(Deserialize)]
            struct ClaimPointers {
                artifact: String,
                probe: String,
                witness: String,
                scope: String,
                subject: String,
            }
            let claim_ptrs: ClaimPointers = match obj.remove("claim") {
                None | Some(Value::Null) => return malformed("claim-missing"),
                Some(v) => match serde_json::from_value(v) {
                    Ok(c) => c,
                    Err(_) => return malformed("claim-malformed"),
                },
            };
            let binding: ClaimBinding = match obj.remove("binding") {
                None | Some(Value::Null) => return malformed("claim-binding-missing"),
                Some(v) => match serde_json::from_value(v) {
                    Ok(b) => b,
                    Err(_) => return malformed("claim-binding-malformed"),
                },
            };
            let denominator: DenominatorV2 = match obj.remove("denominator") {
                None | Some(Value::Null) => return malformed("denominator-missing"),
                Some(v) => match serde_json::from_value(v) {
                    Ok(d) => d,
                    Err(_) => return malformed("denominator-malformed"),
                },
            };
            #[derive(Deserialize)]
            struct ProvEntry {
                id: String,
                #[serde(default)]
                parents: Vec<String>,
            }
            let entries: Vec<ProvEntry> = match obj.remove("provenance") {
                None | Some(Value::Null) => return malformed("provenance-missing"),
                Some(v) => match serde_json::from_value(v) {
                    Ok(e) => e,
                    Err(_) => return malformed("provenance-malformed"),
                },
            };
            let graph_entries: Vec<(String, Vec<String>)> =
                entries.into_iter().map(|e| (e.id, e.parents)).collect();
            let graph = match ProvenanceGraph::build(&graph_entries) {
                Ok(g) => g,
                Err(reason) => return verdict_json(Verdict::Malformed(reason)),
            };
            // Shell first: evidence pointers must resolve before
            // the denominator core can endorse anything.
            let claim = Claim {
                artifact: claim_ptrs.artifact,
                probe: claim_ptrs.probe,
                witness: claim_ptrs.witness,
                scope: claim_ptrs.scope,
                subject: claim_ptrs.subject,
                now: binding.now,
                satisfied_permille: denominator.satisfied_permille,
                denominator: None,
            };
            if let Err(v) = resolve_claim_pointers(self.store.as_ref(), &claim) {
                return verdict_json(v);
            }
            let derived: DerivedVerdict = judge_v2(&graph, &binding, &denominator, mode);
            let mut out = verdict_json(derived.verdict);
            if let Value::Object(map) = &mut out {
                map.insert(
                    "e_permille".to_string(),
                    derived.e_permille.map(Value::from).unwrap_or(Value::Null),
                );
                map.insert(
                    "e_source".to_string(),
                    match derived.e_source {
                        Some(ESource::Derived) => Value::from("derived"),
                        Some(ESource::AssertedCompat) => Value::from("asserted_compat"),
                        None => Value::Null,
                    },
                );
            }
            out
        }
    }

    impl Organelle for OntologyJudge {
        fn manifest(&self) -> OrganelleManifest {
            self.manifest.clone()
        }

        fn handle(
            &self,
            _ctx: &CallContext,
            _host: &dyn HostRef,
            op: &str,
            input: Value,
        ) -> Result<Value, OrganelleError> {
            match op {
                "judge" => Ok(self.judge(input)),
                "judge_v2" => Ok(self.judge_v2_op(input)),
                _ => Err(OrganelleError::not_found(format!(
                    "unknown op {}",
                    op.chars()
                        .take(64)
                        .map(|c| {
                            if c.is_control()
                                || ('\u{e0100}'..='\u{e01ef}').contains(&c)
                                || ('\u{200b}'..='\u{200f}').contains(&c)
                                || ('\u{2028}'..='\u{202e}').contains(&c)
                            {
                                '?'
                            } else {
                                c
                            }
                        })
                        .collect::<String>()
                ))),
            }
        }
    }

    #[cfg(test)]
    mod op_tests {
        use super::super::Evidence;
        use super::*;
        use serde_json::json;

        fn seeded() -> OntologyJudge {
            let mut store = InMemoryEvidenceStore::new();
            for (ptr, kind) in [("art-1", "artifact"), ("probe-1", "probe")] {
                store.insert(
                    ptr,
                    Evidence {
                        kind: kind.to_string(),
                        scope: "transit".to_string(),
                        subject: "access".to_string(),
                        witness: "w-1".to_string(),
                        expires: 500,
                    },
                );
            }
            OntologyJudge {
                manifest: manifest(),
                store: Arc::new(store),
            }
        }

        fn v2_input() -> Value {
            json!({
                "claim": {"artifact": "art-1", "probe": "probe-1", "witness": "w-1",
                          "scope": "transit", "subject": "access"},
                "binding": {"gate_id": "gate:transit-access",
                            "affected_audience": ["riders", "wheelchair-users"],
                            "window_start": 10, "window_end": 90, "now": 100},
                "denominator": {
                    "included": 9500,
                    "excluded_strata": [{"name": "non-attempters", "count": 300},
                                        {"name": "unreachable", "count": 200}],
                    "leavers": 0, "leavers_recorded": true, "dedup": true,
                    "satisfied_permille": 900, "asserted_e_permille": 50,
                    "selection_mechanism": "mech:access-record-sample",
                    "selection_label": "independent-access-records",
                    "gate_id": "gate:transit-access",
                    "gate_mechanism": "mech:gate-check",
                    "denominator_operators": ["op:denom-team"],
                    "gate_operators": ["op:gate-team"],
                    "denominator_sources": ["access-log"],
                    "audience": ["riders", "wheelchair-users", "visitors"],
                    "start": 10, "end": 90, "expiry": 200
                },
                "provenance": [
                    {"id": "census-registry", "parents": []},
                    {"id": "access-log", "parents": ["census-registry"]},
                    {"id": "gate-input-telemetry", "parents": []},
                    {"id": "gate:transit-access", "parents": ["gate-input-telemetry"]}
                ]
            })
        }

        #[test]
        fn manifest_declares_both_ops_same_capability() {
            let m = manifest();
            let ops: Vec<&str> = m.contracts.iter().map(|c| c.op.as_str()).collect();
            assert_eq!(ops, vec!["judge", "judge_v2"]);
            for c in &m.contracts {
                assert_eq!(c.required_capability.as_deref(), Some(CAPABILITY));
                assert_eq!(c.mutation_class, Some(MutationClass::ReadOnly));
            }
        }

        #[test]
        fn judge_v2_op_endorses_derived_e() {
            let out = seeded().judge_v2_op(v2_input());
            assert_eq!(out["verdict"], "endorsed");
            assert_eq!(out["lo_permille"], 855);
            assert_eq!(out["hi_permille"], 905);
            assert_eq!(out["e_permille"], 50);
            assert_eq!(out["e_source"], "derived");
        }

        #[test]
        fn judge_v2_op_asserted_e_attack_through_op() {
            // Honest counts say e=200 ([760,960] withheld); asserted
            // e=0 must not mint an endorsement in either mode.
            for mode in ["derived", "asserted_compat"] {
                let mut input = v2_input();
                input["e_mode"] = json!(mode);
                input["denominator"]["included"] = json!(8000);
                input["denominator"]["excluded_strata"] =
                    json!([{"name": "excluded", "count": 2000}]);
                input["denominator"]["satisfied_permille"] = json!(950);
                input["denominator"]["asserted_e_permille"] = json!(0);
                let out = seeded().judge_v2_op(input);
                assert_ne!(out["verdict"], "endorsed", "{mode}: {out}");
            }
        }

        #[test]
        fn judge_v2_op_sybil_respelled_gate_operator_withheld() {
            for alias in [
                "OP:GATE-TEAM",
                "op:gate-team\u{200b}",
                "\u{043e}p:gate-team",
            ] {
                let mut input = v2_input();
                input["denominator"]["denominator_operators"] = json!([alias]);
                let out = seeded().judge_v2_op(input);
                assert_eq!(out["verdict"], "withheld", "{alias:?}");
                assert_eq!(out["reason"], "operator-overlap-denominator-gate");
            }
        }

        #[test]
        fn judge_v2_op_unresolved_pointer_fail_closed() {
            // Empty store (production default): never endorses.
            let judge = OntologyJudge {
                manifest: manifest(),
                store: Arc::new(InMemoryEvidenceStore::new()),
            };
            let out = judge.judge_v2_op(v2_input());
            assert_eq!(out["verdict"], "withheld");
            assert_eq!(out["reason"], "unresolved-pointer");
        }

        #[test]
        fn judge_v2_op_malformed_sections_are_verdicts() {
            let judge = seeded();
            for (drop_key, reason) in [
                ("claim", "claim-missing"),
                ("binding", "claim-binding-missing"),
                ("denominator", "denominator-missing"),
                ("provenance", "provenance-missing"),
            ] {
                let mut input = v2_input();
                input.as_object_mut().unwrap().remove(drop_key);
                let out = judge.judge_v2_op(input);
                assert_eq!(out["verdict"], "malformed", "{drop_key}");
                assert_eq!(out["reason"], reason, "{drop_key}");
            }
            let mut input = v2_input();
            input["e_mode"] = json!("trust-me");
            let out = judge.judge_v2_op(input);
            assert_eq!(out["verdict"], "malformed");
            assert_eq!(out["reason"], "e-mode-unknown");
            // Duplicate provenance node under respelling.
            let mut input = v2_input();
            input["provenance"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id": "ACCESS-LOG\u{200b}", "parents": []}));
            let out = judge.judge_v2_op(input);
            assert_eq!(out["verdict"], "malformed");
        }

        #[test]
        fn legacy_judge_op_never_endorses() {
            // Legacy record that fixed_judge would endorse [950,950]
            // on asserted e=0: op caps it to withheld with audit
            // interval attached.
            let out = seeded().judge(json!({
                "artifact": "art-1", "probe": "probe-1", "witness": "w-1",
                "scope": "transit", "subject": "access", "now": 100,
                "satisfied_permille": 950,
                "denominator": {
                    "population": 10000, "selection": "records",
                    "start": 10, "end": 90, "dedup": true,
                    "excluded_strata": "none-claimed",
                    "leavers_recorded": true, "e_permille": 0, "expiry": 200
                }
            }));
            assert_eq!(out["verdict"], "withheld");
            assert_eq!(
                out["reason"],
                "legacy-asserted-e-not-endorsable-use-judge_v2"
            );
            assert_eq!(out["would_be_lo_permille"], 950);
            assert_eq!(out["would_be_hi_permille"], 950);
        }
    }
}

#[cfg(feature = "organelle")]
pub use organelle_impl::{organelle, organelle_with_store, CAPABILITY};
