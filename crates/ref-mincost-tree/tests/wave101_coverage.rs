//! Wave101 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_mincost_tree::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-mincost-tree"))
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
fn echo_bundle(op: &str, mut v: serde_json::Value) {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo unbounded/unmasked"
    );
    v[big] = json!(1);
    let e = handle_op(op, &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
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

#[test]
fn valid_semantics_preserved_wave101() {
    let l = handle_op("length", &json!({"a":[0,0],"b":[3,4]})).unwrap();
    assert_eq!(l["length"], json!(5.0));
    let t = handle_op(
        "tree_cost",
        &json!({"nodes":{"a":[0,0],"b":[3,4]},"edges":[["a","b"]],"root":"a"}),
    )
    .unwrap();
    assert_eq!(t["cost"], json!(6.0));
}
#[test]
fn error_echoes_bounded_and_masked_wave101() {
    echo_bundle("length", json!({"a":[0,0],"b":[1,1]}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave101() {
    manifest_file_current("mincost-tree.v1.json");
    let c = manifest().contracts;
    // nodes was a bare object and root an unbounded string in schema;
    // handler caps nodes at 100000 and names are canonical <=4096.
    assert_eq!(
        c[1].input_schema["properties"]["nodes"]["additionalProperties"]["maxItems"],
        json!(2)
    );
    assert_eq!(
        c[1].input_schema["properties"]["root"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[1].input_schema["properties"]["root"]["maxLength"],
        json!(4096)
    );
    assert_eq!(
        c[1].input_schema["properties"]["edges"]["maxItems"],
        json!(100000)
    );
}
#[test]
fn binary_surface_bounded_wave101() {
    binary_bundle(
        br#"{"op":"length","input":{"a":[0,0],"b":[3,4]}}"#,
        "length",
    );
}
#[test]
fn node_canonical_identity_wave101() {
    // Node names were non-empty/unpadded only: invisible/bidi/unbounded
    // lookalikes sat beside the plain name as distinct nodes.
    for bad in ["a\u{200b}", "a\u{202e}b"] {
        let mut nodes = serde_json::Map::new();
        nodes.insert("a".into(), json!([0, 0]));
        nodes.insert(bad.into(), json!([1, 0]));
        assert!(
            handle_op(
                "tree_cost",
                &json!({"nodes":nodes,"edges":[["a",bad]],"root":"a"})
            )
            .is_err(),
            "node lookalike accepted"
        );
    }
    let long = "n".repeat(4097);
    let mut nodes = serde_json::Map::new();
    nodes.insert(long.clone(), json!([0, 0]));
    assert!(
        handle_op("tree_cost", &json!({"nodes":nodes,"edges":[],"root":long})).is_err(),
        "unbounded node name accepted"
    );
}
#[test]
fn node_name_text_budget_wave101() {
    // 100000 nodes x unbounded names were cloned into the node map,
    // adjacency, seen-set, distances and output with no total budget.
    let names: Vec<String> = (0..3000)
        .map(|i| format!("{i:04}{}", "x".repeat(4092)))
        .collect();
    let mut nodes = serde_json::Map::new();
    for n in &names {
        nodes.insert(n.clone(), json!([0, 0]));
    }
    let edges: Vec<serde_json::Value> = names
        .windows(2)
        .map(|w| json!([w[0].clone(), w[1].clone()]))
        .collect();
    let e = handle_op(
        "tree_cost",
        &json!({"nodes":nodes,"edges":edges,"root":names[0].clone()}),
    )
    .unwrap_err();
    assert!(e.message.contains("budget"), "{}", e.message);
}
