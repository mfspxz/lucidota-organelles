//! Wave160: luci2ota-layer2 27 -> 33. 1 valid + 5 defect (HOLD Jan1).
//! Organelle assertions need --features membrane scoped (workspace unifies).
use luci2ota_core::{DeviceId, EvidenceId, TernaryVerdict};
use luci2ota_layer2::graph::{KnowledgeNode, ProvenanceGraph};
use luci2ota_layer2::ontology::{CompiledOntology, OntologyPreset};
use luci2ota_layer2::workflow::{StepKind, WorkflowSpec, WorkflowStep};
#[cfg(feature = "membrane")]
use serde_json::{json, Value};
#[cfg(feature = "membrane")]
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    luci2ota_layer2::organelle::handle_op(op, &input)
}
fn node(id: &str) -> KnowledgeNode {
    KnowledgeNode {
        id: id.into(),
        ontology_term: "CLAIM".into(),
        label: "label".into(),
        verdict: TernaryVerdict::Unknown,
        evidence_ids: vec![EvidenceId::new(DeviceId::new("dev"), 1)],
    }
}
#[test]
fn valid_semantics_preserved_wave160() {
    let onto = CompiledOntology::compile(&OntologyPreset::Basic10).unwrap();
    let mut g = ProvenanceGraph::new();
    g.insert_node(&onto, node("a")).unwrap();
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
    #[cfg(feature = "membrane")]
    {
        let o = call("ontology_compile", json!({"check_terms":["CLAIM"]})).unwrap();
        assert_eq!(o["checks"][0]["member"], true);
    }
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    // U+2800/U+2028/U+17b4/U+206a lookalikes were canonical identities.
    let onto = CompiledOntology::compile(&OntologyPreset::Basic10).unwrap();
    for bad in [
        "a\u{2800}",
        "a\u{2028}b",
        "a\u{17b4}",
        "a\u{206a}",
        "a\u{e0100}",
    ] {
        let mut g = ProvenanceGraph::new();
        assert!(g.insert_node(&onto, node(bad)).is_err(), "node {bad:?}");
        assert!(
            CompiledOntology::compile(&OntologyPreset::Custom {
                name: "x".into(),
                terms: vec![format!("CLAIM{bad}")],
            })
            .is_err(),
            "term {bad:?}"
        );
        let wf = WorkflowSpec {
            id: bad.into(),
            steps: vec![WorkflowStep {
                id: "s1".into(),
                kind: StepKind::DeterministicOp,
                description: "d".into(),
                verifies: None,
            }],
        };
        assert!(wf.validate().is_err(), "wf {bad:?}");
    }
    #[cfg(feature = "membrane")]
    {
        let mut input = json!({"spec":{"id":"w","steps":[{"id":"s1","kind":"deterministic_op","description":"d"}]}});
        input[format!("admin\u{2800}{}", "x".repeat(200))] = json!(true);
        let e = call("workflow1_validate", input).unwrap_err();
        assert!(
            !e.message.contains('\u{2800}')
                && e.message.contains('\u{2026}')
                && e.message.contains("boolean"),
            "{:?}",
            e.message
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    #[cfg(feature = "membrane")]
    {
        let m = call("workflow1_validate", json!({})).unwrap_err().message;
        assert!(m.contains("spec") && m.contains("missing"), "{m}");
        let m = call("workflow1_validate", json!({"spec":null}))
            .unwrap_err()
            .message;
        assert!(m.contains("spec") && m.contains("null"), "{m}");
        let m = call("workflow1_validate", json!({"spec":[]}))
            .unwrap_err()
            .message;
        assert!(m.contains("spec") && m.contains("array"), "{m}");
        let m = call("ontology_compile", json!({"preset":null}))
            .unwrap_err()
            .message;
        assert!(m.contains("preset") && m.contains("null"), "{m}");
        let m = call("ontology_compile", json!({"check_terms":null}))
            .unwrap_err()
            .message;
        assert!(m.contains("check_terms") && m.contains("null"), "{m}");
        let m = call("provenance_graph", json!({"nodes":null}))
            .unwrap_err()
            .message;
        assert!(m.contains("nodes") && m.contains("null"), "{m}");
        let m = call(
            "workflow_convert",
            json!({"spec":{"id":"w","steps":[]},"proposal_token_budget":null}),
        )
        .unwrap_err()
        .message;
        assert!(
            m.contains("proposal_token_budget") && m.contains("null"),
            "{m}"
        );
    }
    #[cfg(not(feature = "membrane"))]
    assert!(CompiledOntology::compile(&OntologyPreset::Basic10).is_ok());
}
#[test]
fn non_object_and_core_check_terms_echo() {
    #[cfg(feature = "membrane")]
    {
        for (v, word) in [
            (json!([]), "array"),
            (json!(null), "null"),
            (json!("x"), "string"),
            (json!(1), "number"),
        ] {
            let m = call("ontology_compile", v).unwrap_err().message;
            assert!(m.contains(word), "{m} vs {word}");
        }
        // check_terms echoed caller terms whole, invisibles included.
        let out = call(
            "ontology_compile",
            json!({"check_terms":[format!("CLAIM\u{2800}{}", "x".repeat(200))]}),
        );
        match out {
            Err(e) => assert!(!e.message.contains('\u{2800}'), "{:?}", e.message),
            Ok(v) => {
                let s = v.to_string();
                assert!(!s.contains('\u{2800}'), "echo leaked {s:?}");
            }
        }
        // Duplicate check_terms were answered twice, silently.
        assert!(call("ontology_compile", json!({"check_terms":["CLAIM","CLAIM"]})).is_err());
    }
    #[cfg(not(feature = "membrane"))]
    assert_eq!(node("a").id, "a");
}
#[test]
fn defect_budget_and_edges_shapes() {
    #[cfg(feature = "membrane")]
    {
        // Integral-float budget beyond u64 saturated through `as u64`.
        let m = call(
            "workflow_convert",
            json!({"spec":{"id":"w","steps":[]},"proposal_token_budget":1e30}),
        )
        .unwrap_err()
        .message;
        assert!(m.contains("proposal_token_budget"), "{m}");
        // edges present-null silently became [].
        let m = call("provenance_graph", json!({"nodes":[],"edges":null}))
            .unwrap_err()
            .message;
        assert!(m.contains("edges") && m.contains("null"), "{m}");
        // Unknown op echo masked + marked.
        let e = call(&format!("nope\u{2800}{}", "x".repeat(200)), json!({})).unwrap_err();
        assert!(
            !e.message.contains('\u{2800}') && e.message.contains('\u{2026}'),
            "{:?}",
            e.message
        );
    }
    #[cfg(not(feature = "membrane"))]
    assert!(ProvenanceGraph::new().node_count() == 0);
}
#[test]
fn defect_manifest_descriptions() {
    #[cfg(feature = "membrane")]
    {
        let m = serde_json::to_value(luci2ota_layer2::organelle::manifest()).unwrap();
        for c in m["contracts"].as_array().unwrap() {
            assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
            assert!(
                c["description"]
                    .as_str()
                    .unwrap_or("")
                    .contains("invisible"),
                "{c}"
            );
        }
    }
    #[cfg(not(feature = "membrane"))]
    assert_eq!(luci2ota_layer2::FORMAT_V2, "luci2ota.workflow/2");
}
