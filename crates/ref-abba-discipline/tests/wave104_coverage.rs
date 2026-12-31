//! Wave104 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_abba_discipline::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-abba-discipline"))
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let data = input.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let out = child.wait_with_output().unwrap();
    let _ = writer.join();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}
fn binary_bundle(valid_env: &[u8], op: &str) {
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(valid_env);
    let (ok, _o, err) = run_bin(&[], &big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin accepted");
    let (ok, _o, err) = run_bin(&[], br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let missing = format!(r#"{{"op":"{op}"}}"#);
    let (ok, _o, err) = run_bin(&[], missing.as_bytes());
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = valid_env.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    let (ok, _o, _e) = run_bin(&[], &extra);
    assert!(!ok, "extra envelope field accepted");
    let (ok, _o, _e) = run_bin(&["--bogus"], valid_env);
    assert!(!ok, "unknown CLI arg ignored");
    let (ok, _o, _e) = run_bin(&["--manifest", "extra"], b"");
    assert!(!ok, "--manifest with extra arg accepted");
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    let (ok, _out, _e) = run_bin(&[], valid_env);
    assert!(ok, "valid envelope refused");
}
fn echo_bundle(op: &str, mut v: serde_json::Value) {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo unbounded/unmasked"
    );
    v[big] = json!(1);
    let e = handle_op(op, &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
}
fn manifest_file_current(file: &str) {
    let path = format!("{}/manifests/{file}", env!("CARGO_MANIFEST_DIR"));
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        on_disk,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
}

fn good_row(path: &str) -> serde_json::Value {
    json!({"path":path,"has_claim_discipline_section":true,"declares_abba3_5_local":true,"missing_lenses":[]})
}
#[test]
fn valid_semantics_preserved_wave104() {
    let text = "## 0. Claim Discipline\nClaim-state: x\nProvenance-count-and-reason: x\nNaming-integrity: x\nReuse-before-reinvention: x\nOperational-proportionality: x\nABBA3^5 local operator instruction not an established external term";
    let o = handle_op("audit", &json!({"text":text,"id":"rfc1","path":"a.md"})).unwrap();
    assert_eq!(o["has_claim_discipline_section"], json!(true));
    assert_eq!(o["declares_abba3_5_local"], json!(true));
    assert_eq!(o["missing_lenses"], json!([]));
    let r = handle_op(
        "report",
        &json!({"rows":[good_row("a.md")],"expected_count":1}),
    )
    .unwrap();
    assert_eq!(r["passed"], json!(true));
    assert_eq!(r["subject_rfc_count"], json!(1));
}
#[test]
fn error_echoes_bounded_and_masked_wave104() {
    echo_bundle("audit", json!({"text":"x"}));
    // Unknown-lens echo was unbounded/unmasked.
    let big = "x".repeat(100_000) + "\u{202e}";
    let mut row = good_row("a.md");
    row["missing_lenses"] = json!([big]);
    let e = handle_op("report", &json!({"rows":[row]})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "lens echo unbounded/unmasked"
    );
}
#[test]
fn manifest_file_and_schema_bounds_current_wave104() {
    manifest_file_current("abba-discipline.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["id"]["type"],
        json!("string")
    );
    assert_eq!(
        c[0].input_schema["properties"]["exists"]["type"],
        json!("boolean")
    );
    let items = &c[1].input_schema["properties"]["rows"]["items"];
    assert_eq!(items["properties"]["path"]["maxLength"], json!(4096));
    assert_eq!(
        items["properties"]["missing_lenses"]["items"]["type"],
        json!("string")
    );
    assert_eq!(
        c[1].input_schema["properties"]["expected_count"]["maximum"],
        json!(100000)
    );
    assert_eq!(
        c[1].input_schema["properties"]["expected_count"]["default"],
        json!(20)
    );
}
#[test]
fn binary_surface_bounded_wave104() {
    binary_bundle(br#"{"op":"audit","input":{"text":"x"}}"#, "audit");
}
#[test]
fn canonical_identity_wave104() {
    // id/path rejected padding but not invisible/bidi lookalikes;
    // report paths were silently trimmed, aliasing padded forms.
    assert!(
        handle_op("audit", &json!({"text":"x","id":"rfc\u{202e}1"})).is_err(),
        "lookalike id accepted"
    );
    assert!(
        handle_op("audit", &json!({"text":"x","path":"a\u{200b}.md"})).is_err(),
        "lookalike path accepted"
    );
    let r = handle_op(
        "report",
        &json!({"rows":[good_row(" a.md ")],"expected_count":1}),
    );
    assert!(r.is_err(), "padded row path silently trimmed");
    let r = handle_op(
        "report",
        &json!({"rows":[good_row("a\u{202e}.md")],"expected_count":1}),
    );
    assert!(r.is_err(), "bidi row path accepted");
}
#[test]
fn total_row_path_budget_wave104() {
    // Row count and per-path chars were capped, total path text
    // was not: 3000 rows x ~3900-byte paths cloned into the
    // seen-set and up to three error strings each, unbounded.
    let rows: Vec<serde_json::Value> = (0..3000)
        .map(|i| good_row(&format!("{i}{}", "x".repeat(3900))))
        .collect();
    let e = handle_op("report", &json!({"rows":rows,"expected_count":3000})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
