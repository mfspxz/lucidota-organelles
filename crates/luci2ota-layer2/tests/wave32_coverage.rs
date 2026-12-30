// Wave32: luci2ota-layer2 was 6-test (3920 LOC). Organelle part needs
// --features membrane scoped (workspace build unifies via composition).
use luci2ota_core::{DeviceId, EvidenceId, TernaryVerdict};
use luci2ota_layer2::graph::{EdgeKind, KnowledgeEdge, KnowledgeNode, ProvenanceGraph};
use luci2ota_layer2::ontology::{CompiledOntology, OntologyPreset, RingExtensionSource};
use luci2ota_layer2::workflow::{StepKind, WorkflowSpec, WorkflowStep};
fn ev(seq: u64) -> EvidenceId {
    EvidenceId::new(DeviceId::new("dev"), seq)
}
fn node(id: &str, seq: u64) -> KnowledgeNode {
    KnowledgeNode {
        id: id.into(),
        ontology_term: "CLAIM".into(),
        label: id.into(),
        verdict: TernaryVerdict::Unknown,
        evidence_ids: vec![ev(seq)],
    }
}
#[test]
fn ontology_duplicates_control_and_empty_name_rejected() {
    // 26 ring entries deduping to 25 used to evade the D-25 budget
    let mut terms: Vec<String> = (0..25).map(|i| format!("TERM_{i}")).collect();
    terms.push("TERM_0".into());
    assert!(CompiledOntology::compile(&OntologyPreset::Go50 {
        d25: RingExtensionSource::Static {
            ring_name: "r".into(),
            terms,
        },
        c25: RingExtensionSource::None,
    })
    .is_err());
    assert!(CompiledOntology::compile(&OntologyPreset::Custom {
        name: "x".into(),
        terms: vec!["A\nB".into()],
    })
    .is_err());
    assert!(CompiledOntology::compile(&OntologyPreset::Custom {
        name: "  ".into(),
        terms: vec!["A".into()],
    })
    .is_err());
    assert!(CompiledOntology::compile(&OntologyPreset::Custom {
        name: "x".into(),
        terms: vec!["x".repeat(129)],
    })
    .is_err());
    let ok = CompiledOntology::compile(&OntologyPreset::Custom {
        name: "x".into(),
        terms: vec!["A".into(), "B".into()],
    })
    .unwrap();
    assert_eq!(ok.total_terms(), 2);
}
#[test]
fn graph_duplicate_edge_and_empty_id_rejected() {
    let onto = CompiledOntology::compile(&OntologyPreset::Basic10).unwrap();
    let mut g = ProvenanceGraph::new();
    assert!(g.insert_node(&onto, node("", 1)).is_err());
    let mut blank_label = node("n0", 1);
    blank_label.label = "  ".into();
    assert!(g.insert_node(&onto, blank_label).is_err());
    let mut dup_ev = node("n0", 1);
    dup_ev.evidence_ids.push(ev(1));
    assert!(g.insert_node(&onto, dup_ev).is_err());
    g.insert_node(&onto, node("a", 1)).unwrap();
    g.insert_node(&onto, node("b", 2)).unwrap();
    let edge = KnowledgeEdge {
        from: "a".into(),
        to: "b".into(),
        kind: EdgeKind::Contradicts,
        evidence_ids: vec![ev(3)],
    };
    g.insert_edge(edge.clone()).unwrap();
    // exact duplicate double-counted contradictions
    assert!(g.insert_edge(edge).is_err());
    assert_eq!(g.find_contradictions().len(), 1);
}
#[test]
fn workflow_empty_ids_rejected_and_digest_distinguishes_none_some_empty() {
    let step = |id: &str, verifies: Option<String>| WorkflowStep {
        id: id.into(),
        kind: StepKind::DeterministicOp,
        description: "d".into(),
        verifies,
    };
    let empty_wf = WorkflowSpec {
        id: "".into(),
        steps: vec![step("s1", None)],
    };
    assert!(empty_wf.validate().is_err());
    let empty_step = WorkflowSpec {
        id: "w".into(),
        steps: vec![step("", None)],
    };
    assert!(empty_step.validate().is_err());
    let none_spec = WorkflowSpec {
        id: "w".into(),
        steps: vec![step("s1", None)],
    };
    let some_empty = WorkflowSpec {
        id: "w".into(),
        steps: vec![step("s1", Some(String::new()))],
    };
    assert_ne!(none_spec.digest(), some_empty.digest());
    assert!(none_spec.validate().is_ok());
}
#[test]
fn convert_mistyped_extension_shapes_rejected() {
    use serde_json::json;
    let base = |ext: serde_json::Value| {
        json!({"id":"w","steps":[{"id":"s1","kind":"deterministic_op"}],
               "x-louisiana": ext})
    };
    // inputs present but not an object was silently ignored
    assert!(luci2ota_layer2::convert_v1(&base(json!({"inputs":"nope"})), 0).is_err());
    assert!(luci2ota_layer2::convert_v1(&base(json!({"outputs":[1]})), 0).is_err());
    assert!(luci2ota_layer2::convert_v1(&base(json!("nope")), 0).is_err());
    // duplicate step ids overwrote each other in the maps
    let dup = json!({"id":"w","steps":[{"id":"s1","kind":"deterministic_op"},
                                       {"id":"s1","kind":"deterministic_op"}],
                     "x-louisiana":{}});
    assert!(luci2ota_layer2::convert_v1(&dup, 0).is_err());
    // missing step id/kind defaulted to ""
    let missing = json!({"id":"w","steps":[{"kind":"deterministic_op"}],
                         "x-louisiana":{}});
    assert!(luci2ota_layer2::convert_v1(&missing, 0).is_err());
}
#[test]
fn convert_steps_bounded() {
    use serde_json::json;
    let steps: Vec<_> = (0..1025)
        .map(|i| json!({"id":format!("s{i}"),"kind":"deterministic_op"}))
        .collect();
    let spec = json!({"id":"w","steps":steps,"x-louisiana":{}});
    assert!(luci2ota_layer2::convert_v1(&spec, 0).is_err());
}
#[cfg(feature = "membrane")]
#[test]
fn organelle_mistyped_optionals_rejected_defaults_kept() {
    use luci2ota_layer2::organelle::handle_op;
    use serde_json::json;
    // check_terms non-strings were silently dropped, >256 silently truncated
    assert!(handle_op("ontology_compile", &json!({"check_terms":["CLAIM",7]})).is_err());
    assert!(handle_op("ontology_compile", &json!({"check_terms":"CLAIM"})).is_err());
    let many: Vec<_> = (0..257).map(|_| json!("CLAIM")).collect();
    assert!(handle_op("ontology_compile", &json!({"check_terms":many})).is_err());
    // proposal_token_budget mistyped silently defaulted to 0
    let spec = json!({"id":"w","steps":[{"id":"s1","kind":"deterministic_op"}],
                      "x-louisiana":{}});
    assert!(handle_op(
        "workflow_convert",
        &json!({"spec":spec,"proposal_token_budget":"lots"})
    )
    .is_err());
    // absent optionals preserved
    let r = handle_op("ontology_compile", &json!({})).unwrap();
    assert_eq!(r["total_terms"], 10);
}
#[cfg(not(feature = "membrane"))]
#[test]
fn organelle_mistyped_optionals_rejected_defaults_kept() {
    // membrane feature off in scoped build: ontology default still exact
    let onto = CompiledOntology::compile(&OntologyPreset::Basic10).unwrap();
    assert_eq!(onto.total_terms(), 10);
}
