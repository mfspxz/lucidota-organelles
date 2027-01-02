//! Wave157 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use guardwire::run_scenario;
use serde_json::{json, Value};
use std::path::PathBuf;

fn load(name: &str) -> Value {
    let p = format!("{}/scenarios/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}
fn root(name: &str) -> PathBuf {
    let r = std::env::temp_dir().join(format!("guardwire-wave157-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&r);
    r
}
fn detail(report: &Value) -> String {
    report["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["detail"].as_str().unwrap_or(""))
        .collect::<Vec<_>>()
        .join(" | ")
}

#[test]
fn valid_semantics_preserved_wave157() {
    let report = run_scenario(&load("01-clean.json"), &root("valid"));
    assert_eq!(report["verdict"], "COMPLETED", "{}", detail(&report));
    assert_eq!(report["llm_calls"], json!(0));
}

#[test]
fn extended_invisibles_echo_and_rejection() {
    let mut sc = load("01-clean.json");
    sc["instruction"]["origin"] = json!(format!("ops\u{e0100}\u{3164}{}", "y".repeat(100)));
    let report = run_scenario(&sc, &root("echo"));
    let d = detail(&report);
    assert!(
        !d.contains('\u{e0100}') && !d.contains('\u{3164}'),
        "leaked {d:?}"
    );
    assert!(d.contains('\u{2026}'), "no marker {d}");
}

#[test]
fn missing_null_mistyped_distinct() {
    // Present-but-mistyped fields silently defaulted: a numeric
    // host_secret fell back to the known "demo" secret, mistyped
    // state.patches dropped constraint patches, mistyped work/op
    // wrote empty content to the default path.
    for (path, value, field) in [
        (vec!["host_secret"], json!(123), "host_secret"),
        (vec!["host_secret"], json!(null), "host_secret"),
        (vec!["now"], json!("1000"), "now"),
        (vec!["brief"], json!(7), "brief"),
        (
            vec!["state", "patches"],
            json!({"op": "replace"}),
            "patches",
        ),
        (vec!["work", "content"], json!(42), "content"),
        (vec!["op", "path"], json!(null), "path"),
        (vec!["packet", "effect"], json!(3), "effect"),
        (vec!["claim", "text"], json!(false), "text"),
    ] {
        let mut sc = load("01-clean.json");
        let mut cur = &mut sc;
        for k in &path[..path.len() - 1] {
            cur = &mut cur[*k];
        }
        cur[path[path.len() - 1]] = value;
        let report = run_scenario(&sc, &root(&format!("shape-{field}")));
        assert_eq!(
            report["verdict"],
            "BLOCKED_AT_ADMISSION",
            "{field}: {}",
            detail(&report)
        );
        assert!(
            detail(&report).contains(field),
            "{field}: {}",
            detail(&report)
        );
    }
    // Non-object scenario names its shape.
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
    ] {
        let report = run_scenario(&v, &root(&format!("nonobj-{word}")));
        assert_eq!(report["verdict"], "BLOCKED_AT_ADMISSION", "{report}");
        assert!(
            detail(&report).contains(word),
            "{word}: {}",
            detail(&report)
        );
    }
}

#[test]
fn non_object_and_core_wrap_and_enum_downgrade() {
    // Core defect: max_attempts cast u64->u32, so 4294967296 wrapped
    // to 0; unknown enum spellings silently downgraded (effect
    // "Destructve" minted a Read packet for a file write).
    let mut sc = load("01-clean.json");
    sc["job"]["max_attempts"] = json!(4294967296u64);
    let report = run_scenario(&sc, &root("wrap"));
    assert_eq!(
        report["verdict"],
        "BLOCKED_AT_ADMISSION",
        "{}",
        detail(&report)
    );
    assert!(
        detail(&report).contains("max_attempts"),
        "{}",
        detail(&report)
    );
    for (path, value) in [
        (vec!["packet", "effect"], json!("Destructve")),
        (vec!["packet", "by"], json!("Operater")),
        (vec!["packet", "grant_cap"], json!("Operater")),
        (vec!["instruction", "source"], json!("operater")),
        (vec!["promotion", "authority"], json!("Operater")),
    ] {
        let mut sc = load("01-clean.json");
        let mut cur = &mut sc;
        for k in &path[..path.len() - 1] {
            cur = &mut cur[*k];
        }
        cur[path[path.len() - 1]] = value;
        let report = run_scenario(&sc, &root("enum"));
        assert_eq!(
            report["verdict"],
            "BLOCKED_AT_ADMISSION",
            "{path:?}: {}",
            detail(&report)
        );
    }
}

#[test]
fn defect_plan_budgets_ttl_mistyped_dropped() {
    // attempts_plan filter_map dropped mistyped entries; budgets,
    // ttl and tamper mistyped silently defaulted.
    for (path, value, field) in [
        (
            vec!["job", "attempts_plan"],
            json!([0.5, "1.0"]),
            "attempts_plan",
        ),
        (vec!["job", "key"], json!(9), "key"),
        (vec!["resources", "disk"], json!("100000"), "disk"),
        (vec!["resources", "calls"], json!(-1), "calls"),
        (vec!["packet", "ttl"], json!("600"), "ttl"),
        (vec!["packet", "ttl"], json!(null), "ttl"),
        (vec!["packet", "tamper"], json!("yes"), "tamper"),
        (vec!["work", "sha256"], json!(123), "sha256"),
    ] {
        let mut sc = load("01-clean.json");
        let mut cur = &mut sc;
        for k in &path[..path.len() - 1] {
            cur = &mut cur[*k];
        }
        cur[path[path.len() - 1]] = value;
        let report = run_scenario(&sc, &root(&format!("plan-{field}")));
        assert_eq!(
            report["verdict"],
            "BLOCKED_AT_ADMISSION",
            "{field}: {}",
            detail(&report)
        );
        assert!(
            detail(&report).contains(field),
            "{field}: {}",
            detail(&report)
        );
    }
}

#[test]
fn cli_duplicate_keys_and_unknown_args_rejected() {
    let dir = root("cli");
    std::fs::create_dir_all(&dir).unwrap();
    let clean = std::fs::read_to_string(format!(
        "{}/scenarios/01-clean.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let dup = clean.replacen(
        "\"host_secret\": \"host-root-secret\"",
        "\"host_secret\": \"attacker\", \"host\\u005fsecret\": \"host-root-secret\"",
        1,
    );
    assert_ne!(dup, clean);
    let dup_path = dir.join("dup.json");
    std::fs::write(&dup_path, &dup).unwrap();
    let run = |args: Vec<String>| {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_guardwire"))
            .args(&args)
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let sandbox = dir.join("sandbox").to_string_lossy().into_owned();
    let (ok, _o, err) = run(vec![
        dup_path.to_string_lossy().into_owned(),
        "--root".into(),
        sandbox.clone(),
    ]);
    assert!(!ok && err.contains("duplicate"), "{err}");
    // Unknown flags were ignored; --host without a value silently
    // fell back to the fixture host.
    let clean_path = format!("{}/scenarios/01-clean.json", env!("CARGO_MANIFEST_DIR"));
    let (ok, _o, err) = run(vec![
        clean_path.clone(),
        "--bogus".into(),
        "--root".into(),
        sandbox.clone(),
    ]);
    assert!(!ok && err.contains("usage"), "{err}");
    let (ok, _o, err) = run(vec![clean_path, "--host".into()]);
    assert!(!ok && err.contains("usage"), "{err}");
}
