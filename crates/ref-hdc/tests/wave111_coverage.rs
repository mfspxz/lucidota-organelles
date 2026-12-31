use ref_hdc::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-hdc"))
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
    let missing = ["{\"op\":\"", op, "\"}"].concat();
    let (ok, _o, err) = run_bin(&[], missing.as_bytes());
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = valid_env.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    assert!(!run_bin(&[], &extra).0, "extra envelope field accepted");
    assert!(
        !run_bin(&["--bogus"], valid_env).0,
        "unknown CLI arg ignored"
    );
    assert!(
        !run_bin(&["--manifest", "extra"], b"").0,
        "--manifest extra accepted"
    );
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    assert!(run_bin(&[], valid_env).0, "valid envelope refused");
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
fn valid_semantics_preserved_wave111() {
    let o = handle_op("symbol_vector", &json!({"symbol": "cat", "dim": 4})).unwrap();
    assert_eq!(o["vector"], json!([-1, -1, -1, 1]));
    let o = handle_op(
        "bundle",
        &json!({"vectors": [[1, 1, -1], [1, -1, -1], [-1, 1, 1]]}),
    )
    .unwrap();
    assert_eq!(o["vector"], json!([1, 1, -1]));
    let o = handle_op("similarity", &json!({"a": [1, -1], "b": [1, 1]})).unwrap();
    assert_eq!(o["similarity"], json!(0.0));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave111() {
    manifest_file_current("hdc.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["dim"]["default"],
        json!(10000)
    );
    assert_eq!(
        c[0].input_schema["properties"]["dim"]["maximum"],
        json!(1000000)
    );
    assert_eq!(
        c[1].input_schema["properties"]["symbol"]["maxLength"],
        json!(4096)
    );
    assert_eq!(
        c[1].input_schema["properties"]["symbol"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[2].input_schema["properties"]["a"]["items"]["enum"],
        json!([-1, 1])
    );
    assert_eq!(c[2].input_schema["properties"]["a"]["minItems"], json!(1));
    assert_eq!(
        c[4].input_schema["properties"]["shifts"]["default"],
        json!(1)
    );
}
#[test]
fn binary_surface_bounded_wave111() {
    binary_bundle(br#"{"op":"bind","input":{"a":[1,-1],"b":[-1,1]}}"#, "bind");
}
#[test]
fn symbol_identity_lookalikes_wave111() {
    // Bidi/invisible lookalikes were accepted as distinct symbols.
    for bad in ["cat\u{202e}", "ca\u{feff}t", "cat\u{200b}"] {
        assert!(
            handle_op("symbol_vector", &json!({"symbol": bad, "dim": 4})).is_err(),
            "{bad:?} accepted as symbol"
        );
    }
}
#[test]
fn seed_u64_accepted_wave111() {
    // Python int seeds are arbitrary precision and the schema says
    // integer, but seeds above i64::MAX were rejected.
    let seed = u64::MAX;
    let o = handle_op("random_vector", &json!({"seed": seed, "dim": 8})).unwrap();
    let v = o["vector"].as_array().unwrap();
    assert_eq!(v.len(), 8);
    assert!(v.iter().all(|x| *x == json!(1) || *x == json!(-1)), "{o}");
    let o2 = handle_op("random_vector", &json!({"seed": seed, "dim": 8})).unwrap();
    assert_eq!(o["vector"], o2["vector"]);
}
#[test]
fn bipolar_prescan_before_convert_wave111() {
    // Every vector was converted before any bipolar check, so a mistyped
    // later vector masked the non-bipolar first vector.
    let e = handle_op("bundle", &json!({"vectors": [[2], ["x"]]})).unwrap_err();
    assert!(e.message.contains("bipolar"), "{}", e.message);
    let e = handle_op("bind", &json!({"a": [2], "b": ["x"]})).unwrap_err();
    assert!(e.message.contains("bipolar"), "{}", e.message);
}
