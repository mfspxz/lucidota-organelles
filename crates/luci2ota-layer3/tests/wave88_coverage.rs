// Wave88: luci2ota-layer3 (14 tests at wave start).
use luci2ota_core::PrincipalKind;
use luci2ota_layer3::{AllowlistedMcpTool, CapabilityLeaseBroker, DefaultDenyPolicy};
use std::collections::BTreeSet;

#[test]
fn valid_semantics_preserved() {
    let mut p = DefaultDenyPolicy::deny_all("agent-1", PrincipalKind::DelegatedAgent);
    p.readable_partitions.insert("matter-19".to_string());
    p.allowlisted_tools
        .insert(AllowlistedMcpTool::SearchPartition);
    assert!(p.validate().is_ok());
    assert!(p.permits_partition("matter-19"));
    assert!(p.permits_tool(AllowlistedMcpTool::SearchPartition));
    let mut broker = CapabilityLeaseBroker::new([42u8; 32]);
    let lease = broker.issue("agent-1", "read:matter-19", 1000, 500);
    assert!(broker.verify(&lease, "read:matter-19", 1200).is_ok());
}

#[test]
fn defect_control_chars_in_identities() {
    for subject in [
        "agent\n1",
        "agent\t1",
        "agent\r1",
        "agent\u{7f}1",
        "agent\u{1b}1",
    ] {
        let p = DefaultDenyPolicy::deny_all(subject, PrincipalKind::DelegatedAgent);
        assert!(p.validate().is_err(), "subject {subject:?} accepted");
    }
    let mut p = DefaultDenyPolicy::deny_all("agent-1", PrincipalKind::DelegatedAgent);
    p.readable_partitions = BTreeSet::from(["matter\n19".to_string()]);
    assert!(p.validate().is_err(), "control partition accepted");
    // Lease scope with control chars must not verify.
    let mut broker = CapabilityLeaseBroker::new([42u8; 32]);
    let lease = broker.issue("agent-1", "read:\nall", 1000, 5000);
    assert!(broker.verify(&lease, "read:\nall", 1200).is_err());
}

#[test]
fn defect_partitions_unbounded() {
    let mut p = DefaultDenyPolicy::deny_all("agent-1", PrincipalKind::DelegatedAgent);
    p.readable_partitions = (0..5000).map(|i| format!("partition-{i}")).collect();
    assert!(p.validate().is_err(), "5000 partitions accepted");
    assert!(
        !p.permits_partition("partition-1"),
        "oversized policy permits"
    );
}

#[test]
fn defect_error_echo_unbounded() {
    let long = "s".repeat(5000);
    let p = DefaultDenyPolicy::deny_all(long, PrincipalKind::DelegatedAgent);
    let e = p.validate().unwrap_err();
    assert!(
        e.to_string().len() < 300,
        "subject echo {} chars",
        e.to_string().len()
    );
    let mut broker = CapabilityLeaseBroker::new([42u8; 32]);
    let mut lease = broker.issue("agent-1", "read:x", 1000, 5000);
    lease.lease_id = "l".repeat(5000);
    let e = broker.verify(&lease, "read:x", 1200).unwrap_err();
    assert!(
        e.to_string().len() < 300,
        "lease echo {} chars",
        e.to_string().len()
    );
}

#[test]
fn defect_duplicate_partitions_in_json_silently_deduped() {
    let p = DefaultDenyPolicy::deny_all("agent-1", PrincipalKind::DelegatedAgent);
    let mut v = serde_json::to_value(&p).unwrap();
    v["readable_partitions"] = serde_json::json!(["matter-19", "matter-19"]);
    assert!(
        serde_json::from_value::<DefaultDenyPolicy>(v).is_err(),
        "duplicate partitions deduped silently"
    );
    let mut v = serde_json::to_value(&p).unwrap();
    v["allowlisted_tools"] = serde_json::json!(["search_partition", "search_partition"]);
    assert!(
        serde_json::from_value::<DefaultDenyPolicy>(v).is_err(),
        "duplicate tools deduped silently"
    );
}

#[test]
fn defect_membrane_mistyped_fields_and_schemas() {
    #[cfg(feature = "membrane")]
    {
        use luci2ota_layer3::organelle::{handle_op, manifest};
        use serde_json::json;
        // Mistyped subject silently became the default identity.
        assert!(handle_op("deny_all", &json!({"subject": 42})).is_err());
        assert!(handle_op("deny_all", &json!({"subject": " padded "})).is_err());
        assert!(
            handle_op("deny_all", &json!({"extra": 1})).is_err(),
            "unknown field accepted"
        );
        let p = handle_op("deny_all", &json!({"subject": "agent-1"})).unwrap();
        // Mistyped partition silently became null permits_partition.
        assert!(handle_op("policy_permits", &json!({"policy": p, "partition": 42})).is_err());
        assert!(handle_op("policy_validate", &json!({"policy": p, "extra": 1})).is_err());
        let m = manifest();
        for c in &m.contracts {
            assert_eq!(
                c.input_schema["additionalProperties"],
                json!(false),
                "op {}",
                c.op
            );
            assert!(c.input_schema.get("properties").is_some(), "op {}", c.op);
        }
        let e = handle_op(&"o".repeat(5000), &json!({})).unwrap_err();
        assert!(e.message.len() < 200, "op echo {} chars", e.message.len());
    }
    #[cfg(not(feature = "membrane"))]
    {
        // Without the membrane feature the same identity strictness is
        // exercised at the library layer (the membrane block above runs
        // in the workspace build, where composition enables it).
        let p = DefaultDenyPolicy::deny_all(" padded ", PrincipalKind::DelegatedAgent);
        assert!(p.validate().is_err());
        assert!(!p.permits_partition("x"));
    }
}
