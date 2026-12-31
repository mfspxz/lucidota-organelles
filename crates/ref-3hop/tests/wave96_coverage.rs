//! Wave96 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_3hop::{handle_op, manifest};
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
fn valid_candidates_and_distances_preserved_wave96() {
    let o = handle_op("candidates", &small()).unwrap();
    assert_eq!(o["n_candidates"], 1);
    assert_eq!(o["top_l3_norm"][0]["file"], 0);
    assert_eq!(o["top_l3_norm"][0]["dep"], 3);
    let d = handle_op(
        "distances",
        &json!({"n": 4, "edges": [[0,1],[1,2],[2,3]],
                "node_types": ["file","dependency","file","dependency"], "src": 0}),
    )
    .unwrap();
    assert_eq!(d["distances"], json!([0, 1, 2, 3]));
}

#[test]
fn invisible_or_padded_node_types_rejected() {
    // "file\u{200b}" / " file" silently stopped being a file, so its
    // candidates vanished with no error; lookalike types are refused.
    for bad in [
        "file\u{200b}",
        " file",
        "file ",
        "fi\u{202e}le",
        "file\u{0}",
    ] {
        let mut v = small();
        v["node_types"][0] = json!(bad);
        let e = handle_op("candidates", &v).unwrap_err();
        assert!(e.message.contains("node_types"), "{bad:?}: {}", e.message);
    }
}

#[test]
fn error_echoes_bounded_and_masked_wave96() {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo"
    );
    let mut v = small();
    v[big.clone()] = json!(1);
    let e = handle_op("candidates", &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/3hop.v1.json");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
    let m = manifest();
    let props = &m.contracts[0].input_schema["properties"];
    assert_eq!(props["n"]["minimum"], json!(0), "n bounds: {props}");
    assert_eq!(props["n"]["maximum"], json!(1000000));
    assert_eq!(props["edges"]["items"]["type"], json!("array"));
    assert_eq!(props["edges"]["items"]["items"]["type"], json!("integer"));
    assert_eq!(props["node_types"]["items"]["type"], json!("string"));
    assert_eq!(props["node_types"]["items"]["maxLength"], json!(64));
    assert_eq!(props["top_k"]["minimum"], json!(1));
    assert_eq!(props["top_k"]["maximum"], json!(10000));
    let dprops = &m.contracts[2].input_schema["properties"];
    assert_eq!(dprops["src"]["minimum"], json!(0));
    assert_eq!(dprops["max_depth"]["maximum"], json!(1000000));
}

#[test]
fn stdin_and_envelope_strict_wave96() {
    let valid = br#"{"op":"candidates","input":{"n":4,"edges":[[0,1],[1,2],[2,3]],"node_types":["file","dependency","file","dependency"]}}"#;
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(valid);
    let (ok, _o, err) = run_bin(&big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin: {err}");
    let (ok, _o, err) = run_bin(br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let (ok, _o, err) = run_bin(br#"{"op":"candidates"}"#);
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let (ok, _o, _e) = run_bin(br#"{"op":"candidates","input":{},"evil":1}"#);
    assert!(!ok, "extra envelope field accepted");
    let (ok, out, _e) = run_bin(valid);
    assert!(ok && out.contains("n_candidates"), "{out}");
}

#[test]
fn candidate_work_budget_counts_middle_loop() {
    // The budget counted only the innermost nb.len(); the middle loop
    // over a hub dependency's neighbours was uncounted, so F files x
    // D hub neighbours ran billions of iterations "within budget".
    let f = 40_000usize;
    let d = 900_000usize;
    let hub = f;
    let n = f + 1 + d;
    // Explicit files list: every middle-loop neighbour is dependency
    // typed, so the old budget (innermost nb.len() only) never trips
    // while F x (F+D) iterations run.
    let node_types: Vec<&str> = vec!["dependency"; n];
    let files: Vec<usize> = (0..f).collect();
    let mut edges: Vec<[usize; 2]> = (0..f).map(|i| [i, hub]).collect();
    edges.extend((0..d).map(|i| [hub, hub + 1 + i]));
    let e = handle_op(
        "candidates",
        &json!({"n": n, "edges": edges, "node_types": node_types, "files": files}),
    )
    .unwrap_err();
    assert!(e.message.contains("work budget"), "{}", e.message);
}
