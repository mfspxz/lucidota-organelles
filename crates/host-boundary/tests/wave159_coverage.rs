//! Wave159 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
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
fn valid_semantics_preserved_wave159() {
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
fn extended_invisibles_echo_and_rejection() {
    // Extended-invisible identities were admitted as distinct principals.
    let mut reg = PrincipalRegistry::new(GrantAuthority::with_key([9u8; 32]));
    for name in [
        "worker\u{2800}",
        "worker\u{e0001}",
        "work\u{2028}er",
        "worker\u{2065}",
    ] {
        assert!(
            reg.register(spec(name, &["ledger.write"])).is_err(),
            "admitted {name:?}"
        );
    }
    let mut bad = spec("worker", &["ledger.write"]);
    bad.display_name = "Worker\u{2800}".into();
    assert!(reg.register(bad).is_err(), "display lookalike admitted");
    let mut bad = spec("worker", &["ledger.write\u{2800}"]);
    bad.display_name = "Worker".into();
    assert!(reg.register(bad).is_err(), "capability lookalike admitted");
    // Error echo masked + truncation marked with U+2026.
    let ghost = format!("ghost\u{2800}{}", "x".repeat(200));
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
    assert!(!err.contains('\u{2800}'), "{err:?}");
    assert!(err.contains('\u{2026}'), "no marker {err:?}");
    assert!(err.chars().count() < 120, "{err:?}");
}
#[test]
fn missing_null_mistyped_distinct() {
    // Distinct refusal classes stay distinct, and escalation echoes
    // are masked (capability names are caller-shaped strings).
    let cfg = config();
    let worker = cfg.registry().principal("worker").unwrap();
    let e = cfg
        .issue_grant(&worker, &[format!("promote{}", "x".repeat(200))], 300)
        .unwrap_err()
        .to_string();
    assert!(e.contains("ceiling"), "{e}");
    assert!(e.contains('\u{2026}'), "no marker {e:?}");
    let e = cfg
        .issue_grant(&worker, &["promote\u{2800}".into()], 300)
        .unwrap_err()
        .to_string();
    assert!(e.contains("canonical"), "{e}");
    assert!(!e.contains('\u{2800}'), "echo leaked {e:?}");
    let e = cfg
        .issue_grant(&worker, &["ledger.write".into()], 86_401)
        .unwrap_err()
        .to_string();
    assert!(e.contains("ttl"), "{e}");
    let e = cfg
        .issue_grant(
            &worker,
            &["ledger.write".into(), "ledger.write".into()],
            300,
        )
        .unwrap_err()
        .to_string();
    assert!(e.contains("unique"), "{e}");
}
#[test]
fn non_object_and_core_scenario_text() {
    // Core: invisible-only / invisible-bearing work text entered as
    // honest work (brief counted braille-blank as visible text).
    for (brief, claim, path) in [
        ("\u{2800}\u{2800}", "done", "/x"),
        ("write it", "done\u{2800}", "/x"),
        ("write it", "done", "/data\u{2800}/out"),
        ("write it", "done\u{2028}now", "/x"),
    ] {
        let v = serde_json::json!({
            "brief_markdown": brief, "constraint_log": {"version": 1},
            "operation": {"kind": "ReceiptWrite", "path": path,
                          "content_sha256": "ab".repeat(32)},
            "claim_text": claim
        });
        assert!(
            serde_json::from_value::<ScenarioWork>(v).is_err(),
            "admitted brief={brief:?} claim={claim:?} path={path:?}"
        );
    }
}
#[test]
fn manifest_analogue_debug_and_refs_declared() {
    // No manifest (library crate): Debug stays secret-free and the
    // host refs reject extended-invisible lookalikes.
    let cfg = config();
    let dbg = format!("{cfg:?}");
    assert!(dbg.contains("k1") && !dbg.contains("070707"), "{dbg}");
    for (policy, cap) in [
        ("manifest\u{2800}", "grant:promotion"),
        ("manifest:test", "grant\u{e0001}"),
    ] {
        assert!(
            HostConfig::with_key(
                [7u8; 32],
                "k1",
                "operator",
                &[spec("operator", &["promote"])],
                ResourcePolicyRef(policy.into()),
                CapabilityRef(cap.into()),
            )
            .is_err(),
            "admitted policy={policy:?} cap={cap:?}"
        );
    }
}
#[test]
fn defect_lookalike_principal_not_accepted() {
    let mut reg = PrincipalRegistry::new(GrantAuthority::with_key([9u8; 32]));
    reg.register(spec("worker", &["ledger.write"])).unwrap();
    assert!(reg.register(spec("worker\u{2800}", &["promote"])).is_err());
    assert!(reg.principal("worker\u{2800}").is_none());
    let mut scoped = spec("scoped", &["ledger.write"]);
    scoped.audience = Some("gw\u{2800}".into());
    assert!(reg.register(scoped).is_err(), "audience lookalike admitted");
}
