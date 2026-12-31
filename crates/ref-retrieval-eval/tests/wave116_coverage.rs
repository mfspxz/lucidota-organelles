use ref_retrieval_eval::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-retrieval-eval"))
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
fn valid_semantics_preserved_wave116() {
    let v = handle_op(
        "self_retrieval",
        &json!({"ids":["a","b"],
        "vectors":[[1.0,0.0],[0.0,1.0]],"query_id":"a","keep":2}),
    )
    .unwrap();
    assert_eq!(v["top"][0]["id"], json!("a"));
    assert_eq!(v["tie_size"], json!(1));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave116() {
    manifest_file_current("retrieval-eval.v1.json");
    assert_eq!(schema(0, "ids")["items"]["type"], json!("string"));
    assert_eq!(schema(0, "ids")["items"]["maxLength"], json!(4096));
    assert_eq!(schema(0, "vectors")["maxItems"], json!(100000));
    assert_eq!(schema(0, "vectors")["items"]["type"], json!("array"));
    assert_eq!(schema(0, "keep")["default"], json!(50));
    assert_eq!(schema(0, "model")["default"], json!("supplied"));
    assert_eq!(schema(1, "queries")["items"]["type"], json!("object"));
    assert_eq!(schema(1, "queries")["minItems"], json!(1));
    assert_eq!(schema(1, "name")["default"], json!("supplied"));
    assert_eq!(schema(1, "seed")["default"], json!("supplied"));
}
#[test]
fn binary_surface_bounded_wave116() {
    binary_bundle(
        br#"{"op":"eval","input":{"queries":[{"chunk_id":"a","answer_ids":["a"]}]}}"#,
        "eval",
    );
}
#[test]
fn identity_canonical_wave116() {
    // Bidi/invisible lookalikes passed the controls-only identity check.
    assert!(handle_op(
        "self_retrieval",
        &json!({"ids":["a\u{202e}","b"],
        "vectors":[[1.0],[0.0]],"query_index":0})
    )
    .is_err());
    assert!(handle_op(
        "eval",
        &json!({"queries":[{"chunk_id":"a\u{200b}",
        "answer_ids":["a"]}]})
    )
    .is_err());
    assert!(handle_op(
        "eval",
        &json!({"name":"n\u{feff}","queries":[
        {"chunk_id":"a","answer_ids":["a"]}]})
    )
    .is_err());
}
#[test]
fn top_n_boundary_tie_id_asc_wave116() {
    // Identical vectors tie at cosine 1; keep=1 must retain the smallest
    // id (deterministic id-asc tie-break), not an arbitrary select_nth row.
    let v = handle_op(
        "self_retrieval",
        &json!({"ids":["c","b","a","d"],
        "vectors":[[1.0,0.0],[1.0,0.0],[1.0,0.0],[1.0,0.0]],
        "query_id":"c","keep":1}),
    )
    .unwrap();
    assert_eq!(v["top"][0]["id"], json!("a"), "{v}");
    let v = handle_op(
        "self_retrieval",
        &json!({"ids":["c","b","a","d"],
        "vectors":[[1.0,0.0],[1.0,0.0],[1.0,0.0],[1.0,0.0]],
        "query_id":"c","keep":2}),
    )
    .unwrap();
    assert_eq!(v["top"][0]["id"], json!("a"));
    assert_eq!(v["top"][1]["id"], json!("b"));
}
#[test]
fn eval_fts_pool_and_fusion_top50_wave116() {
    // Answer at FTS rank 51: outside the top-50 pool/fusion depth (vector
    // lists were truncated to 50, FTS lists were not), so oracle_in_pool
    // was inflated and RRF fused unbounded FTS depth.
    let mut ranking: Vec<String> = (0..50).map(|i| format!("f{i}")).collect();
    ranking.push("ans".to_string());
    let v = handle_op(
        "eval",
        &json!({"queries":[{"chunk_id":"ans",
        "answer_ids":["ans"],"fts_phrase":ranking}]}),
    )
    .unwrap();
    let q = &v["per_query"][0];
    assert_eq!(q["rank_fts_phrase"], json!(51));
    assert_eq!(q["oracle_in_pool"], json!(false), "{q}");
    assert_eq!(q["rank_rrf_raw"], json!(null), "{q}");
    assert_eq!(q["rank_rrf_dedup"], json!(null), "{q}");
}
