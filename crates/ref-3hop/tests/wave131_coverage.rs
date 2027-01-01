//! Wave131 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_3hop::{generate_candidates, handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-3hop"))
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
fn small() -> serde_json::Value {
    json!({"n": 4, "edges": [[0,1],[1,2],[2,3]],
           "node_types": ["file","dependency","file","dependency"]})
}

#[test]
fn valid_candidates_preserved_wave131() {
    let o = handle_op("candidates", &small()).unwrap();
    assert_eq!(o["n_candidates"], 1);
    assert_eq!(o["top_l3_norm"][0]["file"], 0);
    assert_eq!(o["top_l3_norm"][0]["dep"], 3);
    assert_eq!(o["top_l3_norm"][0]["raw_l3"], 1);
}

#[test]
fn extended_invisibles_rejected_and_echo_marked() {
    // Variation-selector supplement / Hangul filler in a node type
    // silently stopped it being a file; unknown-op echo leaked them
    // and truncated without a marker.
    for bad in [
        "file\u{e0100}",
        "file\u{3164}",
        "file\u{2800}",
        "file\u{fe0f}",
    ] {
        let mut v = small();
        v["node_types"][0] = json!(bad);
        assert!(handle_op("candidates", &v).is_err(), "{bad:?} accepted");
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
    let mut v = small();
    v.as_object_mut().unwrap().remove("n");
    let missing = handle_op("candidates", &v).unwrap_err();
    let mut v = small();
    v["n"] = json!(null);
    let null = handle_op("candidates", &v).unwrap_err();
    let mut v = small();
    v["n"] = json!("4");
    let mistyped = handle_op("candidates", &v).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let mut v = small();
    v["edges"] = json!([[0, 1], [1, null], [2, 3]]);
    let e = handle_op("candidates", &v).unwrap_err();
    assert!(
        e.message.contains("edges[1]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let mut v = small();
    v["node_types"][2] = json!(7);
    let e = handle_op("candidates", &v).unwrap_err();
    assert!(
        e.message.contains("node_types[2]") && e.message.contains("number"),
        "{}",
        e.message
    );
    let mut v = small();
    v["top_k"] = json!(null);
    let e = handle_op("candidates", &v).unwrap_err();
    assert!(
        e.message.contains("top_k") && e.message.contains("null"),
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
    let edges = &m.contracts[0].input_schema["properties"]["edges"];
    assert!(
        edges["description"]
            .as_str()
            .unwrap_or("")
            .contains("0..=5"),
        "pred range undeclared: {edges}"
    );
    let files = &m.contracts[0].input_schema["properties"]["files"];
    assert!(
        files["description"]
            .as_str()
            .unwrap_or("")
            .contains("unique"),
        "files uniqueness undeclared: {files}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/3hop.v1.json");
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
        &br#"{"op":"candidates","op":"distances","input":{"n":0,"edges":[],"node_types":[]}}"#[..],
        &br#"{"op":"candidates","input":{"n":0,"n":4,"edges":[],"node_types":[]}}"#[..],
        &br#"{"op":"candidates","input":{"n":0,"edges":[],"node_types":[],"top_k":1,"top\u005fk":2}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(
        br#"{"op":"candidates","input":{"n":4,"edges":[[0,1],[1,2],[2,3]],"node_types":["file","dependency","file","dependency"]}}"#,
    );
    assert!(ok && out.contains("n_candidates"), "{out}");
}

#[test]
fn direct_candidates_unsorted_duplicate_adjacency_canonical() {
    // Hand-built adjacency: unsorted neighbour lists broke the
    // binary_search already-imported exclusion, and duplicate
    // neighbours/files double-counted raw_l3 paths.
    let types: Vec<String> = ["file", "dependency", "file", "dependency", "dependency"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    // 0(file)-1(dep)-2(file)-3(dep candidate); 0 also imports 4, and
    // 2 imports 4 too: 4 must be excluded as already imported by 0.
    let canonical = vec![vec![1, 4], vec![0, 2], vec![1, 3, 4], vec![2], vec![0, 2]];
    let messy = vec![
        vec![4, 1, 1, 4],
        vec![2, 0, 2],
        vec![4, 3, 1, 3],
        vec![2, 2],
        vec![2, 0],
    ];
    let a = generate_candidates(&canonical, &types, &[0]);
    let b = generate_candidates(&messy, &types, &[0, 0]);
    assert_eq!(a.len(), 1, "{a:?}");
    assert_eq!(a[0].dep, 3);
    assert_eq!(a, b, "messy adjacency changed candidates");
}
