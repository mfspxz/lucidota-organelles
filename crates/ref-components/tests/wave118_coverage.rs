use ref_components::{handle_op, manifest, size_distribution};
use serde_json::json;
#[test]
fn valid_semantics_preserved_wave118() {
    let r = handle_op("components", &json!({"n":3,"edges":[[0,1],[1,2],[0,2]]})).unwrap();
    assert_eq!(r["sizes"], json!([3]));
    assert_eq!(r["profiles"][0]["cyclomatic_number"], json!(1));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave118() {
    manifest_file_current("components.v1.json");
    assert_eq!(schema(0, "edges")["items"]["type"], json!("array"));
    assert_eq!(schema(0, "edges")["items"]["minItems"], json!(2));
    assert_eq!(schema(0, "edges")["items"]["maxItems"], json!(3));
    assert_eq!(
        schema(0, "edges")["items"]["items"]["type"],
        json!("integer")
    );
    assert_eq!(schema(0, "node_types")["maxItems"], json!(1000000));
    assert_eq!(schema(0, "node_types")["items"]["maximum"], json!(255));
    assert_eq!(schema(0, "node_ids")["items"]["maxLength"], json!(4096));
    assert_eq!(schema(0, "type_names")["minItems"], json!(1));
    assert_eq!(schema(0, "bridges")["items"]["minItems"], json!(2));
    assert_eq!(schema(0, "bridges")["items"]["maxItems"], json!(2));
    assert_eq!(schema(0, "top_k")["default"], json!(5));
}
#[test]
fn binary_surface_bounded_wave118() {
    binary_bundle(
        br#"{"op":"components","input":{"n":1,"edges":[]}}"#,
        "components",
    );
}
#[test]
fn identity_invisibles_rejected_wave118() {
    for bad in ["a\u{202e}b", "a\u{200b}b", "a\u{feff}b"] {
        let r = handle_op(
            "components",
            &json!({"n":2,"edges":[[0,1]],
            "node_ids":[bad,"b"]}),
        );
        assert!(r.is_err(), "node_id {bad:?} accepted");
        let r = handle_op(
            "components",
            &json!({"n":1,"edges":[],
            "type_names":[bad]}),
        );
        assert!(r.is_err(), "type_name {bad:?} accepted");
    }
}
#[test]
fn unknown_predicates_not_merged_wave118() {
    // Predicates 6 and 7 both rendered "?" as separate duplicate-label
    // entries; distinct predicates must stay distinguishable.
    let r = handle_op(
        "components",
        &json!({"n":3,
        "edges":[[0,1,6],[1,2,7]]}),
    )
    .unwrap();
    assert_eq!(
        r["profiles"][0]["predicates"],
        json!([["predicate_6", 1], ["predicate_7", 1]]),
        "{r}"
    );
}
#[test]
fn size_distribution_ignores_zero_sizes_wave118() {
    // A zero entry is not a component: it inflated n_components and
    // mean/gini while vanishing from every bucket.
    let d = size_distribution(&[0, 1, 3]);
    assert_eq!(d.n_components, 2);
    assert_eq!(d.n_nodes, 4);
    assert_eq!(d.largest, 3);
    assert_eq!(d.buckets.iter().map(|b| b.n_components).sum::<usize>(), 2);
    assert_eq!(d.mean_size, 2.0);
}

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-components"))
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
