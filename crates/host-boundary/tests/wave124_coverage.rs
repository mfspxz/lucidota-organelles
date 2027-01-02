use host_boundary::{
    CapabilityRef, HostConfig, PrincipalRegistry, PrincipalSpec, ResourcePolicyRef, ScenarioWork,
};
use organelle_host::GrantAuthority;
fn spec(name: &str, caps: &[&str]) -> PrincipalSpec {
    PrincipalSpec {
        name: name.into(),
        display_name: format!("{name} (test)"),
        max_capabilities: caps.iter().map(|c| c.to_string()).collect(),
        audience: None,
    }
}
fn config() -> HostConfig {
    HostConfig::with_key(
        [7u8; 32],
        "k1",
        "operator",
        &[
            spec("operator", &["promote", "ledger.write"]),
            spec("worker", &["ledger.write"]),
        ],
        ResourcePolicyRef("manifest:test".into()),
        CapabilityRef("grant:promotion".into()),
    )
    .unwrap()
}
#[test]
fn valid_issue_verify_scenario_preserved() {
    let mut cfg = config();
    let worker = cfg.registry().principal("worker").unwrap();
    let token = cfg
        .issue_grant(&worker, &["ledger.write".into()], 300)
        .unwrap();
    assert_eq!(cfg.verify_grant(&token).unwrap().caller, "worker");
    let work: ScenarioWork = serde_json::from_value(serde_json::json!({
        "brief_markdown": "write it", "constraint_log": {"version": 1},
        "operation": {"kind": "ReceiptWrite", "path": "/data/out/report.json",
                      "content_sha256": "ab".repeat(32)},
        "claim_text": "written"
    }))
    .unwrap();
    assert_eq!(work.operation.path, "/data/out/report.json");
}
#[test]
fn defect_error_echo_masked_and_truncation_marked() {
    let ghost = format!("ghost\u{202e}{}", "x".repeat(200));
    let err = HostConfig::with_key(
        [7u8; 32],
        "k1",
        &ghost,
        &[spec("operator", &["promote"])],
        ResourcePolicyRef("m".into()),
        CapabilityRef("c".into()),
    )
    .unwrap_err()
    .to_string();
    assert!(!err.contains('\u{202e}'), "{err:?}");
    assert!(
        err.contains('\u{2026}'),
        "truncation must be marked: {err:?}"
    );
    assert!(err.chars().count() < 120, "{err:?}");
}
#[test]
fn defect_display_name_validated() {
    let mut reg = PrincipalRegistry::new(GrantAuthority::with_key([5u8; 32]));
    for (i, display) in [
        "".to_string(),
        "   ".to_string(),
        " padded ".to_string(),
        "bad\u{202e}name".to_string(),
        "bad\nname".to_string(),
        "x".repeat(257),
        "\u{fe0f}".to_string(),
    ]
    .into_iter()
    .enumerate()
    {
        let mut s = spec(&format!("w{i}"), &["ledger.write"]);
        s.display_name = display;
        assert!(reg.register(s).is_err(), "display {i}");
    }
    assert!(reg.register(spec("worker", &["ledger.write"])).is_ok());
}
#[test]
fn defect_zero_key_and_host_refs_and_env_key_canonical() {
    // All-zero grant key is forgeable by anyone who knows the shape.
    assert!(HostConfig::with_key(
        [0u8; 32],
        "k1",
        "operator",
        &[spec("operator", &["promote"])],
        ResourcePolicyRef("m".into()),
        CapabilityRef("c".into()),
    )
    .is_err());
    for (key_id, policy, cap) in [
        ("", "m", "c"),
        (" k1 ", "m", "c"),
        ("k\u{202e}1", "m", "c"),
        ("k1", "", "c"),
        ("k1", "manifest\n:test", "c"),
        ("k1", "m", "  "),
        ("k1", "m", "grant\u{200b}:promotion"),
    ] {
        assert!(
            HostConfig::with_key(
                [7u8; 32],
                key_id,
                "operator",
                &[spec("operator", &["promote"])],
                ResourcePolicyRef(policy.into()),
                CapabilityRef(cap.into()),
            )
            .is_err(),
            "{key_id:?} {policy:?} {cap:?}"
        );
    }
    const VAR: &str = "HOST_BOUNDARY_TEST_KEY_HEX_WAVE124";
    for raw in [
        "AB".repeat(32),
        format!(" {} ", "ab".repeat(32)),
        "00".repeat(32),
    ] {
        std::env::set_var(VAR, &raw);
        let r = HostConfig::from_env_var(
            VAR,
            "k1",
            "operator",
            &[spec("operator", &["promote"])],
            ResourcePolicyRef("m".into()),
            CapabilityRef("c".into()),
        );
        assert!(
            r.is_err(),
            "env key {raw:.8} must be canonical lowercase non-zero"
        );
    }
    std::env::remove_var(VAR);
}
#[test]
fn defect_scenario_work_bounds_and_invisible_text() {
    let base = serde_json::json!({
        "brief_markdown": "write it", "constraint_log": {"version": 1},
        "operation": {"kind": "ReceiptWrite", "path": "/data/out/report.json",
                      "content_sha256": "ab".repeat(32)},
        "claim_text": "written"
    });
    for patch in [
        serde_json::json!({"brief_markdown": "x".repeat(100_001)}),
        serde_json::json!({"brief_markdown": "\u{200b}\u{feff}"}),
        serde_json::json!({"claim_text": "done\u{202e}"}),
        serde_json::json!({"claim_text": "x".repeat(100_001)}),
        serde_json::json!({"constraint_log": {"blob": "x".repeat(1_000_001)}}),
    ] {
        let mut v = base.clone();
        for (k, val) in patch.as_object().unwrap() {
            v[k] = val.clone();
        }
        assert!(
            serde_json::from_value::<ScenarioWork>(v).is_err(),
            "{patch:.60}"
        );
    }
    for path in [
        "",
        " /data/x",
        "/data/\u{202e}x",
        "/data/x\n",
        &"p".repeat(4097),
    ] {
        let mut v = base.clone();
        v["operation"]["path"] = serde_json::json!(path);
        assert!(
            serde_json::from_value::<ScenarioWork>(v).is_err(),
            "path {path:.30}"
        );
    }
}
#[test]
fn defect_revoke_grant_invalid_jti_not_stored() {
    let mut reg = PrincipalRegistry::new(GrantAuthority::with_key([5u8; 32]));
    reg.revoke_grant("");
    reg.revoke_grant(&"j".repeat(5000));
    reg.revoke_grant("bad\u{202e}jti");
    reg.revoke_grant("bad\njti");
    assert!(format!("{reg:?}").contains("revoked_jtis: 0"), "{reg:?}");
    reg.revoke_grant("real-jti-1");
    assert!(format!("{reg:?}").contains("revoked_jtis: 1"), "{reg:?}");
}
