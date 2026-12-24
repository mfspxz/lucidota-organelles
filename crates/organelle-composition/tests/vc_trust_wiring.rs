//! Row 30 composition wiring: `vc` registers via
//! `organelle_with_trust` from host config (env/file), fail-closed.
//! Positive path runs through the real production host, not the
//! organelle constructor directly.

use organelle_composition::{
    build_production_host, production_config_from_map, verified_context_trust_from_json, Profile,
};
use organelle_host::CallContext;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static CTR: AtomicU64 = AtomicU64::new(0);

fn tmpdir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "org-vc-trust-{}-{}-{}",
        std::process::id(),
        CTR.fetch_add(1, Ordering::SeqCst),
        tag
    ));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn binding() -> ref_verified_context::VerdictBinding {
    ref_verified_context::VerdictBinding {
        purpose: "release-gate".into(),
        epoch: 7,
        issued_at: now() - 60,
        expires_at: now() + 3600,
        caller: "dispatcher".into(),
        operation: "promote".into(),
        state_digest: "ab".repeat(32),
    }
}

fn fast_ks() -> ref_keystore::Keystore {
    ref_keystore::Keystore::create_with_params(
        "row30-wiring-test",
        ref_keystore::KdfParams {
            m_cost_kib: 4096,
            t_cost: 1,
            p_cost: 1,
        },
    )
    .unwrap()
}

fn trust_json(pubkey_hex: &str, binding: &ref_verified_context::VerdictBinding) -> String {
    serde_json::json!({
        "version": 1,
        "pinned_role": "Master",
        "pinned_pubkey_hex": pubkey_hex,
        "expected_binding": binding,
    })
    .to_string()
}

fn base_env(dir: &Path) -> HashMap<String, String> {
    let d = dir.to_string_lossy().into_owned();
    HashMap::from([
        ("ORGANELLE_PROFILE".into(), "full36".into()),
        ("ORGANELLE_WRITE_ROOTS".into(), d.clone()),
        ("ORGANELLE_RECEIPT_LOG".into(), format!("{d}/receipts.log")),
        ("ORGANELLE_EFFECT_LOG".into(), format!("{d}/effects.log")),
        ("ORGANELLE_REPLAY_LOG".into(), format!("{d}/replay.log")),
        ("ORGANELLE_EGRESS_ALLOWLIST".into(), "none".into()),
        ("NOTIFY_OUTBOX".into(), format!("{d}/outbox")),
        ("FILE_CAS_DIR".into(), format!("{d}/cas")),
        ("ORGANELLE_PL_LEDGER".into(), format!("{d}/pl-ledger.jsonl")),
        ("WRECK_SEAL_KEY".into(), "ab".repeat(32)),
    ])
}

fn parse(m: &HashMap<String, String>) -> Result<organelle_composition::EnvConfig, String> {
    production_config_from_map(None, &|n| m.get(n).cloned())
}

fn signed_packet(
    ks: &ref_keystore::Keystore,
    binding: &ref_verified_context::VerdictBinding,
) -> serde_json::Value {
    let verdict = ref_evidence_gate::gate(
        "golden path regression gate passes on the proof kernel",
        "VERIFIED",
        true,
    );
    let signed = ref_verified_context::sign_verdict_bound(
        ks,
        ref_keystore::KeyRole::Master,
        binding.clone(),
        &verdict,
    )
    .unwrap();
    serde_json::json!({ "signed_verdict": serde_json::to_value(&signed).unwrap() })
}

#[test]
fn vc_positive_path_via_env_trust_file() {
    let dir = tmpdir("positive");
    let legit = fast_ks();
    let attacker = fast_ks();
    let b = binding();
    let legit_pkt = signed_packet(&legit, &b);
    let pubkey = legit_pkt["signed_verdict"]["signer_pubkey"]
        .as_str()
        .unwrap()
        .to_string();
    let trust_path = dir.join("vc-trust.json");
    std::fs::write(&trust_path, trust_json(&pubkey, &b)).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&trust_path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }

    let mut env = base_env(&dir);
    env.insert(
        "ORGANELLE_VC_TRUST_FILE".into(),
        trust_path.to_string_lossy().into_owned(),
    );
    let cfg = parse(&env).unwrap().config;
    assert!(cfg.vc_trust.is_some(), "enrollment parsed from file");
    let host = build_production_host(cfg).unwrap();
    assert!(host.registered_codons().iter().any(|c| c == "vc"));

    // Positive: host-enrolled pin/binding/clock, packet-only input.
    let out = host
        .call(
            &CallContext::new("dispatcher", vec![]),
            "vc",
            "verify_signed_verdict_bound",
            legit_pkt.clone(),
        )
        .unwrap();
    assert_eq!(
        out.output["valid"],
        serde_json::json!(true),
        "{:?}",
        out.output
    );
    assert!(!out.receipt_id.is_empty());

    // Attacker self-signed packet: host pin refuses.
    let forged = signed_packet(&attacker, &b);
    let out = host
        .call(
            &CallContext::new("dispatcher", vec![]),
            "vc",
            "verify_signed_verdict_bound",
            forged,
        )
        .unwrap();
    assert_eq!(
        out.output["valid"],
        serde_json::json!(false),
        "{:?}",
        out.output
    );

    // Caller-supplied trust fields still rejected on the wired path.
    let mut self_pin = legit_pkt;
    self_pin["pinned_pubkey"] = serde_json::json!(pubkey);
    self_pin["now"] = serde_json::json!(now());
    assert!(host
        .call(
            &CallContext::new("dispatcher", vec![]),
            "vc",
            "verify_signed_verdict_bound",
            self_pin,
        )
        .is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn vc_absent_enrollment_is_fail_closed_shell() {
    let dir = tmpdir("shell");
    let legit = fast_ks();
    let b = binding();
    let pkt = signed_packet(&legit, &b);
    let cfg = parse(&base_env(&dir)).unwrap().config;
    assert!(cfg.vc_trust.is_none());
    let host = build_production_host(cfg).unwrap();
    assert!(host
        .call(
            &CallContext::new("dispatcher", vec![]),
            "vc",
            "verify_signed_verdict_bound",
            pkt,
        )
        .is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn vc_bad_enrollment_refuses_startup_never_downgrades() {
    let dir = tmpdir("bad");
    let legit = fast_ks();
    let b = binding();
    let pkt = signed_packet(&legit, &b);
    let pubkey = pkt["signed_verdict"]["signer_pubkey"]
        .as_str()
        .unwrap()
        .to_string();
    let good = trust_json(&pubkey, &b);

    // Inline JSON positive parse.
    let mut env = base_env(&dir);
    env.insert("ORGANELLE_VC_TRUST_JSON".into(), good.clone());
    assert!(parse(&env).unwrap().config.vc_trust.is_some());

    // Both sources set: ambiguous custody, refused.
    env.insert(
        "ORGANELLE_VC_TRUST_FILE".into(),
        dir.join("vc-trust.json").to_string_lossy().into_owned(),
    );
    assert!(parse(&env).is_err());

    for bad in [
        "not json".to_string(),
        // Wrong version.
        good.replace("\"version\":1", "\"version\":2"),
        // Unknown field (e.g. smuggled secret material) refused.
        good.replace("\"version\":1", "\"version\":1,\"private_key_hex\":\"00\""),
        // Bad pubkey.
        trust_json("zz", &b),
        // Empty caller widens scope.
        trust_json(
            &pubkey,
            &ref_verified_context::VerdictBinding {
                caller: " ".into(),
                ..b.clone()
            },
        ),
        // Non-digest state binding.
        trust_json(
            &pubkey,
            &ref_verified_context::VerdictBinding {
                state_digest: "ab".into(),
                ..b.clone()
            },
        ),
        // Expired binding: stale enrollment.
        trust_json(
            &pubkey,
            &ref_verified_context::VerdictBinding {
                issued_at: now() - 7200,
                expires_at: now() - 3600,
                ..b.clone()
            },
        ),
        // Not-yet-valid binding.
        trust_json(
            &pubkey,
            &ref_verified_context::VerdictBinding {
                issued_at: now() + 7200,
                expires_at: now() + 10800,
                ..b.clone()
            },
        ),
    ] {
        let mut env = base_env(&dir);
        env.insert("ORGANELLE_VC_TRUST_JSON".into(), bad.clone());
        assert!(parse(&env).is_err(), "must refuse: {bad}");
        assert!(verified_context_trust_from_json(&bad).is_err());
    }

    // Empty / unreadable file refused, not treated as absent.
    for (k, v) in [
        ("ORGANELLE_VC_TRUST_JSON", "  ".to_string()),
        ("ORGANELLE_VC_TRUST_FILE", "  ".to_string()),
        (
            "ORGANELLE_VC_TRUST_FILE",
            dir.join("missing.json").to_string_lossy().into_owned(),
        ),
    ] {
        let mut env = base_env(&dir);
        env.insert(k.into(), v);
        assert!(parse(&env).is_err(), "{k}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn vc_trust_file_custody_symlink_and_writable_refused() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tmpdir("custody");
    let legit = fast_ks();
    let b = binding();
    let pkt = signed_packet(&legit, &b);
    let pubkey = pkt["signed_verdict"]["signer_pubkey"]
        .as_str()
        .unwrap()
        .to_string();
    let real = dir.join("vc-trust.json");
    std::fs::write(&real, trust_json(&pubkey, &b)).unwrap();

    let link = dir.join("vc-trust-link.json");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let mut env = base_env(&dir);
    env.insert(
        "ORGANELLE_VC_TRUST_FILE".into(),
        link.to_string_lossy().into_owned(),
    );
    assert!(parse(&env).is_err(), "symlink enrollment refused");

    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o666)).unwrap();
    let mut env = base_env(&dir);
    env.insert(
        "ORGANELLE_VC_TRUST_FILE".into(),
        real.to_string_lossy().into_owned(),
    );
    assert!(parse(&env).is_err(), "group/world-writable refused");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn vc_trust_supplied_for_mcp13_refuses() {
    let dir = tmpdir("mcp13");
    let legit = fast_ks();
    let b = binding();
    let pkt = signed_packet(&legit, &b);
    let pubkey = pkt["signed_verdict"]["signer_pubkey"]
        .as_str()
        .unwrap()
        .to_string();
    let mut env = base_env(&dir);
    env.insert("ORGANELLE_PROFILE".into(), "mcp13".into());
    env.insert("ORGANELLE_VC_TRUST_JSON".into(), trust_json(&pubkey, &b));
    let cfg = parse(&env).unwrap().config;
    assert_eq!(cfg.profile, Profile::Mcp13);
    let err = build_production_host(cfg).err().expect("must refuse");
    assert!(err.contains("vc_trust"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn vc_trust_file_custody_oversize_fifo_and_writable_parent_refused() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tmpdir("custody2");
    let legit = fast_ks();
    let b = binding();
    let pkt = signed_packet(&legit, &b);
    let pubkey = pkt["signed_verdict"]["signer_pubkey"]
        .as_str()
        .unwrap()
        .to_string();
    let good = trust_json(&pubkey, &b);

    // Oversize: bounded read refuses even though JSON prefix is valid.
    let big = dir.join("big.json");
    std::fs::write(&big, format!("{good}{}", " ".repeat(70 * 1024))).unwrap();
    let mut env = base_env(&dir);
    env.insert(
        "ORGANELLE_VC_TRUST_FILE".into(),
        big.to_string_lossy().into_owned(),
    );
    assert!(parse(&env).is_err(), "oversize enrollment refused");

    // FIFO: O_NONBLOCK open + fstat regular-file check refuses
    // instead of blocking startup.
    let fifo = dir.join("trust.fifo");
    let st = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .unwrap();
    assert!(st.success());
    let mut env = base_env(&dir);
    env.insert(
        "ORGANELLE_VC_TRUST_FILE".into(),
        fifo.to_string_lossy().into_owned(),
    );
    assert!(parse(&env).is_err(), "FIFO enrollment refused");

    // Writable non-sticky parent: enrollment could be replaced.
    let sub = dir.join("shared");
    std::fs::create_dir_all(&sub).unwrap();
    let real = sub.join("vc-trust.json");
    std::fs::write(&real, &good).unwrap();
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o644)).unwrap();
    std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o777)).unwrap();
    let mut env = base_env(&dir);
    env.insert(
        "ORGANELLE_VC_TRUST_FILE".into(),
        real.to_string_lossy().into_owned(),
    );
    assert!(parse(&env).is_err(), "writable parent refused");
    std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o755)).unwrap();
    // Positive control: same file, private parent, parses.
    assert!(parse(&env).is_ok(), "operator-owned parent accepted");
    let _ = std::fs::remove_dir_all(&dir);
}
