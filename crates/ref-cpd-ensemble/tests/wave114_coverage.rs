use ref_cpd_ensemble::{handle_op, manifest, segments};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-cpd-ensemble"))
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
fn schema(c: usize, prop: &str) -> serde_json::Value {
    manifest().contracts[c].input_schema["properties"][prop].clone()
}

#[test]
fn valid_semantics_preserved_wave114() {
    let v = handle_op(
        "vote",
        &json!({"detectors":[
        {"detector":"a","points":[10]},{"detector":"b","points":[12]}],
        "series":vec![1.0;20]}),
    )
    .unwrap();
    assert_eq!(v["confirmed"], json!([12]));
    assert_eq!(v["segments"][0]["total"], 12.0);
}
#[test]
fn manifest_file_and_schema_bounds_current_wave114() {
    manifest_file_current("cpd-ensemble.v1.json");
    assert_eq!(schema(0, "detectors")["items"]["type"], json!("object"));
    assert_eq!(
        schema(0, "detectors")["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        schema(0, "detectors")["items"]["properties"]["detector"]["maxLength"],
        json!(4096)
    );
    assert_eq!(
        schema(0, "detectors")["items"]["properties"]["points"]["items"]["type"],
        json!("integer")
    );
    assert_eq!(
        schema(0, "detectors")["items"]["properties"]["points"]["items"]["maximum"],
        json!(1000000)
    );
    assert_eq!(schema(0, "tolerance")["default"], json!(7));
    assert_eq!(schema(0, "tolerance")["maximum"], json!(1000000));
    assert_eq!(schema(0, "min_votes")["default"], json!(2));
    assert_eq!(schema(0, "min_votes")["minimum"], json!(1));
    assert_eq!(schema(0, "series")["items"]["type"], json!("number"));
}
#[test]
fn binary_surface_bounded_wave114() {
    binary_bundle(
        br#"{"op":"vote","input":{"detectors":[{"detector":"a","points":[1]}]}}"#,
        "vote",
    );
}
#[test]
fn canonical_identity_wave114() {
    // Bidi/invisible lookalikes passed the controls-only name check.
    for name in ["a\u{202e}b", "a\u{200b}b", "a\u{feff}b", "a\u{2060}b"] {
        assert!(
            handle_op(
                "vote",
                &json!({"detectors":[
            {"detector":name,"points":[1]}]})
            )
            .is_err(),
            "{name:?}"
        );
    }
}
#[test]
fn segment_total_compensated_wave114() {
    // Input-order sum lost 100 genuine 1.0 terms between cancelling
    // 1e16 terms; total is 100, not 0.
    let mut y = vec![1e16];
    y.extend(vec![1.0; 100]);
    y.push(-1e16);
    let segs = segments(&y, &[]);
    assert_eq!(segs.len(), 1);
    assert!((segs[0].total - 100.0).abs() < 1e-9, "{}", segs[0].total);
    let v = handle_op(
        "vote",
        &json!({"detectors":[
        {"detector":"a","points":[102]},{"detector":"b","points":[102]}],
        "series":y}),
    )
    .unwrap();
    assert!(
        (v["segments"][0]["total"].as_f64().unwrap() - 100.0).abs() < 1e-9,
        "{v}"
    );
}
#[test]
fn segments_unsorted_cps_wave114() {
    // Direct API: unsorted changepoints silently merged segments.
    let y: Vec<f64> = (0..10).map(|i| i as f64).collect();
    let a = segments(&y, &[8, 2, 8]);
    let b = segments(&y, &[2, 8]);
    assert_eq!(a.len(), b.len());
    for (x, z) in a.iter().zip(&b) {
        assert_eq!((x.start, x.end, x.total), (z.start, z.end, z.total));
    }
}
