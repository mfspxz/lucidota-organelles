//! Wave100 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_possum::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-possum"))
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

#[test]
fn valid_semantics_preserved_wave100() {
    let o = handle_op("haversine", &json!({"a":[0,0],"b":[0,1]})).unwrap();
    let d = o["distance_m"].as_f64().unwrap();
    assert!((d - 111194.92664455873).abs() < 1e-6, "d={d}");
    let o = handle_op("filter", &json!({"entities":[]})).unwrap();
    assert_eq!(o["n_kept"], json!(0), "empty filter preserved");
}

#[test]
fn error_echoes_bounded_and_masked_wave100() {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo unbounded/unmasked"
    );
    let mut v = json!({"a":[0,0],"b":[0,1]});
    v[big.clone()] = json!(1);
    let e = handle_op("haversine", &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current_wave100() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/possum.v1.json");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );

    let c = manifest().contracts;
    // Schema admitted empty/unbounded entity id; handler requires identity.
    let id = &c[1].input_schema["properties"]["entities"]["items"]["properties"]["id"];
    assert_eq!(id["minLength"], json!(1));
    assert_eq!(id["maxLength"], json!(4096));
}

#[test]
fn binary_surface_bounded_wave100() {
    binary_bundle(
        br#"{"op":"haversine","input":{"a":[0,0],"b":[0,1]}}"#,
        "haversine",
    );
}
#[test]
fn entity_id_canonical_identity_wave100() {
    for bad in ["e\u{200b}1", "e\u{202e}1", &"e".repeat(4097)] {
        assert!(
            handle_op("filter", &json!({"entities":[{"id":bad,"lat":0,"lon":0}]})).is_err(),
            "id lookalike accepted"
        );
    }
    // Lookalike beside the plain id evaded duplicate detection.
    assert!(handle_op(
        "filter",
        &json!({"entities":[{"id":"e1","lat":0,"lon":0},{"id":"e1\u{200b}","lat":1,"lon":1}]})
    )
    .is_err());
}
#[test]
fn entity_text_total_budget_wave100() {
    // Category/address strings were unbounded per entity and in total;
    // signature/lowercase cloning scaled with them.
    let big = "c".repeat(600_000);
    let entities: Vec<serde_json::Value> = (0..20)
        .map(|i| json!({"id":format!("e{i}"),"lat":i,"lon":0,"category":big}))
        .collect();
    assert!(
        handle_op("filter", &json!({"entities":entities})).is_err(),
        "unbounded entity text accepted"
    );
}
