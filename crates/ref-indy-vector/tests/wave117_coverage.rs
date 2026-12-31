use ref_indy_vector::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-indy-vector"))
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
fn valid_semantics_preserved_wave117() {
    let v = handle_op("tokenize", &json!({"text":"a bb"})).unwrap();
    assert_eq!(v["tokens"][1]["start"], json!(2));
    let v = handle_op("ontology_hits", &json!({"text":"law and LAW"})).unwrap();
    assert_eq!(v["hits"][0]["count"], json!(2));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave117() {
    manifest_file_current("indy-vector.v1.json");
    assert_eq!(schema(1, "max_tokens")["maximum"], json!(1000000));
    assert_eq!(schema(1, "max_tokens")["default"], json!(500));
    assert_eq!(schema(1, "overlap_tokens")["default"], json!(0));
    assert_eq!(schema(2, "terms")["items"]["maxLength"], json!(4096));
    assert_eq!(
        schema(3, "chunks")["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        schema(3, "chunks")["items"]["required"],
        json!(["chunk_id", "text"])
    );
    assert_eq!(
        schema(3, "chunks")["items"]["properties"]["chunk_index"]["minimum"],
        json!(0)
    );
    assert_eq!(schema(4, "limit")["maximum"], json!(100000));
    assert_eq!(schema(4, "limit")["default"], json!(256));
}
#[test]
fn binary_surface_bounded_wave117() {
    binary_bundle(br#"{"op":"tokenize","input":{"text":"a b"}}"#, "tokenize");
}
#[test]
fn identity_canonical_wave117() {
    assert!(handle_op(
        "ontology_hits",
        &json!({"text":"LAW","terms":["LAW\u{202e}"]})
    )
    .is_err());
    assert!(handle_op(
        "learning_vector",
        &json!({"chunks":[{"chunk_id":"c\u{200b}1","text":"ENTITY"}]})
    )
    .is_err());
    assert!(handle_op(
        "lora_rows",
        &json!({"chunks":[{"chunk_id":"c1","text":"ENTITY"}],
            "source_ref":{"title":"t\u{feff}"}})
    )
    .is_err());
    assert!(handle_op("ontology_hits", &json!({"text":"LAW","terms":["LAW"]})).is_ok());
}
#[test]
fn chunk_shape_and_explicit_index_unique_wave117() {
    // Unknown chunk fields were ignored; duplicate explicit indices too.
    assert!(handle_op(
        "learning_vector",
        &json!({"chunks":[{"chunk_id":"c1","text":"ENTITY","evil":1}]})
    )
    .is_err());
    assert!(handle_op(
        "learning_vector",
        &json!({"chunks":[
        {"chunk_id":"c1","text":"ENTITY","chunk_index":0},
        {"chunk_id":"c2","text":"LAW","chunk_index":0}]})
    )
    .is_err());
    assert!(handle_op(
        "learning_vector",
        &json!({"chunks":[
        {"chunk_id":"c1","text":"ENTITY","chunk_index":0},
        {"chunk_id":"c2","text":"LAW","chunk_index":1}]})
    )
    .is_ok());
}
#[test]
fn source_ref_null_absent_empty_canonical_wave117() {
    // null / absent / {} are the same empty source, but hashed differently.
    let chunks = json!([{"chunk_id":"c1","text":"ENTITY"}]);
    let a = handle_op("learning_vector", &json!({"chunks":chunks})).unwrap();
    let b = handle_op(
        "learning_vector",
        &json!({"chunks":chunks,"source_ref":null}),
    )
    .unwrap();
    let c = handle_op("learning_vector", &json!({"chunks":chunks,"source_ref":{}})).unwrap();
    assert_eq!(a["source_id"], b["source_id"]);
    assert_eq!(a["source_id"], c["source_id"]);
    assert_eq!(a["event_id"], c["event_id"]);
    assert_eq!(a["source_ref"], json!({}));
}
