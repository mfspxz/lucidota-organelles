//! Wave96 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_linkpred::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-linkpred"))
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

fn graph() -> serde_json::Value {
    // Two triangles sharing a bridge; 0 and 3 share neighbour 2 via 2-3? no:
    // 0-1,1-2,2-0 and 3-4,4-5,5-3, bridge 2-3. Pair (0,3): common nbr 2.
    json!({"n": 6, "edges": [[0,1],[1,2],[2,0],[3,4],[4,5],[5,3],[2,3]]})
}

#[test]
fn valid_scores_and_predict_preserved_wave96() {
    let mut v = graph();
    v["pairs"] = json!([[0, 3], [0, 4]]);
    let o = handle_op("scores", &v).unwrap();
    assert_eq!(o["scores"][0]["common_neighbours"], 1);
    assert_eq!(o["scores"][1]["common_neighbours"], 0);
    let mut v = graph();
    v["date"] = json!("2026-12-29");
    v["run_id"] = json!("run-1");
    let o = handle_op("predict", &v).unwrap();
    assert!(o["n_predictions"].as_u64().unwrap() >= 1);
    assert_eq!(o["predictions"][0]["date"], "2026-12-29");
}

#[test]
fn evaluate_deterministic_same_seed() {
    // Holdout groups were iterated in HashMap order and candidates in
    // HashSet order, so the same seed+input gave different evaluations
    // from call to call.
    let n = 60usize;
    let mut edges = Vec::new();
    for i in 0..n {
        edges.push(json!([i, (i + 1) % n, i % 6]));
        edges.push(json!([i, (i + 7) % n, (i + 3) % 6]));
        edges.push(json!([i, (i + 13) % n, (i + 1) % 6]));
    }
    let input = json!({"n": n, "edges": edges, "seed": 42});
    let first = handle_op("evaluate", &input).unwrap();
    let key = |o: &serde_json::Value| {
        (
            o["n_candidates"].clone(),
            o["held_out_in_candidates"].clone(),
            o["models"].clone(),
        )
    };
    for _ in 0..25 {
        let o = handle_op("evaluate", &input).unwrap();
        assert_eq!(key(&o), key(&first), "evaluate not deterministic");
    }
}

#[test]
fn invisible_identities_and_bad_date_run_id_rejected() {
    // Wave63 closed duplicate/padded/control node_ids; invisible/format
    // lookalikes, duplicate type_names, impossible dates and invisible
    // run_ids still passed and were echoed into predictions.
    let mut v = graph();
    v["node_ids"] = json!(["a", "b", "c", "a\u{200b}", "e", "f"]);
    v["pairs"] = json!([[0, 3]]);
    assert!(
        handle_op("scores", &v).is_err(),
        "invisible node_id accepted"
    );
    let mut v = graph();
    v["node_types"] = json!([0, 0, 0, 1, 1, 1]);
    v["type_names"] = json!(["file", "file"]);
    v["pairs"] = json!([[0, 3]]);
    assert!(
        handle_op("scores", &v).is_err(),
        "duplicate type_names accepted"
    );
    let mut v = graph();
    v["date"] = json!("2026-02-30");
    assert!(
        handle_op("predict", &v).is_err(),
        "impossible date accepted"
    );
    let mut v = graph();
    v["date"] = json!("2026-12-29 ");
    assert!(handle_op("predict", &v).is_err(), "padded date accepted");
    let mut v = graph();
    v["run_id"] = json!("run\u{200b}1");
    assert!(
        handle_op("predict", &v).is_err(),
        "invisible run_id accepted"
    );
}

#[test]
fn error_echoes_bounded_and_masked_wave96() {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo"
    );
    let mut v = graph();
    v["pairs"] = json!([[0, 3]]);
    v[big.clone()] = json!(1);
    let e = handle_op("scores", &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/linkpred.v1.json");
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
    assert_eq!(props["pairs"]["items"]["items"]["type"], json!("integer"));
    assert_eq!(props["node_ids"]["items"]["maxLength"], json!(256));
    assert_eq!(props["node_types"]["items"]["maximum"], json!(255));
    let cprops = &m.contracts[1].input_schema["properties"];
    assert_eq!(cprops["sample_cap"]["maximum"], json!(10000));
    let pprops = &m.contracts[3].input_schema["properties"];
    assert_eq!(pprops["date"]["maxLength"], json!(10));
    assert_eq!(pprops["run_id"]["maxLength"], json!(64));
}

#[test]
fn stdin_and_envelope_strict_wave96() {
    let valid = br#"{"op":"scores","input":{"n":6,"edges":[[0,1],[1,2],[2,0],[3,4],[4,5],[5,3],[2,3]],"pairs":[[0,3]]}}"#;
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(valid);
    let (ok, _o, err) = run_bin(&big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin: {err}");
    let (ok, _o, err) = run_bin(br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let (ok, _o, err) = run_bin(br#"{"op":"scores"}"#);
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let (ok, _o, _e) = run_bin(br#"{"op":"scores","input":{},"evil":1}"#);
    assert!(!ok, "extra envelope field accepted");
    let (ok, out, _e) = run_bin(valid);
    assert!(ok && out.contains("scores"), "{out}");
}
