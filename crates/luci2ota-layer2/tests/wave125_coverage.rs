// Wave125: luci2ota-layer2 21 -> 27 (grep count). 1 valid + 5 defect.
use luci2ota_core::{DeviceId, EvidenceId, TernaryVerdict};
use luci2ota_layer2::graph::{EdgeKind, KnowledgeEdge, KnowledgeNode, ProvenanceGraph};
use luci2ota_layer2::ontology::{CompiledOntology, OntologyPreset, RingExtensionSource};
use luci2ota_layer2::workflow::{PersonaProfile, StepKind, WorkflowSpec, WorkflowStep};
use luci2ota_layer2::workflow2::{Node, NodeKind, OutputPort, ValueType, WorkflowSpecV2};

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
fn step(id: &str) -> WorkflowStep {
    WorkflowStep {
        id: id.into(),
        kind: StepKind::DeterministicOp,
        description: "deterministic step".into(),
        verifies: None,
    }
}
fn spec_v2(id: &str) -> WorkflowSpecV2 {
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
            subworkflow: None,
            inputs: vec![],
            outputs: vec![OutputPort {
                name: "out".into(),
                ty: ValueType::String,
                terminal: true,
            }],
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
fn valid_semantics_preserved_wave125() {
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
        steps: vec![step("s1")],
    };
    assert!(wf.validate().is_ok());
    assert!(spec_v2("w2").validate().is_ok());
    // Legacy spec-level max_ai_bps still parses (pinned, inert).
    let legacy: WorkflowSpec = serde_json::from_value(serde_json::json!(
        {"id":"w","max_ai_bps":10000,"steps":[
            {"id":"s1","kind":"deterministic_op","description":"d"}]}))
    .unwrap();
    assert!(legacy.validate().is_ok());
}

#[test]
fn defect_invisible_identity_graph_ontology_workflow() {
    let onto = CompiledOntology::compile(&OntologyPreset::Basic10).unwrap();
    let mut g = ProvenanceGraph::new();
    // Extended invisible/bidi lookalikes in ids were accepted.
    for bad in [
        "a\u{fe0f}",
        "a\u{115f}",
        "a\u{3164}",
        "a\u{202e}b",
        "a\u{e0001}",
        "a\u{034f}",
    ] {
        assert!(g.insert_node(&onto, node(bad, 1)).is_err(), "{bad:?}");
    }
    // Padded label accepted.
    let mut padded = node("ok", 1);
    padded.label = " padded ".into();
    assert!(g.insert_node(&onto, padded).is_err());
    // Ontology terms / names with invisibles accepted.
    assert!(CompiledOntology::compile(&OntologyPreset::Custom {
        name: "x".into(),
        terms: vec!["CLAIM\u{fe0f}".into()]
    })
    .is_err());
    assert!(CompiledOntology::compile(&OntologyPreset::Go50 {
        d25: RingExtensionSource::Static {
            ring_name: "r\u{202e}".into(),
            terms: vec!["A".into()]
        },
        c25: RingExtensionSource::None
    })
    .is_err());
    // require_term echoed the unbounded caller term whole.
    let e = onto
        .require_term(&format!("NOPE\u{202e}{}", "x".repeat(5000)))
        .unwrap_err();
    assert!(
        e.to_string().len() < 300 && !e.to_string().contains('\u{202e}'),
        "{}",
        e.to_string().len()
    );
    // Workflow/step ids with invisibles; blank/control/oversized descriptions.
    let wf = WorkflowSpec {
        id: "w\u{fe0f}".into(),
        steps: vec![step("s1")],
    };
    assert!(wf.validate().is_err());
    let wf = WorkflowSpec {
        id: "w".into(),
        steps: vec![step("s\u{115f}1")],
    };
    assert!(wf.validate().is_err());
    for desc in ["", "  ", "bad\u{1}desc", &"x".repeat(100_000)] {
        let mut s = step("s1");
        s.description = desc.to_string();
        let wf = WorkflowSpec {
            id: "w".into(),
            steps: vec![s],
        };
        assert!(wf.validate().is_err(), "desc len {}", desc.len());
    }
}

#[test]
fn defect_workflow2_identity_and_shapes() {
    use luci2ota_layer2::workflow2::*;
    // Blank/padded/invisible spec and node ids, port names validated.
    assert!(spec_v2("").validate().is_err());
    assert!(spec_v2(" w").validate().is_err());
    assert!(spec_v2("w\u{fe0f}").validate().is_err());
    let mut s = spec_v2("w");
    s.nodes[0].id = " ".into();
    assert!(s.validate().is_err());
    let mut s = spec_v2("w");
    s.nodes[0].outputs[0].name = "out\u{202e}".into();
    assert!(s.validate().is_err());
    // Enum schema empty / duplicate / blank values accepted.
    for values in [vec![], vec!["A".into(), "A".into()], vec![" ".into()]] {
        let mut s = spec_v2("w");
        s.schemas = vec![RecordSchema {
            name: "E".into(),
            def: SchemaDef::Enum { values },
        }];
        assert!(s.validate().is_err());
    }
    // Vacuous predicates accepted.
    let mut s = spec_v2("w");
    s.nodes[0].when = Some(Predicate::And(vec![]));
    s.nodes[0].outputs[0].ty = ValueType::Optional(Box::new(ValueType::String));
    assert!(s.validate().is_err());
    // Retry: empty/duplicate error classes, zero backoff accepted.
    for retry in [
        RetryRule {
            on: vec![],
            max_attempts: 2,
            backoff: Backoff::Fixed { ms: 10 },
        },
        RetryRule {
            on: vec![ErrorClass::TemporaryFailure, ErrorClass::TemporaryFailure],
            max_attempts: 2,
            backoff: Backoff::Fixed { ms: 10 },
        },
        RetryRule {
            on: vec![ErrorClass::TemporaryFailure],
            max_attempts: 2,
            backoff: Backoff::Fixed { ms: 0 },
        },
        RetryRule {
            on: vec![ErrorClass::TemporaryFailure],
            max_attempts: 2,
            backoff: Backoff::Exponential {
                base_ms: 10,
                rate: 0,
            },
        },
    ] {
        let mut s = spec_v2("w");
        s.nodes[0].retry = vec![retry];
        assert!(s.validate().is_err());
    }
    // Catch with explicitly empty class list accepted (catches nothing, silently).
    let mut s = spec_v2("w");
    s.nodes[0].catch = vec![CatchRule {
        on: Some(vec![]),
        to: "n1".into(),
    }];
    assert!(s.validate().is_err());
    // Receipt requirement blank type / duplicate fields accepted.
    let mut s = spec_v2("w");
    s.receipt = Some(ReceiptRequirement {
        predicate_type: " ".into(),
        required_fields: vec!["a".into(), "a".into()],
    });
    assert!(s.validate().is_err());
    // max_ai_bps above 10000 (more than 100%) accepted as a spec cap.
    let mut s = spec_v2("w");
    s.max_ai_bps = Some(60_000);
    assert!(s.validate().is_err());
}

#[test]
fn defect_deserialize_unknown_fields_and_persona() {
    // Unknown fields silently ignored on graph/persona/step shapes.
    assert!(serde_json::from_value::<KnowledgeNode>(serde_json::json!(
        {"id":"a","ontology_term":"CLAIM","label":"A","verdict":"proven",
         "evidence_ids":[],"admin":true}))
    .is_err());
    assert!(serde_json::from_value::<KnowledgeEdge>(serde_json::json!(
        {"from":"a","to":"b","kind":"supports","evidence_ids":[],"weight":9}))
    .is_err());
    assert!(serde_json::from_value::<WorkflowStep>(serde_json::json!(
        {"id":"s1","kind":"deterministic_op","description":"d","shell":"rm"}))
    .is_err());
    assert!(serde_json::from_value::<PersonaProfile>(serde_json::json!(
        {"id":"p","display_name":"P","domain_lens":"x","tone":"t","skepticism":50,
         "allowed_capabilities":[],"root":true}))
    .is_err());
    // PersonaProfile had no validation: skepticism documented 0..=100,
    // blank/padded identity and duplicate capabilities accepted on deserialize.
    let persona = |v: serde_json::Value| serde_json::from_value::<PersonaProfile>(v);
    let ok = serde_json::json!({"id":"p","display_name":"P","domain_lens":"x","tone":"t",
        "skepticism":100,"allowed_capabilities":["read"]});
    assert!(persona(ok.clone()).is_ok());
    for bad in [
        serde_json::json!({"id":"p","display_name":"P","domain_lens":"x","tone":"t",
            "skepticism":101,"allowed_capabilities":["read"]}),
        serde_json::json!({"id":" p","display_name":"P","domain_lens":"x","tone":"t",
            "skepticism":50,"allowed_capabilities":["read"]}),
        serde_json::json!({"id":"p","display_name":" ","domain_lens":"x","tone":"t",
            "skepticism":50,"allowed_capabilities":["read"]}),
        serde_json::json!({"id":"p","display_name":"P","domain_lens":"x","tone":"t",
            "skepticism":50,"allowed_capabilities":["read","read"]}),
        serde_json::json!({"id":"p","display_name":"P","domain_lens":"x","tone":"t",
            "skepticism":50,"allowed_capabilities":[" "]}),
    ] {
        assert!(persona(bad.clone()).is_err(), "{bad}");
    }
}

#[test]
fn defect_error_echoes_bounded_masked_wave125() {
    // BadFormat echoed the whole caller format string.
    let mut s = spec_v2("w");
    s.format = format!("bad\u{202e}{}", "x".repeat(5000));
    let e = s.validate().unwrap_err();
    assert!(
        e.to_string().len() < 300 && !e.to_string().contains('\u{202e}'),
        "{}",
        e.to_string().len()
    );
    // Duplicate-name error echoed unbounded names whole.
    let mut s = spec_v2("w");
    s.nodes.push(s.nodes[0].clone());
    s.nodes[0].id = "n".repeat(5000);
    s.nodes[1].id = "n".repeat(5000);
    let e = s.validate().unwrap_err();
    assert!(e.to_string().len() < 600, "{}", e.to_string().len());
    // Convert unknown extension type echoed whole.
    let spec = serde_json::json!({"id":"w","steps":[{"id":"s1","kind":"deterministic_op"}],
        "x-louisiana":{"inputs":{"x":{"type":format!("bogus{}", "y".repeat(5000))}}}});
    let e = luci2ota_layer2::convert_v1(&spec, 0).unwrap_err();
    assert!(e.to_string().len() < 400, "{}", e.to_string().len());
}

#[test]
fn defect_convert_mistyped_and_truncating_fields() {
    use serde_json::json;
    let base = |ext: serde_json::Value| {
        json!(
        {"id":"w","steps":[{"id":"s1","kind":"deterministic_op","description":"d"}],
         "x-louisiana": ext})
    };
    // max_ai_bps truncated through `as u16` (66036 -> 500) and mistyped ignored.
    let mut spec = base(json!({}));
    spec["max_ai_bps"] = json!(66036);
    assert!(luci2ota_layer2::convert_v1(&spec, 0).is_err());
    let mut spec = base(json!({}));
    spec["max_ai_bps"] = json!("500");
    assert!(luci2ota_layer2::convert_v1(&spec, 0).is_err());
    let mut spec = base(json!({}));
    spec["max_ai_bps"] = json!(10001);
    assert!(luci2ota_layer2::convert_v1(&spec, 0).is_err());
    // Mandatory obligation mistyped silently became optional.
    let spec = base(json!({"steps":{"s1":{"out":["result"]}},
        "verification_obligations":[{"id":"o1","probe_step":"s1","mandatory":"yes"}]}));
    assert!(luci2ota_layer2::convert_v1(&spec, 0).is_err());
    // Obligation invariant truncated through `as u32`.
    let spec = base(json!({"steps":{"s1":{"out":["result"]}},
        "verification_obligations":[{"id":"o1","probe_step":"s1","mandatory":true,
            "invariant":4294967296u64}]}));
    assert!(luci2ota_layer2::convert_v1(&spec, 0).is_err());
    // Gates mistyped fields defaulted to empty strings in the report.
    let spec = base(json!({"gates":[{"after":123,"rule":null}]}));
    assert!(luci2ota_layer2::convert_v1(&spec, 0).is_err());
    // Receipt mistyped fields defaulted/filtered silently.
    let spec = base(json!({"receipt":{"predicateType":123,
        "predicate_required_fields":["a",42]}}));
    assert!(luci2ota_layer2::convert_v1(&spec, 0).is_err());
    // Output without outputSource defaulted to workflow input "".
    let spec = base(json!({"outputs":{"result":{"type":"string"}}}));
    assert!(luci2ota_layer2::convert_v1(&spec, 0).is_err());
    // Proposal step with zero token budget produced an invalid v2 budget.
    let spec = json!({"id":"w","steps":[{"id":"p1","kind":"model_proposal","description":"d"}],
        "x-louisiana":{}});
    assert!(luci2ota_layer2::convert_v1(&spec, 0).is_err());
}
