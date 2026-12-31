//! Wave96 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_leiden::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-leiden"))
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

fn triangles() -> serde_json::Value {
    json!({"n": 6, "edges": [[0,1],[1,2],[2,0],[3,4],[4,5],[5,3],[2,3]]})
}

#[test]
fn valid_leiden_preserved_wave96() {
    let o = handle_op("leiden", &triangles()).unwrap();
    assert_eq!(o["sizes"], json!([3, 3]));
    assert_eq!(o["gamma"], json!(1.0));
    let m = o["membership"].as_array().unwrap();
    assert_eq!(m[0], m[1]);
    assert_ne!(m[0], m[3]);
}

#[test]
fn duplicate_invisible_padded_node_ids_and_type_names_rejected() {
    // Duplicate/lookalike node ids made membership rows
    // indistinguishable; duplicate/invisible type names likewise.
    let mut v = triangles();
    v["node_ids"] = json!(["a", "b", "c", "a", "e", "f"]);
    assert!(
        handle_op("leiden", &v).is_err(),
        "duplicate node_ids accepted"
    );
    let mut v = triangles();
    v["node_ids"] = json!(["a", "b", "c", "a\u{200b}", "e", "f"]);
    assert!(
        handle_op("leiden", &v).is_err(),
        "invisible node_id accepted"
    );
    let mut v = triangles();
    v["node_ids"] = json!(["a", "b", "c", " d", "e", "f"]);
    assert!(handle_op("leiden", &v).is_err(), "padded node_id accepted");
    let mut v = triangles();
    v["node_types"] = json!([0, 0, 0, 1, 1, 1]);
    v["type_names"] = json!(["file", "file"]);
    assert!(
        handle_op("leiden", &v).is_err(),
        "duplicate type_names accepted"
    );
    let mut v = triangles();
    v["node_types"] = json!([0, 0, 0, 1, 1, 1]);
    v["type_names"] = json!(["file", "dep\u{202e}endency"]);
    assert!(handle_op("leiden", &v).is_err(), "bidi type_name accepted");
}

#[test]
fn total_node_id_text_budget_enforced() {
    // Per-id cap (256) x n cap (1e6) admitted ~256MB of id text cloned
    // into the graph; no total budget existed.
    let n = 40_000usize;
    let ids: Vec<String> = (0..n).map(|i| format!("{i:0256}")).collect();
    let e = handle_op("leiden", &json!({"n": n, "edges": [], "node_ids": ids})).unwrap_err();
    assert!(e.message.contains("node_ids"), "{}", e.message);
}

#[test]
fn error_echoes_bounded_and_masked_wave96() {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo"
    );
    let mut v = triangles();
    v[big.clone()] = json!(1);
    let e = handle_op("leiden", &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/leiden.v1.json");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
    let m = manifest();
    let props = &m.contracts[0].input_schema["properties"];
    assert_eq!(props["n"]["maximum"], json!(1000000), "n bounds: {props}");
    assert_eq!(props["edges"]["items"]["items"]["type"], json!("integer"));
    assert_eq!(props["node_types"]["items"]["maximum"], json!(255));
    assert_eq!(props["node_types"]["maxItems"], json!(1000000));
    assert_eq!(props["type_names"]["items"]["maxLength"], json!(256));
    assert_eq!(props["node_ids"]["items"]["maxLength"], json!(256));
    assert_eq!(props["node_ids"]["maxItems"], json!(1000000));
    assert_eq!(props["gamma"]["minimum"], json!(0));
    assert_eq!(props["gamma"]["maximum"], json!(1000));
    assert_eq!(props["seed"]["minimum"], json!(0));
}

#[test]
fn stdin_and_envelope_strict_wave96() {
    let valid =
        br#"{"op":"leiden","input":{"n":6,"edges":[[0,1],[1,2],[2,0],[3,4],[4,5],[5,3],[2,3]]}}"#;
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(valid);
    let (ok, _o, err) = run_bin(&big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin: {err}");
    let (ok, _o, err) = run_bin(br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let (ok, _o, err) = run_bin(br#"{"op":"leiden"}"#);
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let (ok, _o, _e) = run_bin(br#"{"op":"leiden","input":{},"evil":1}"#);
    assert!(!ok, "extra envelope field accepted");
    let (ok, out, _e) = run_bin(valid);
    assert!(ok && out.contains("membership"), "{out}");
}
