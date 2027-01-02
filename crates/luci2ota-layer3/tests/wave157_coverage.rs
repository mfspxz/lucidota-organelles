//! Wave157 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use luci2ota_core::PrincipalKind;
use luci2ota_layer3::{AllowlistedMcpTool, CapabilityLeaseBroker, DefaultDenyPolicy};

#[test]
fn valid_semantics_preserved_wave157() {
    let mut p = DefaultDenyPolicy::deny_all("agent-1", PrincipalKind::DelegatedAgent);
    p.readable_partitions.insert("matter-19".to_string());
    p.allowlisted_tools
        .insert(AllowlistedMcpTool::SearchPartition);
    assert!(p.validate().is_ok());
    assert!(p.permits_partition("matter-19"));
    let mut broker = CapabilityLeaseBroker::new([42u8; 32]);
    let lease = broker.issue("agent-1", "read:matter-19", 1000, 500);
    assert!(broker.verify(&lease, "read:matter-19", 1200).is_ok());
    #[cfg(feature = "membrane")]
    {
        use luci2ota_layer3::organelle::handle_op;
        use serde_json::json;
        let p = handle_op("deny_all", &json!({"subject":"agent-1"})).unwrap();
        assert_eq!(
            handle_op("policy_validate", &json!({"policy":p})).unwrap()["valid"],
            json!(true)
        );
    }
}

#[test]
fn extended_invisibles_echo_and_rejection() {
    for subject in [
        "agent\u{e0100}1",
        "agent\u{3164}1",
        "agent\u{2800}1",
        "agent\u{115f}1",
    ] {
        let p = DefaultDenyPolicy::deny_all(subject, PrincipalKind::DelegatedAgent);
        assert!(p.validate().is_err(), "subject {subject:?} accepted");
        let mut q = DefaultDenyPolicy::deny_all("agent-1", PrincipalKind::DelegatedAgent);
        q.readable_partitions.insert(subject.to_string());
        assert!(q.validate().is_err(), "partition {subject:?} accepted");
        let mut broker = CapabilityLeaseBroker::new([42u8; 32]);
        let lease = broker.issue("agent-1", subject, 1000, 5000);
        assert!(
            broker.verify(&lease, subject, 1200).is_err(),
            "invisible lease scope verified"
        );
    }
    // Echo truncation marked U+2026, invisibles masked.
    let long = format!("{}\u{e0100}", "x".repeat(100));
    let p = DefaultDenyPolicy::deny_all(long, PrincipalKind::DelegatedAgent);
    let msg = p.validate().unwrap_err().to_string();
    assert!(!msg.contains('\u{e0100}'), "leaked {msg:?}");
    assert!(msg.contains('\u{2026}'), "no marker {msg}");
}

#[test]
fn missing_null_mistyped_distinct() {
    #[cfg(feature = "membrane")]
    {
        use luci2ota_layer3::organelle::handle_op;
        use serde_json::json;
        let msg = |op: &str, v: serde_json::Value| handle_op(op, &v).unwrap_err().message;
        let has = |m: &str, a: &str, b: &str| assert!(m.contains(a) && m.contains(b), "{m}");
        has(&msg("policy_validate", json!({})), "policy", "missing");
        has(
            &msg("policy_validate", json!({"policy":null})),
            "policy",
            "null",
        );
        has(
            &msg("policy_validate", json!({"policy":"x"})),
            "policy",
            "string",
        );
        has(&msg("policy_validate", json!([])), "object", "array");
        let p = handle_op("deny_all", &json!({"subject":"agent-1"})).unwrap();
        has(
            &msg("policy_permits", json!({"policy":p.clone(),"tool":null})),
            "tool",
            "null",
        );
        has(
            &msg(
                "policy_permits",
                json!({"policy":p.clone(),"partition":null}),
            ),
            "partition",
            "null",
        );
        has(
            &msg("policy_permits", json!({"policy":p,"partition":7})),
            "partition",
            "number",
        );
        has(&msg("deny_all", json!({"subject":null})), "subject", "null");
        has(
            &msg("deny_all", json!({"principal":null})),
            "principal",
            "null",
        );
    }
    #[cfg(not(feature = "membrane"))]
    {
        // Library layer: present-null policy fields name field + null.
        let v = serde_json::json!({"subject":null,"principal":"delegated_agent",
            "allow_raw_shell":false,"allow_raw_credentials":false,
            "allow_operator_key_access":false,"allow_cas_mutation":false,
            "allow_network_egress":false,"readable_partitions":[],
            "allowlisted_tools":[],"wasmi_fuel_limit":0});
        let err = serde_json::from_value::<DefaultDenyPolicy>(v).unwrap_err();
        assert!(err.to_string().contains("null"), "{err}");
    }
}

#[test]
fn non_object_and_core_lease_revoke_normalization() {
    // Core defect: revocation padded with invisibles silently
    // revoked nothing (only whitespace was trimmed), so a lease the
    // operator believed revoked stayed live.
    let mut broker = CapabilityLeaseBroker::new([42u8; 32]);
    let lease = broker.issue("agent-1", "read:x", 1000, 5000);
    broker.revoke(&format!(" {}\u{e0100}\u{3164} ", lease.lease_id));
    assert!(
        broker.verify(&lease, "read:x", 1200).is_err(),
        "invisible-padded revocation did not land"
    );
    // Oversized revoke ids can never name a canonical lease; they
    // must not grow the revoked set unboundedly or break the broker.
    let mut broker = CapabilityLeaseBroker::new([42u8; 32]);
    broker.revoke(&"x".repeat(1_000_000));
    let lease = broker.issue("agent-1", "read:x", 1000, 5000);
    assert!(broker.verify(&lease, "read:x", 1200).is_ok());
    broker.revoke(&lease.lease_id);
    assert!(broker.verify(&lease, "read:x", 1200).is_err());
}

#[test]
fn manifest_mutation_and_schema_declared() {
    #[cfg(feature = "membrane")]
    {
        use luci2ota_layer3::organelle::manifest;
        let m = serde_json::to_value(manifest()).unwrap();
        for c in m["contracts"].as_array().unwrap() {
            assert_eq!(c["mutation_class"], serde_json::json!("read_only"), "{c}");
        }
        let s = m.to_string();
        for needle in ["invisible", "missing", "null"] {
            assert!(s.contains(needle), "missing {needle}: {s}");
        }
    }
    #[cfg(not(feature = "membrane"))]
    {
        let p = DefaultDenyPolicy::deny_all("agent\u{e0100}", PrincipalKind::DelegatedAgent);
        let msg = p.validate().unwrap_err().to_string();
        assert!(msg.contains("invisible"), "{msg}");
    }
}

#[test]
fn defect_policy_json_null_and_lookalike_duplicates() {
    // A partition and its extended-invisible lookalike are two
    // entries in JSON; the lookalike must fail validation.
    let v = serde_json::json!({"subject":"agent-1","principal":"delegated_agent",
        "allow_raw_shell":false,"allow_raw_credentials":false,
        "allow_operator_key_access":false,"allow_cas_mutation":false,
        "allow_network_egress":false,
        "readable_partitions":["matter-19","matter-19\u{e0100}"],
        "allowlisted_tools":[],"wasmi_fuel_limit":0});
    let p: DefaultDenyPolicy = serde_json::from_value(v).unwrap();
    assert!(p.validate().is_err(), "lookalike partition validated");
    // Present-null scalar names the field and the null shape.
    let v = serde_json::json!({"subject":"agent-1","principal":"delegated_agent",
        "allow_raw_shell":false,"allow_raw_credentials":false,
        "allow_operator_key_access":false,"allow_cas_mutation":false,
        "allow_network_egress":false,"readable_partitions":[],
        "allowlisted_tools":[],"wasmi_fuel_limit":null});
    #[cfg(feature = "membrane")]
    {
        use luci2ota_layer3::organelle::handle_op;
        let err = handle_op("policy_validate", &serde_json::json!({"policy": v})).unwrap_err();
        assert!(
            err.message.contains("wasmi_fuel_limit") && err.message.contains("null"),
            "{}",
            err.message
        );
    }
    #[cfg(not(feature = "membrane"))]
    {
        let err = serde_json::from_value::<DefaultDenyPolicy>(v).unwrap_err();
        assert!(err.to_string().contains("null"), "{err}");
    }
}
