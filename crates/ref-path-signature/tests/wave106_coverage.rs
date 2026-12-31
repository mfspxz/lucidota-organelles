//! Wave106 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_path_signature::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-path-signature"))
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

#[test]
fn valid_semantics_preserved_wave106() {
    let p = json!({"path":[[1,2],[4,6],[4,10]],"depth":2});
    let o = handle_op("signature", &p).unwrap();
    assert_eq!(o["levels"], json!([[3.0, 8.0], [0.0, 12.0, 0.0, 16.0]]));
    let o = handle_op("logsig_level2", &p).unwrap();
    assert_eq!(o["logsig"], json!([[0.0, 12.0], [-12.0, 0.0]]));
    let o = handle_op("normalize", &json!({"path":[[1,1],[4,5]]})).unwrap();
    assert_eq!(o["total_variation"], json!(5.0));
}
#[test]
fn error_echoes_bounded_and_masked_wave106() {
    echo_bundle("lead_lag", json!({"path":[[0,0],[1,1]]}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave106() {
    manifest_file_current("path-signature.v1.json");
    let c = manifest().contracts;
    for contract in &c {
        let path = &contract.input_schema["properties"]["path"];
        assert_eq!(path["minItems"], json!(1));
        assert_eq!(path["items"]["type"], json!("array"));
        assert_eq!(path["items"]["items"]["type"], json!("number"));
        assert_eq!(path["items"]["minItems"], json!(1));
        assert_eq!(
            contract.input_schema["properties"]["depth"]["default"],
            json!(3)
        );
    }
}
#[test]
fn binary_surface_bounded_wave106() {
    binary_bundle(
        br#"{"op":"lead_lag","input":{"path":[[0,1],[2,3]]}}"#,
        "lead_lag",
    );
}
#[test]
fn level2_total_work_budget_wave106() {
    // dim^2 was capped but rows x dim^2 work was not: 500 rows x dim 200
    // (100000 elements, dim^2=40000 under cap) ran 20M level2 steps.
    let row: Vec<serde_json::Value> = (0..200).map(|_| json!(0)).collect();
    let path: Vec<serde_json::Value> = (0..500).map(|_| json!(row)).collect();
    let e = handle_op("logsig_level2", &json!({"path":path})).unwrap_err();
    assert!(e.message.contains("work"), "{}", e.message);
}
#[test]
fn shape_checked_before_conversion_wave106() {
    // Ragged shape was checked only after converting every element, so a
    // mistyped element in a ragged row masked the shape defect.
    let e = handle_op("lead_lag", &json!({"path":[[0,0,0],[1,"x"]]})).unwrap_err();
    assert!(e.message.contains("equal length"), "{}", e.message);
}
