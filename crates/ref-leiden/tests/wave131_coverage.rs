//! Wave131 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_leiden::{handle_op, manifest, quality, Graph, NodeMeta};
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
fn valid_leiden_preserved_wave131() {
    let o = handle_op("leiden", &triangles()).unwrap();
    assert_eq!(o["sizes"], json!([3, 3]));
    assert!(o["modularity"].as_f64().unwrap() > 0.0);
    assert_eq!(o["gamma"], 1.0);
}

#[test]
fn extended_invisibles_rejected_and_echo_marked() {
    for bad in ["n\u{e0100}1", "n\u{3164}1", "n\u{2800}1", "n\u{fe0f}1"] {
        let mut v = triangles();
        v["node_ids"] = json!(["a", "b", bad, "d", "e", "f"]);
        assert!(handle_op("leiden", &v).is_err(), "{bad:?} accepted as id");
        let mut v = triangles();
        v["type_names"] = json!([bad]);
        assert!(
            handle_op("leiden", &v).is_err(),
            "{bad:?} accepted as type name"
        );
    }
    let op = format!("x\u{e0100}\u{3164}{}", "y".repeat(100));
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}') && !e.message.contains('\u{3164}'),
        "invisible leaked: {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker: {}", e.message);
}

#[test]
fn missing_null_mistyped_and_element_errors_distinct() {
    let mut v = triangles();
    v.as_object_mut().unwrap().remove("n");
    let missing = handle_op("leiden", &v).unwrap_err();
    let mut v = triangles();
    v["n"] = json!(null);
    let null = handle_op("leiden", &v).unwrap_err();
    let mut v = triangles();
    v["n"] = json!("6");
    let mistyped = handle_op("leiden", &v).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let mut v = triangles();
    v["edges"] = json!([[0, 1], [1, null]]);
    let e = handle_op("leiden", &v).unwrap_err();
    assert!(
        e.message.contains("edges[1]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let mut v = triangles();
    v["gamma"] = json!(null);
    let e = handle_op("leiden", &v).unwrap_err();
    assert!(
        e.message.contains("gamma") && e.message.contains("null"),
        "{}",
        e.message
    );
    let mut v = triangles();
    v["node_ids"] = json!(["a", null, "c", "d", "e", "f"]);
    let e = handle_op("leiden", &v).unwrap_err();
    assert!(
        e.message.contains("node_ids[1]") && e.message.contains("null"),
        "{}",
        e.message
    );
}

#[test]
fn manifest_mutation_class_and_schema_current() {
    let m = manifest();
    for c in &m.contracts {
        assert_eq!(
            format!("{:?}", c.mutation_class),
            "Some(ReadOnly)",
            "{}",
            c.op
        );
    }
    let ids = &m.contracts[0].input_schema["properties"]["node_ids"];
    assert!(
        ids["description"].as_str().unwrap_or("").contains("unique"),
        "node_ids uniqueness undeclared: {ids}"
    );
    let gamma = &m.contracts[0].input_schema["properties"]["gamma"];
    assert!(
        gamma["description"]
            .as_str()
            .unwrap_or("")
            .contains("default 1"),
        "gamma default undeclared: {gamma}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/leiden.v1.json");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
}

#[test]
fn cli_duplicate_json_keys_rejected() {
    for input in [
        &br#"{"op":"leiden","op":"leiden","input":{"n":0,"edges":[]}}"#[..],
        &br#"{"op":"leiden","input":{"n":0,"n":6,"edges":[]}}"#[..],
        &br#"{"op":"leiden","input":{"n":0,"edges":[],"gamma":1,"gam\u006da":2}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"leiden","input":{"n":2,"edges":[[0,1]]}}"#);
    assert!(ok && out.contains("membership"), "{out}");
}

#[test]
fn quality_gamma_sanitized_and_accessors_total() {
    // leiden() sanitizes non-finite/negative gamma to 1.0, but the
    // public quality() emitted NaN rb_quality for the same input;
    // Graph accessors panicked on out-of-range node indices.
    let g = Graph {
        nodes: (0..3)
            .map(|i| NodeMeta {
                id: i.to_string(),
                graph: 0,
                type_id: 0,
                status: String::new(),
            })
            .collect(),
        type_names: vec!["t".to_string()],
        edges: vec![(0, 1, 0), (1, 2, 0), (2, 0, 0)],
        und_simple: vec![vec![1, 2], vec![0, 2], vec![0, 1]],
        und_typed: vec![
            vec![(1, 0), (2, 0)],
            vec![(0, 0), (2, 0)],
            vec![(0, 0), (1, 0)],
        ],
    };
    let (q1, rb1) = quality(&g, &[0, 0, 0], 1.0);
    for bad in [f64::NAN, f64::INFINITY, -2.0] {
        let (q, rb) = quality(&g, &[0, 0, 0], bad);
        assert!(q.is_finite() && rb.is_finite(), "gamma {bad}: ({q}, {rb})");
        assert_eq!((q, rb), (q1, rb1), "gamma {bad} not sanitized to 1.0");
    }
    assert_eq!(g.und_degree(99), 0);
    assert_eq!(g.type_name(99), "?");
}
