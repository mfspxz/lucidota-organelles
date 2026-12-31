// Wave86: luci2ota-layer2 13 -> 19. Composition: 1 valid + 5 defect, no guard.
// Organelle tests need --features membrane scoped (workspace unifies).
use luci2ota_core::{DeviceId, EvidenceId, TernaryVerdict};
use luci2ota_layer2::graph::{EdgeKind, KnowledgeEdge, KnowledgeNode, ProvenanceGraph};
use luci2ota_layer2::ontology::{
    CompiledOntology, NvidiaAutoOntologyConfig, OntologyPreset, RingExtensionSource,
};
use luci2ota_layer2::workflow::{StepKind, WorkflowSpec, WorkflowStep};
use luci2ota_layer2::workflow2::{Node, NodeKind, SpecIndex, WorkflowSpecV2};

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
fn spec_v2(id: &str, subworkflow: Option<&str>) -> WorkflowSpecV2 {
    WorkflowSpecV2 {
        format: luci2ota_layer2::FORMAT_V2.into(),
        id: id.into(),
        schemas: vec![],
        inputs: vec![],
        outputs: vec![],
        nodes: vec![Node {
            id: "n1".into(),
            kind: NodeKind::Op,
            capability: None,
            subworkflow: subworkflow.map(String::from),
            inputs: vec![],
            outputs: vec![],
            after: vec![],
            when: None,
            requires: vec![],
            ensures: vec![],
            budget: Default::default(),
            retry: vec![],
            catch: vec![],
            obligation: None,
            loop_spec: None,
            doc: String::new(),
        }],
        receipt: None,
        max_ai_bps: None,
        doc: String::new(),
    }
}

#[test]
fn valid_semantics_preserved() {
    let onto = CompiledOntology::compile(&OntologyPreset::Basic10).unwrap();
    let mut g = ProvenanceGraph::new();
    g.insert_node(&onto, node("a", 1)).unwrap();
    g.insert_node(&onto, node("b", 2)).unwrap();
    g.insert_edge(KnowledgeEdge {
        from: "a".into(),
        to: "b".into(),
        kind: EdgeKind::Contradicts,
        evidence_ids: vec![ev(3)],
    })
    .unwrap();
    assert_eq!(g.find_contradictions().len(), 1);
    let wf = WorkflowSpec {
        id: "w".into(),
        steps: vec![WorkflowStep {
            id: "s1".into(),
            kind: StepKind::DeterministicOp,
            description: "d".into(),
            verifies: None,
        }],
    };
    assert!(wf.validate().is_ok());
    // Acyclic subworkflow digest still binds the child.
    let mut index = SpecIndex::new();
    index.insert(spec_v2("child", None));
    let parent = spec_v2("parent", Some("child"));
    assert_ne!(parent.graph_digest(Some(&index)), parent.graph_digest(None));
}

#[cfg(feature = "membrane")]
#[test]
fn defect_unknown_fields_schema_and_echo() {
    use luci2ota_layer2::organelle::{handle_op, manifest};
    use serde_json::json;
    // Unknown top-level fields were silently ignored on every op.
    assert!(handle_op("ontology_compile", &json!({"presetx": {}})).is_err());
    assert!(handle_op(
        "workflow1_validate",
        &json!({"spec": {"id": "w", "steps": [
            {"id": "s1", "kind": "deterministic_op", "description": "d"}]},
            "policy": {"max_ai_bps": 10000}})
    )
    .is_err());
    assert!(handle_op(
        "provenance_graph",
        &json!({"nodes": [], "edges": [], "ontology": "basic10"})
    )
    .is_err());
    assert!(handle_op("ontology_compile", &json!("nope")).is_err());
    let e = handle_op(&"x".repeat(100_000), &json!({})).unwrap_err();
    assert!(e.message.len() < 300, "op echo {} chars", e.message.len());
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{} {s}", c["op"]);
        assert!(s["properties"].is_object(), "{} {s}", c["op"]);
    }
    let by_op = |op: &str| {
        m["contracts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["op"] == op)
            .unwrap()["input_schema"]
            .clone()
    };
    assert_eq!(by_op("workflow2_validate")["required"], json!(["spec"]));
    assert_eq!(by_op("workflow_convert")["required"], json!(["spec"]));
    assert_eq!(by_op("provenance_graph")["required"], json!(["nodes"]));
    // preset/check_terms/edges/proposal_token_budget optional in handler.
    assert_eq!(by_op("ontology_compile")["required"], json!([]));
}
#[cfg(not(feature = "membrane"))]
#[test]
fn defect_unknown_fields_schema_and_echo() {
    let onto = CompiledOntology::compile(&OntologyPreset::Basic10).unwrap();
    assert_eq!(onto.total_terms(), 10);
}

#[cfg(feature = "membrane")]
#[test]
fn defect_total_input_budget_before_clone() {
    use luci2ota_layer2::organelle::handle_op;
    use serde_json::json;
    // 256 check_terms x 20k chars: count cap passes, ~5MiB was cloned and
    // echoed back whole in the checks output.
    let terms: Vec<String> = (0..256).map(|_| "x".repeat(20_000)).collect();
    assert!(handle_op("ontology_compile", &json!({"check_terms": terms})).is_err());
    // Nested loop-body nodes were not counted toward the 1024 node cap:
    // 1 top node carrying a 2000-node loop body.
    let body: Vec<_> = (0..2000)
        .map(|i| json!({"id": format!("b{i}"), "kind": "op"}))
        .collect();
    let spec = json!({
        "format": "luci2ota.workflow/2", "id": "w",
        "nodes": [{"id": "loop1", "kind": "loop",
                   "loop_spec": {"body": body, "carried": [],
                                 "max_iterations": {"Literal": 1},
                                 "exit_when": {"IsNull": "x"}}}]
    });
    let e = handle_op("workflow2_validate", &json!({"spec": spec})).unwrap_err();
    assert!(e.message.contains("1024"), "{}", e.message);
}
#[cfg(not(feature = "membrane"))]
#[test]
fn defect_total_input_budget_before_clone() {
    let onto = CompiledOntology::compile(&OntologyPreset::Basic10).unwrap();
    assert!(onto.contains_exact("CLAIM"));
}

#[test]
fn defect_graph_digest_cycle_and_index_duplicate() {
    // Subworkflow cycle recursed forever in graph_digest (stack overflow);
    // validate caught it via flattened_counts, the direct API did not.
    let mut index = SpecIndex::new();
    index.insert(spec_v2("a", Some("b")));
    index.insert(spec_v2("b", Some("a")));
    let a = spec_v2("a", Some("b"));
    let d1 = a.graph_digest(Some(&index));
    assert_eq!(d1, a.graph_digest(Some(&index)));
    // Self-reference likewise.
    let mut index2 = SpecIndex::new();
    index2.insert(spec_v2("self", Some("self")));
    let s = spec_v2("self", Some("self"));
    let _ = s.graph_digest(Some(&index2));
    // Duplicate insert silently overwrote the earlier spec.
    let mut index3 = SpecIndex::new();
    index3.insert(spec_v2("dup", None));
    let mut changed = spec_v2("dup", None);
    changed.doc = "changed".into();
    changed.nodes[0].id = "other".into();
    index3.insert(changed);
    assert_eq!(index3.get("dup").unwrap().nodes[0].id, "n1");
}

#[test]
fn defect_identity_strictness_graph_ontology_workflow() {
    let onto = CompiledOntology::compile(&OntologyPreset::Basic10).unwrap();
    let mut g = ProvenanceGraph::new();
    // Padded/control node ids and labels accepted.
    assert!(g.insert_node(&onto, node(" a", 1)).is_err());
    assert!(g.insert_node(&onto, node("a\nb", 1)).is_err());
    let mut bad_label = node("ok", 1);
    bad_label.label = "x\ty".into();
    assert!(g.insert_node(&onto, bad_label).is_err());
    g.insert_node(&onto, node("a", 1)).unwrap();
    // Self-contradiction edge counted as a contradiction.
    assert!(g
        .insert_edge(KnowledgeEdge {
            from: "a".into(),
            to: "a".into(),
            kind: EdgeKind::Contradicts,
            evidence_ids: vec![ev(2)],
        })
        .is_err());
    // Edge endpoint error echoed the unbounded endpoint.
    let e = g
        .insert_edge(KnowledgeEdge {
            from: "a".into(),
            to: "x".repeat(100_000),
            kind: EdgeKind::Supports,
            evidence_ids: vec![ev(3)],
        })
        .unwrap_err();
    assert!(
        e.to_string().len() < 400,
        "echo {} chars",
        e.to_string().len()
    );
    // Ontology catalog/ring/custom names: padded/control/unbounded accepted.
    assert!(CompiledOntology::compile(&OntologyPreset::Custom {
        name: " x".into(),
        terms: vec!["A".into()],
    })
    .is_err());
    assert!(
        CompiledOntology::compile(&OntologyPreset::NvidiaAutoOntology(
            NvidiaAutoOntologyConfig {
                catalog_name: "cat\nlog".into(),
                certified_only: true,
                imported_terms: vec!["A".into()],
            },
        ))
        .is_err()
    );
    assert!(CompiledOntology::compile(&OntologyPreset::Go50 {
        d25: RingExtensionSource::Static {
            ring_name: "r".repeat(10_000),
            terms: vec!["A".into()],
        },
        c25: RingExtensionSource::None,
    })
    .is_err());
    // Workflow/step ids padded/control/unbounded accepted.
    let wf = WorkflowSpec {
        id: " w".into(),
        steps: vec![WorkflowStep {
            id: "s1".into(),
            kind: StepKind::DeterministicOp,
            description: "d".into(),
            verifies: None,
        }],
    };
    assert!(wf.validate().is_err());
    let wf = WorkflowSpec {
        id: "w".into(),
        steps: vec![WorkflowStep {
            id: "s\n1".into(),
            kind: StepKind::DeterministicOp,
            description: "d".into(),
            verifies: None,
        }],
    };
    assert!(wf.validate().is_err());
}

#[test]
fn defect_cross_ring_duplicate_terms() {
    // Same term in D-25 and C-25 (or already in GO-50) was accepted:
    // ambiguous ring membership, total_terms silently deduped it away.
    assert!(CompiledOntology::compile(&OntologyPreset::Go50 {
        d25: RingExtensionSource::Static {
            ring_name: "d".into(),
            terms: vec!["SHARED".into()],
        },
        c25: RingExtensionSource::Static {
            ring_name: "c".into(),
            terms: vec!["SHARED".into()],
        },
    })
    .is_err());
    assert!(CompiledOntology::compile(&OntologyPreset::Go50 {
        d25: RingExtensionSource::Static {
            ring_name: "d".into(),
            terms: vec!["CLAIM".into()],
        },
        c25: RingExtensionSource::None,
    })
    .is_err());
}
