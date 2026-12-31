use host_boundary::{
    CapabilityRef, HostConfig, PrincipalRegistry, PrincipalSpec, ResourcePolicyRef,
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
fn valid_issue_verify_delegate_preserved() {
    let mut cfg = config();
    let op = cfg.registry().principal("operator").unwrap();
    let worker = cfg.registry().principal("worker").unwrap();
    let parent = cfg.issue_grant(&op, &["ledger.write".into()], 300).unwrap();
    let child = cfg
        .delegate(&parent, &worker, &["ledger.write".into()], 60)
        .unwrap();
    assert_eq!(cfg.verify_grant(&child).unwrap().caller, "worker");
}
#[test]
fn noncanonical_registration_rejected() {
    let mut reg = PrincipalRegistry::new(GrantAuthority::with_key([5u8; 32]));
    for bad in [
        spec(" worker", &["ledger.write"]),
        spec("worker\u{200b}", &["ledger.write"]),
        spec("\u{feff}worker", &["ledger.write"]),
        spec("work\ner", &["ledger.write"]),
        spec(&"w".repeat(257), &["ledger.write"]),
        spec("w1", &[""]),
        spec("w2", &[" ledger.write"]),
        spec("w3", &["ledger.write\u{200b}"]),
        spec("w4", &["ledger.write", "ledger.write"]),
        spec("w5", &[&"c".repeat(257)]),
    ] {
        assert!(reg.register(bad).is_err());
    }
    let mut aud = spec("w6", &["ledger.write"]);
    aud.audience = Some(" gw".into());
    assert!(reg.register(aud).is_err());
    let mut aud2 = spec("w7", &["ledger.write"]);
    aud2.audience = Some("gw\u{202e}".into());
    assert!(reg.register(aud2).is_err());
    // A canonical registration still works.
    assert!(reg.register(spec("worker", &["ledger.write"])).is_ok());
}
#[test]
fn duplicate_and_unbounded_requested_caps_rejected_echo_bounded() {
    let cfg = config();
    let worker = cfg.registry().principal("worker").unwrap();
    assert!(cfg
        .issue_grant(
            &worker,
            &["ledger.write".into(), "ledger.write".into()],
            300
        )
        .is_err());
    let many: Vec<String> = (0..10_000).map(|_| "ledger.write".to_string()).collect();
    assert!(cfg.issue_grant(&worker, &many, 300).is_err());
    let huge = "x".repeat(5000);
    let e = cfg.issue_grant(&worker, &[huge], 300).unwrap_err();
    assert!(e.to_string().len() < 300, "{}", e.to_string().len());
}
#[test]
fn grant_ttl_capped() {
    let cfg = config();
    let worker = cfg.registry().principal("worker").unwrap();
    assert!(cfg
        .issue_grant(&worker, &["ledger.write".into()], 86_400)
        .is_ok());
    assert!(cfg
        .issue_grant(&worker, &["ledger.write".into()], 86_401)
        .is_err());
    assert!(cfg
        .issue_grant(&worker, &["ledger.write".into()], u64::MAX)
        .is_err());
    assert!(cfg
        .registry()
        .issue_single_use_grant(&worker, &["ledger.write".into()], u64::MAX)
        .is_err());
}
#[test]
fn audience_mismatch_rejected_at_verify() {
    // Registry A binds worker to audience "gw"; a same-key foreign
    // registry mints worker a token with no/other audience. A's
    // verification must not accept it as gw-scoped authority.
    let mut scoped = spec("worker", &["ledger.write"]);
    scoped.audience = Some("gw".into());
    let mut cfg = HostConfig::with_key(
        [7u8; 32],
        "k1",
        "operator",
        &[spec("operator", &["promote"]), scoped],
        ResourcePolicyRef("m".into()),
        CapabilityRef("c".into()),
    )
    .unwrap();
    let mut foreign = PrincipalRegistry::new(GrantAuthority::with_key([7u8; 32]));
    let fw = foreign.register(spec("worker", &["ledger.write"])).unwrap();
    let unscoped = foreign
        .issue_grant(&fw, &["ledger.write".into()], 300)
        .unwrap();
    assert!(cfg.verify_grant(&unscoped).is_err());
    let mut other = spec("worker", &["ledger.write"]);
    other.audience = Some("other".into());
    let mut foreign2 = PrincipalRegistry::new(GrantAuthority::with_key([7u8; 32]));
    let fw2 = foreign2.register(other).unwrap();
    let wrong_aud = foreign2
        .issue_grant(&fw2, &["ledger.write".into()], 300)
        .unwrap();
    assert!(cfg.verify_grant(&wrong_aud).is_err());
    // Its own gw-scoped token still verifies.
    let worker = cfg.registry().principal("worker").unwrap();
    let own = cfg
        .issue_grant(&worker, &["ledger.write".into()], 300)
        .unwrap();
    assert_eq!(
        cfg.verify_grant(&own).unwrap().audience.as_deref(),
        Some("gw")
    );
}
#[test]
fn delegation_depth_eight_verifies_ninth_refused_at_mint() {
    let mut specs = vec![spec("operator", &["ledger.write"])];
    for i in 1..=9 {
        specs.push(spec(&format!("w{i}"), &["ledger.write"]));
    }
    let mut cfg = HostConfig::with_key(
        [7u8; 32],
        "k1",
        "operator",
        &specs,
        ResourcePolicyRef("m".into()),
        CapabilityRef("c".into()),
    )
    .unwrap();
    let op = cfg.registry().principal("operator").unwrap();
    let mut token = cfg
        .issue_grant(&op, &["ledger.write".into()], 3600)
        .unwrap();
    for i in 1..=8 {
        let child = cfg.registry().principal(&format!("w{i}")).unwrap();
        token = cfg
            .delegate(&token, &child, &["ledger.write".into()], 3600 - i * 10)
            .unwrap();
    }
    assert!(
        cfg.verify_grant(&token).is_ok(),
        "depth-8 chain must verify"
    );
    let w9 = cfg.registry().principal("w9").unwrap();
    assert!(
        cfg.delegate(&token, &w9, &["ledger.write".into()], 3000)
            .is_err(),
        "depth-9 delegation must be refused at mint, not minted unverifiable"
    );
}
