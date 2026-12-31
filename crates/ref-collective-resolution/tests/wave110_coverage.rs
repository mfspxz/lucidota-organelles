use ref_collective_resolution::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-collective-resolution"))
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
fn valid_semantics_preserved_wave110() {
    let o = handle_op(
        "resolve",
        &json!({"records":["a","b","c"],"pairs":[
        {"a":"a","b":"b","weight":2.0},{"a":"b","b":"c","weight":2.0},
        {"a":"a","b":"c","weight":2.0}]}),
    )
    .unwrap();
    assert_eq!(o["clusters"], json!([["a", "b", "c"]]));
    assert_eq!(o["objective"], json!(6.0));
    let o = handle_op(
        "score",
        &json!({"records":["a","b","c"],"pairs":[
        {"a":"a","b":"b","weight":2.0},{"a":"b","b":"c","weight":2.0},
        {"a":"a","b":"c","weight":-5.0}],"clusters":[["a","b","c"]]}),
    )
    .unwrap();
    assert_eq!(o["gap_to_optimal"], json!(3.0));
    assert_eq!(o["is_optimal"], json!(false));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave110() {
    manifest_file_current("collective-resolution.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["records"]["items"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[0].input_schema["properties"]["pairs"]["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        c[0].input_schema["properties"]["pairs"]["items"]["properties"]["weight"]["type"],
        json!("number")
    );
    assert_eq!(
        c[1].input_schema["properties"]["clusters"]["items"]["minItems"],
        json!(1)
    );
    assert_eq!(
        c[1].input_schema["properties"]["clusters"]["items"]["items"]["maxLength"],
        json!(4096)
    );
}
#[test]
fn binary_surface_bounded_wave110() {
    binary_bundle(
        br#"{"op":"resolve","input":{"records":["a"],"pairs":[]}}"#,
        "resolve",
    );
}
#[test]
fn identity_lookalikes_wave110() {
    for bad in ["a\u{202e}b", "a\u{feff}b", "a\u{0085}b", "a\u{200b}b"] {
        assert!(
            handle_op("resolve", &json!({"records":[bad,"c"],"pairs":[]})).is_err(),
            "{bad:?} accepted as record"
        );
    }
}
#[test]
fn clusters_members_and_endpoint_caps_wave110() {
    // 100001 members were all ident-checked before duplicate detection.
    let members: Vec<String> = vec!["a".to_string(); 100_001];
    let e = handle_op(
        "score",
        &json!({"records":["a"],"pairs":[],"clusters":[members]}),
    )
    .unwrap_err();
    assert!(e.message.contains("members"), "{}", e.message);
    // Oversized pair endpoint was hashed for lookup before any length cap.
    let big = "x".repeat(4097);
    let e = handle_op(
        "resolve",
        &json!({"records":["a","b"],"pairs":[{"a":big,"b":"b","weight":1.0}]}),
    )
    .unwrap_err();
    assert!(e.message.contains("4096"), "{}", e.message);
}
#[test]
fn tiny_genuine_gap_not_tied_wave110() {
    // True optimum merges all (1 + 1e-17); f64 objective sums rounded to
    // 1.0 and the fewer-merges tie-break chose the split, margin 0.
    let inp = json!({"records":["a","b","c"],"pairs":[
        {"a":"a","b":"b","weight":1.0},{"a":"b","b":"c","weight":1e-17}]});
    let o = handle_op("resolve", &inp).unwrap();
    assert_eq!(o["clusters"], json!([["a", "b", "c"]]), "{o}");
    let margin = o["margin"].as_f64().unwrap();
    assert!(margin > 0.0 && margin < 1e-15, "margin {margin}");
    let mut s = inp.clone();
    s["clusters"] = json!([["a", "b"], ["c"]]);
    let o = handle_op("score", &s).unwrap();
    assert_eq!(o["is_optimal"], json!(false), "{o}");
    assert!(o["gap_to_optimal"].as_f64().unwrap() > 0.0);
}
