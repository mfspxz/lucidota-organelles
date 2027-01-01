// Wave122: luci2ota-layer3 (20 tests at wave start).
use luci2ota_core::PrincipalKind;
use luci2ota_layer3::{AllowlistedMcpTool, CapabilityLeaseBroker, DefaultDenyPolicy};

#[test]
fn valid_semantics_preserved() {
    let mut p = DefaultDenyPolicy::deny_all("agent-1", PrincipalKind::DelegatedAgent);
    p.readable_partitions.insert("matter-19".to_string());
    p.allowlisted_tools
        .insert(AllowlistedMcpTool::SearchPartition);
    assert!(p.validate().is_ok());
    assert!(p.permits_partition("matter-19"));
    assert!(!p.permits_partition("*"));
    let mut broker = CapabilityLeaseBroker::new([42u8; 32]);
    let lease = broker.issue("agent-1", "read:matter-19", 1000, 500);
    assert!(broker.verify(&lease, "read:matter-19", 1200).is_ok());
}

#[test]
fn defect_canonical_identity_invisible_lookalikes() {
    // Bidi/invisible lookalikes validated as canonical subjects /
    // partitions and verified as lease subjects/scopes: a lookalike
    // subject is a distinct identity from the plain one.
    for subject in [
        "agent\u{202e}1",
        "agent\u{200b}1",
        "\u{feff}agent-1",
        "agent\u{2066}1",
        "agent\u{00ad}1",
        "agent\u{061c}1",
    ] {
        let p = DefaultDenyPolicy::deny_all(subject, PrincipalKind::DelegatedAgent);
        assert!(p.validate().is_err(), "subject {subject:?} accepted");
        let mut q = DefaultDenyPolicy::deny_all("agent-1", PrincipalKind::DelegatedAgent);
        q.readable_partitions.insert(subject.to_string());
        assert!(q.validate().is_err(), "partition {subject:?} accepted");
        assert!(!q.permits_partition(subject));
    }
    let mut broker = CapabilityLeaseBroker::new([42u8; 32]);
    let lease = broker.issue("agent\u{202e}1", "read:x", 1000, 5000);
    assert!(
        broker.verify(&lease, "read:x", 1200).is_err(),
        "invisible lease subject verified"
    );
}

#[test]
fn defect_concluded_unverified_target_echo_unbounded() {
    // approve_mutation bounded the Done/other arms' targets but
    // cloned the ConcludedUnverified workflow_id whole (controls
    // and bidi included) into the denial error.
    use luci2ota_core::{ContentDigest, Gate, KeyRegistry, LifecycleState, ObligationSet};
    let gate = Gate::new(KeyRegistry::new());
    // ConcludedUnverified never consults the set; it is supplied
    // only because approval has no set-free path.
    let obligations = ObligationSet {
        workflow_id: "wf".into(),
        execution_id: "exec".into(),
        claim: "completion".into(),
        input_digest: ContentDigest::hash_bytes(b"in"),
        output_digest: ContentDigest::hash_bytes(b"out"),
        policy_id: "policy".into(),
        policy_version: 1,
        policy_digest: ContentDigest::hash_bytes(b"policy"),
        obligations: std::collections::BTreeMap::new(),
    };
    let state = LifecycleState::ConcludedUnverified {
        workflow_id: format!("wf\u{202e}{}", "x".repeat(5000)),
        note: "ran".into(),
    };
    let err = luci2ota_layer3::approve_mutation(&state, &gate, &obligations).unwrap_err();
    let msg = err.to_string();
    assert!(msg.len() < 200, "target echo {} chars", msg.len());
    assert!(!msg.contains('\u{202e}'), "bidi echo: {msg:?}");
}

#[test]
fn defect_deserialize_partitions_tools_unbounded() {
    // Duplicate-check deserializers materialized the whole Vec
    // before any cap: a policy JSON with 100k partitions (or far
    // more tools than the 8 variants that exist) deserialized
    // fine and only failed later in validate() — if called.
    let p = DefaultDenyPolicy::deny_all("agent-1", PrincipalKind::DelegatedAgent);
    let mut v = serde_json::to_value(&p).unwrap();
    v["readable_partitions"] =
        serde_json::json!((0..100_000).map(|i| format!("p{i}")).collect::<Vec<_>>());
    assert!(
        serde_json::from_value::<DefaultDenyPolicy>(v).is_err(),
        "100k partitions deserialized"
    );
    let mut v = serde_json::to_value(&p).unwrap();
    v["allowlisted_tools"] = serde_json::json!(vec!["search_partition"; 100_000]);
    assert!(
        serde_json::from_value::<DefaultDenyPolicy>(v).is_err(),
        "100k tools deserialized"
    );
}

#[test]
fn defect_membrane_schemas_policy_untyped() {
    #[cfg(feature = "membrane")]
    {
        use luci2ota_layer3::organelle::manifest;
        use serde_json::json;
        let m = manifest();
        for c in &m.contracts {
            let props = &c.input_schema["properties"];
            if let Some(policy) = props.get("policy") {
                // policy was a bare {"type":"object"}: no declared
                // properties, required set, or closed shape.
                assert_eq!(
                    policy["additionalProperties"],
                    json!(false),
                    "op {} policy schema open: {policy}",
                    c.op
                );
                assert!(
                    policy["properties"].get("subject").is_some(),
                    "op {} policy properties undeclared: {policy}",
                    c.op
                );
                assert!(
                    policy.get("required").is_some(),
                    "op {} policy required undeclared: {policy}",
                    c.op
                );
            }
            if let Some(tool) = props.get("tool") {
                assert!(tool.get("enum").is_some(), "tool enum undeclared: {tool}");
            }
            if let Some(principal) = props.get("principal") {
                assert!(
                    principal.get("enum").is_some(),
                    "principal enum undeclared: {principal}"
                );
            }
        }
    }
    #[cfg(not(feature = "membrane"))]
    {
        // Library-layer arm: unknown policy fields stay refused.
        let p = DefaultDenyPolicy::deny_all("agent-1", PrincipalKind::DelegatedAgent);
        let mut v = serde_json::to_value(&p).unwrap();
        v["extra"] = serde_json::json!(1);
        assert!(serde_json::from_value::<DefaultDenyPolicy>(v).is_err());
    }
}

#[test]
fn defect_membrane_error_and_subject_echo_unbounded() {
    #[cfg(feature = "membrane")]
    {
        use luci2ota_layer3::organelle::handle_op;
        use serde_json::json;
        // Unknown tool/principal variants were echoed whole by
        // serde enum errors.
        let p = handle_op("deny_all", &json!({"subject": "agent-1"})).unwrap();
        let e = handle_op(
            "policy_permits",
            &json!({"policy": p, "tool": format!("t{}", "x".repeat(5000))}),
        )
        .unwrap_err();
        assert!(e.message.len() < 200, "tool echo {} chars", e.message.len());
        let e = handle_op(
            "deny_all",
            &json!({"principal": format!("p{}", "y".repeat(5000))}),
        )
        .unwrap_err();
        assert!(
            e.message.len() < 200,
            "principal echo {} chars",
            e.message.len()
        );
        // An invalid policy's subject was returned whole in the
        // policy_validate output, however large/invisible.
        let mut bad = handle_op("deny_all", &json!({"subject": "agent-1"})).unwrap();
        bad["subject"] = json!(format!("s\u{202e}{}", "z".repeat(5000)));
        let out = handle_op("policy_validate", &json!({"policy": bad})).unwrap();
        assert_eq!(out["valid"], json!(false));
        let subject = out["subject"].as_str().unwrap();
        assert!(subject.len() < 200, "subject echo {} chars", subject.len());
        assert!(!subject.contains('\u{202e}'));
    }
    #[cfg(not(feature = "membrane"))]
    {
        // Library-layer arm: the same invisible subject is refused
        // by validate() (membrane arm runs in the workspace build).
        let p = DefaultDenyPolicy::deny_all(
            format!("s\u{202e}{}", "z".repeat(5000)),
            PrincipalKind::DelegatedAgent,
        );
        assert!(p.validate().is_err());
    }
}
