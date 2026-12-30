// Wave56: luci2ota-layer3 (8 tests / 1123 LOC at wave start).
use luci2ota_core::PrincipalKind;
use luci2ota_layer3::{
    AllowlistedMcpTool, CapabilityLease, CapabilityLeaseBroker, DefaultDenyPolicy,
};
use std::collections::BTreeSet;

#[test]
fn valid_semantics_preserved() {
    let mut p = DefaultDenyPolicy::deny_all("agent-1", PrincipalKind::DelegatedAgent);
    assert!(p.validate().is_ok());
    assert!(!p.permits_tool(AllowlistedMcpTool::SearchPartition));
    p.allowlisted_tools
        .insert(AllowlistedMcpTool::SearchPartition);
    p.readable_partitions.insert("matter-19".to_string());
    p.wasmi_fuel_limit = 500_000;
    assert!(p.validate().is_ok());
    assert!(p.permits_tool(AllowlistedMcpTool::SearchPartition));
    assert!(p.permits_partition("matter-19"));
    assert!(!p.permits_partition("matter-20"));
    // Operator may hold operator key access; serde roundtrip is exact.
    let mut op = DefaultDenyPolicy::deny_all("op", PrincipalKind::Operator);
    op.allow_operator_key_access = true;
    assert!(op.validate().is_ok());
    let v = serde_json::to_value(&p).unwrap();
    let back: DefaultDenyPolicy = serde_json::from_value(v).unwrap();
    assert_eq!(back, p);
    let mut broker = CapabilityLeaseBroker::new([42u8; 32]);
    let lease = broker.issue("agent-1", "read:matter-19", 1000, 500);
    assert!(broker.verify(&lease, "read:matter-19", 1200).is_ok());
}

#[test]
fn policy_subject_and_partitions_must_be_canonical() {
    for subject in ["", " ", " agent-1", "agent-1 ", "agent\0-1"] {
        let p = DefaultDenyPolicy::deny_all(subject, PrincipalKind::DelegatedAgent);
        assert!(p.validate().is_err(), "subject={subject:?} accepted");
    }
    let long = "a".repeat(257);
    let p = DefaultDenyPolicy::deny_all(long, PrincipalKind::DelegatedAgent);
    assert!(p.validate().is_err(), "overlong subject accepted");
    for partition in ["", " ", " matter-19", "matter-19 ", "*", "matter\0-19"] {
        let mut p = DefaultDenyPolicy::deny_all("agent-1", PrincipalKind::DelegatedAgent);
        p.readable_partitions = BTreeSet::from([partition.to_string()]);
        assert!(p.validate().is_err(), "partition={partition:?} accepted");
        assert!(!p.permits_partition(partition));
    }
}

#[test]
fn permits_fail_closed_when_policy_invalid() {
    // A policy carrying a forbidden privilege must permit nothing, even
    // if the caller forgot to call validate() first.
    let mut p = DefaultDenyPolicy::deny_all("agent-1", PrincipalKind::DelegatedAgent);
    p.allowlisted_tools.insert(AllowlistedMcpTool::DropEvidence);
    p.readable_partitions.insert("matter-19".to_string());
    p.allow_raw_shell = true;
    assert!(p.validate().is_err());
    assert!(!p.permits_tool(AllowlistedMcpTool::DropEvidence));
    assert!(!p.permits_partition("matter-19"));
    let mut p2 = DefaultDenyPolicy::deny_all("op", PrincipalKind::Operator);
    p2.allowlisted_tools
        .insert(AllowlistedMcpTool::VerifyReceipt);
    p2.allow_cas_mutation = true;
    assert!(!p2.permits_tool(AllowlistedMcpTool::VerifyReceipt));
}

#[test]
fn unknown_fields_in_policy_and_lease_json_rejected() {
    let p = DefaultDenyPolicy::deny_all("agent-1", PrincipalKind::DelegatedAgent);
    let mut v = serde_json::to_value(&p).unwrap();
    v["allow_everything"] = serde_json::json!(true);
    assert!(
        serde_json::from_value::<DefaultDenyPolicy>(v).is_err(),
        "unknown policy field silently ignored"
    );
    let mut broker = CapabilityLeaseBroker::new([42u8; 32]);
    let lease = broker.issue("agent-1", "read:x", 1000, 500);
    let mut lv = serde_json::to_value(&lease).unwrap();
    lv["admin"] = serde_json::json!(true);
    assert!(
        serde_json::from_value::<CapabilityLease>(lv).is_err(),
        "unknown lease field silently ignored"
    );
}

#[test]
fn lease_canonical_identity_and_ttl_clamped() {
    let mut broker = CapabilityLeaseBroker::new([42u8; 32]);
    // Padded subject/scope identities are non-canonical: verify refuses
    // even a broker-minted lease carrying them.
    let padded = broker.issue(" agent-1 ", "read:x", 1000, 5000);
    assert!(broker.verify(&padded, "read:x", 1200).is_err());
    let padded_scope = broker.issue("agent-1", " read:x ", 1000, 5000);
    assert!(broker.verify(&padded_scope, " read:x ", 1200).is_err());
    let empty = broker.issue("", "read:x", 1000, 5000);
    assert!(broker.verify(&empty, "read:x", 1200).is_err());
    // "Short-lived" leases: an unbounded TTL must not mint a
    // effectively-never-expiring lease.
    let lease = broker.issue("agent-1", "read:x", 1000, u64::MAX);
    assert!(
        lease.expires_at_ms <= 1000 + 86_400_000,
        "expires_at_ms={} unbounded",
        lease.expires_at_ms
    );
    assert!(broker.verify(&lease, "read:x", 2000).is_ok());
    assert!(broker.verify(&lease, "read:x", 1000 + 86_400_001).is_err());
    // Revocation with a padded id still revokes (fail-closed), it is
    // not a silent no-op.
    let lease2 = broker.issue("agent-1", "read:x", 1000, 5000);
    broker.revoke(&format!(" {} ", lease2.lease_id));
    assert!(broker.verify(&lease2, "read:x", 1200).is_err());
}

#[test]
fn fuel_cap_and_operator_key_principal_bounds() {
    // Unbounded fuel defeats fuel metering.
    let mut p = DefaultDenyPolicy::deny_all("agent-1", PrincipalKind::DelegatedAgent);
    p.wasmi_fuel_limit = u64::MAX;
    assert!(p.validate().is_err(), "u64::MAX fuel accepted");
    // Operator key access is operator-only: system services and
    // untrusted origins are not the operator.
    for principal in [
        PrincipalKind::SystemService,
        PrincipalKind::UntrustedOrigin,
        PrincipalKind::DelegatedAgent,
    ] {
        let mut p = DefaultDenyPolicy::deny_all("svc", principal);
        p.allow_operator_key_access = true;
        assert!(p.validate().is_err(), "{principal:?} with operator key");
    }
}
