//! `luci2ota-layer2` — Ontology, Provenance Memory Graph, 95/5 Workflows, and Data Personas.

pub mod convert;
pub mod graph;
pub mod ontology;
/// Membrane adapter (feature `membrane`): registry-row wiring over this library.
#[cfg(feature = "membrane")]
pub mod organelle;
pub mod workflow;
pub mod workflow2;

pub use convert::{convert_v1, project_v1_steps, ConversionReport, ConvertError};
pub use graph::{EdgeKind, GraphError, KnowledgeEdge, KnowledgeNode, ProvenanceGraph};
pub use ontology::{
    CompiledOntology, NvidiaAutoOntologyConfig, OntologyError, OntologyPreset, RingExtensionSource,
    BASIC10_TERMS, GO50_LOCK_SHA256, GO50_PUBLIC_WARNING, GO50_TERMS,
};
pub use workflow::{
    AdmittedPolicy, PersonaProfile, StepKind, VerificationObligation, WorkflowError,
    WorkflowPolicy, WorkflowSpec, WorkflowStep, WorkflowValidationRecord,
    DOCTRINE_DEFAULT_MAX_AI_BPS,
};
pub use workflow2::{
    Backoff, Budget, CarriedPort, CatchRule, ErrorClass, InputPort, LoopBound, LoopSpec,
    MergeMethod, Node, NodeKind, ObligationDecl, OutputPort, PickMethod, PortSource, Predicate,
    ReceiptRequirement, RecordSchema, RetryRule, SchemaDef, SpecIndex, ValueType, VerdictLiteral,
    WorkflowErrorV2, WorkflowInput, WorkflowOutput, WorkflowSpecV2, WorkflowValidationRecordV2,
    FORMAT_V2,
};

#[cfg(test)]
mod tests {
    use super::*;
    use luci2ota_core::{DeviceId, EvidenceId, TernaryVerdict};

    #[test]
    fn ontology_presets_enforce_exact_membership_and_d25_c25_nvidia_auto() {
        let basic = CompiledOntology::compile(&OntologyPreset::Basic10).unwrap();
        assert!(basic.public_warning.is_none());
        assert!(basic.contains_exact("CLAIM"));
        assert!(!basic.contains_exact("claim")); // exact case-sensitive

        let go50 = CompiledOntology::compile(&OntologyPreset::Go50 {
            d25: RingExtensionSource::NvidiaAutoOntology(NvidiaAutoOntologyConfig {
                catalog_name: "legal-bc".into(),
                certified_only: true,
                imported_terms: vec!["STATUTE".into(), "SUBPOENA".into()],
            }),
            c25: RingExtensionSource::NvidiaAutoOntology(NvidiaAutoOntologyConfig {
                catalog_name: "client-acme".into(),
                certified_only: true,
                imported_terms: vec!["MATTER_42".into()],
            }),
        })
        .unwrap();
        assert_eq!(go50.public_warning, Some(GO50_PUBLIC_WARNING));
        assert!(go50.contains_exact("TERNARY_STATE"));
        assert!(go50.contains_exact("STATUTE"));
        assert!(go50.contains_exact("MATTER_42"));
        assert_eq!(go50.total_terms(), 53);

        // Uncertified snapshot fails closed!
        let uncert = CompiledOntology::compile(&OntologyPreset::NvidiaAutoOntology(
            NvidiaAutoOntologyConfig {
                catalog_name: "raw-draft".into(),
                certified_only: false,
                imported_terms: vec!["DRAFT_TERM".into()],
            },
        ));
        assert_eq!(uncert, Err(OntologyError::UncertifiedImportRejected));

        // Exceeding 25-term ring budget fails closed.
        let too_many: Vec<String> = (0..26).map(|i| format!("TERM_{i}")).collect();
        let err = CompiledOntology::compile(&OntologyPreset::Go50 {
            d25: RingExtensionSource::Static {
                ring_name: "overflow".into(),
                terms: too_many,
            },
            c25: RingExtensionSource::None,
        })
        .unwrap_err();
        assert!(matches!(
            err,
            OntologyError::RingBudgetExceeded {
                ring: "D-25",
                count: 26
            }
        ));
    }

    #[test]
    fn provenance_graph_rejects_ungrounded_nodes_and_detects_contradictions() {
        let onto = CompiledOntology::compile(&OntologyPreset::Basic10).unwrap();
        let mut g = ProvenanceGraph::new();
        let ev1 = EvidenceId::new(DeviceId::new("op-1"), 1);
        let ev2 = EvidenceId::new(DeviceId::new("op-1"), 2);

        // Missing provenance fails closed.
        let bad = g.insert_node(
            &onto,
            KnowledgeNode {
                id: "n0".into(),
                ontology_term: "CLAIM".into(),
                label: "unbacked".into(),
                verdict: TernaryVerdict::Unknown,
                evidence_ids: vec![],
            },
        );
        assert!(matches!(bad, Err(GraphError::MissingProvenance(_))));

        g.insert_node(
            &onto,
            KnowledgeNode {
                id: "c1".into(),
                ontology_term: "CLAIM".into(),
                label: "delivered on time".into(),
                verdict: TernaryVerdict::Unknown,
                evidence_ids: vec![ev1.clone()],
            },
        )
        .unwrap();
        g.insert_node(
            &onto,
            KnowledgeNode {
                id: "c2".into(),
                ontology_term: "EVIDENCE".into(),
                label: "timestamp shows 3 days late".into(),
                verdict: TernaryVerdict::Proven,
                evidence_ids: vec![ev2.clone()],
            },
        )
        .unwrap();
        g.insert_edge(KnowledgeEdge {
            from: "c2".into(),
            to: "c1".into(),
            kind: EdgeKind::Contradicts,
            evidence_ids: vec![ev1, ev2],
        })
        .unwrap();

        assert_eq!(g.find_contradictions().len(), 1);
    }

    #[test]
    fn workflow_enforces_95_5_ratio_and_mandatory_verification_after_ai() {
        let mut steps: Vec<WorkflowStep> = (0..18)
            .map(|i| WorkflowStep {
                id: format!("det-{i}"),
                kind: StepKind::DeterministicOp,
                description: "deterministic transform".into(),
                verifies: None,
            })
            .collect();
        steps.push(WorkflowStep {
            id: "ai-1".into(),
            kind: StepKind::ModelProposal,
            description: "judgment point".into(),
            verifies: None,
        });
        steps.push(WorkflowStep {
            id: "verify-1".into(),
            kind: StepKind::VerificationCheck,
            description: "deterministic verifier".into(),
            verifies: Some("ai-1".into()),
        });
        let ok_wf = WorkflowSpec {
            id: "wf-95-5".into(),
            steps,
        };
        assert!(ok_wf.validate().is_ok());
        // Validation emits the closed obligation set (one per proposal).
        let record = ok_wf.validate_record().unwrap();
        assert_eq!(record.verification_obligations.len(), 1);
        assert_eq!(record.verification_obligations[0].proposal_step_id, "ai-1");
        assert_eq!(record.verification_obligations[0].check_step_id, "verify-1");

        // Removing the trailing VerificationCheck fails closed!
        let mut unverified = ok_wf.clone();
        unverified.steps.pop();
        assert!(matches!(
            unverified.validate(),
            Err(WorkflowError::UnverifiedModelProposal(_))
        ));

        // 2/20 = 10% exceeds 5% cap!
        let mut bloated = ok_wf;
        bloated.steps[0].kind = StepKind::ModelProposal;
        assert!(matches!(
            bloated.validate(),
            Err(WorkflowError::AiRatioExceeded { .. })
        ));
    }
}
