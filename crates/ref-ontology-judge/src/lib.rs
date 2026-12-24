//! Reference organelle: ontology-judge (codon `oj`).
//!
//! The fixed ontology judge (pointer resolution + typed denominator
//! + interval endorsement) as a host organelle, wired per the
//!   ontology-wiring lane-C consumer plan.
//!
//! One op, `judge`. Authority posture, deliberate:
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
    normalize_id, Claim, ClaimBinding, CombinedVerdict, Denominator, DenominatorV2, DerivedVerdict,
    EMode, ESource, Evidence, EvidenceResolver, InMemoryEvidenceStore, ProvenanceGraph, Stratum,
    Verdict, THRESHOLD_PERMILLE,
};

// ---------------------------------------------------------------------------
// Organelle trait surface (glue)
// ---------------------------------------------------------------------------

#[cfg(feature = "organelle")]
mod organelle_impl {
    use super::{
        fixed_judge, Claim, Denominator, EvidenceResolver, InMemoryEvidenceStore, Verdict,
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
            description: "fixed ontology judge: pointer resolution + typed denominator + interval endorsement (fail-closed empty evidence store by default)"
                .to_string(),
            contracts: vec![Contract {
                op: "judge".to_string(),
                description: "judge one claim: resolve artifact/probe pointers against the evidence store, require typed denominator provenance, return an endorsed interval or a withheld/malformed verdict (verdicts are outputs, not errors)"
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
                _ => return verdict_json(Verdict::Malformed("claim-malformed")),
            };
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
            verdict_json(fixed_judge(self.store.as_ref(), &claim))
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
                _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
            }
        }
    }
}

#[cfg(feature = "organelle")]
pub use organelle_impl::{organelle, organelle_with_store, CAPABILITY};
