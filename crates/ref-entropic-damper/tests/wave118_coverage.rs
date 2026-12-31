use ref_entropic_damper::{handle_op, manifest};
use serde_json::json;
fn update(prior: f64, raw: serde_json::Value) -> serde_json::Value {
    json!({"hypothesis":{"id":"h1","prior":prior,"posterior":0,"evidence_ids":[]},
     "evidence":{"id":"e1","classification":"X","text":""},
     "raw_likelihood":raw,"t":0,"class_weights":{"X":1.0}})
}
#[test]
fn valid_semantics_preserved_wave118() {
    let r = handle_op("update", &update(0.5, json!(3))).unwrap();
    assert_eq!(r["posterior"], json!(0.75));
    let r = handle_op("features", &json!({"text":"evidence plan"})).unwrap();
    assert_eq!(r["features"]["EVIDENCE"], json!(1));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave118() {
    manifest_file_current("entropic-damper.v1.json");
    assert_eq!(
        schema(1, "classifications")["items"]["type"],
        json!("string")
    );
    assert_eq!(
        schema(1, "classifications")["items"]["maxLength"],
        json!(4096)
    );
    assert_eq!(schema(2, "t")["minimum"], json!(0));
    assert_eq!(schema(2, "lam")["minimum"], json!(0));
    assert_eq!(schema(2, "lam")["maximum"], json!(1));
    assert_eq!(schema(2, "lam")["default"], json!(0.9));
    assert_eq!(schema(2, "alpha")["default"], json!(0.05));
    assert_eq!(
        schema(4, "hypothesis")["additionalProperties"],
        json!(false)
    );
    assert_eq!(schema(4, "hypothesis")["required"], json!(["id", "prior"]));
    assert_eq!(
        schema(4, "evidence")["required"],
        json!(["id", "classification", "text"])
    );
    assert_eq!(
        schema(4, "class_weights")["additionalProperties"]["maximum"],
        json!(1)
    );
    assert_eq!(
        schema(5, "evidences")["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        schema(5, "evidences")["items"]["required"],
        json!(["id", "classification", "text", "timestamp"])
    );
    assert_eq!(schema(5, "prior")["default"], json!(0.5));
    assert_eq!(schema(5, "raw_likelihoods")["items"]["minimum"], json!(0));
}
#[test]
fn binary_surface_bounded_wave118() {
    binary_bundle(
        br#"{"op":"features","input":{"text":"evidence"}}"#,
        "features",
    );
}
#[test]
fn identity_invisibles_rejected_wave118() {
    for bad in ["h\u{202e}1", "h\u{200b}1", "h\u{feff}1"] {
        let mut i = update(0.5, json!(3));
        i["hypothesis"]["id"] = json!(bad);
        assert!(
            handle_op("update", &i).is_err(),
            "hypothesis id {bad:?} accepted"
        );
        let mut i = update(0.5, json!(3));
        i["evidence"]["classification"] = json!(bad);
        i["class_weights"] = json!({bad: 1.0});
        assert!(
            handle_op("update", &i).is_err(),
            "classification {bad:?} accepted"
        );
    }
}
#[test]
fn sequence_zero_posterior_stays_zero_wave118() {
    // First evidence raw=0 drives posterior to exactly 0; the second
    // update resurrected the original prior (0 sentinel) and returned
    // 0.75. A zero posterior is absorbing.
    let r = handle_op(
        "sequence",
        &json!({"hypothesis_id":"h1","prior":0.5,
        "evidences":[
            {"id":"e1","classification":"X","text":"","timestamp":1},
            {"id":"e2","classification":"X","text":"","timestamp":2}],
        "raw_likelihoods":[0,3]}),
    )
    .unwrap();
    assert_eq!(r["posterior"], json!(0.0), "{r}");
    assert_eq!(r["evidence_ids"], json!(["e1", "e2"]));
}
#[test]
fn sequence_raw_likelihood_exact_integer_wave118() {
    // Supplied raw_likelihoods went through as_f64: 2^53+1 silently
    // rounded to 2^53, unlike every exact_f64 path in the crate.
    let r = handle_op(
        "sequence",
        &json!({"hypothesis_id":"h1","prior":0.5,
        "evidences":[{"id":"e1","classification":"X","text":"","timestamp":1}],
        "raw_likelihoods":[9007199254740993u64]}),
    );
    assert!(r.is_err(), "rounded raw likelihood accepted: {r:?}");
}

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-entropic-damper"))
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
