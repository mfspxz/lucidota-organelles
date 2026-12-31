use ref_bridges::{find_bridges_from_pairs, handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-bridges"))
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
fn valid_semantics_preserved_wave114() {
    let v = handle_op("bridges", &json!({"n":3,"edges":[[0,1],[1,2]]})).unwrap();
    assert_eq!(v["bridges"], json!([[0, 1], [1, 2]]));
    // Pinned: self-loops dropped, duplicates deduped.
    let v = handle_op("bridges", &json!({"n":2,"edges":[[0,0],[0,1],[1,0]]})).unwrap();
    assert_eq!(v["n_pairs"], json!(1));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave114() {
    manifest_file_current("bridges.v1.json");
    assert_eq!(schema(0, "edges")["items"]["type"], json!("array"));
    assert_eq!(schema(0, "edges")["items"]["minItems"], json!(2));
    assert_eq!(schema(0, "edges")["items"]["maxItems"], json!(3));
    assert_eq!(
        schema(0, "edges")["items"]["items"]["type"],
        json!("integer")
    );
    assert_eq!(schema(0, "node_types")["items"]["maximum"], json!(255));
    assert_eq!(schema(0, "node_types")["maxItems"], json!(1000000));
    assert_eq!(schema(0, "node_ids")["items"]["type"], json!("string"));
    assert_eq!(schema(0, "node_ids")["items"]["maxLength"], json!(4096));
    assert_eq!(schema(0, "type_names")["items"]["type"], json!("string"));
    assert_eq!(schema(1, "seed")["minimum"], json!(0));
}
#[test]
fn binary_surface_bounded_wave114() {
    binary_bundle(
        br#"{"op":"bridges","input":{"n":2,"edges":[[0,1]]}}"#,
        "bridges",
    );
}
#[test]
fn canonical_identity_wave114() {
    for id in ["a\u{202e}b", "a\u{200b}b", "a\u{feff}b"] {
        assert!(
            handle_op(
                "bridges",
                &json!({"n":2,"edges":[[0,1]],
            "node_ids":[id,"b"]})
            )
            .is_err(),
            "{id:?}"
        );
        assert!(
            handle_op(
                "bridges",
                &json!({"n":2,"edges":[[0,1]],
            "type_names":[id]})
            )
            .is_err(),
            "{id:?}"
        );
    }
}
#[test]
fn type_metadata_consistency_wave114() {
    // Duplicate type names make distinct type ids indistinguishable;
    // node_types beyond the absent type_names default named "?" silently.
    assert!(handle_op(
        "bridges",
        &json!({"n":2,"edges":[[0,1]],
        "node_types":[0,1],"type_names":["t","t"]})
    )
    .is_err());
    assert!(handle_op(
        "bridges",
        &json!({"n":2,"edges":[[0,1]],
        "node_types":[5,0]})
    )
    .is_err());
    assert!(handle_op(
        "bridges",
        &json!({"n":2,"edges":[[0,1]],
        "node_types":[0,0]})
    )
    .is_ok());
}
#[test]
fn bridges_huge_n_direct_wave114() {
    // Direct API allocated adjacency for all n: usize::MAX panicked
    // although bridges depend only on pair endpoints.
    assert_eq!(
        find_bridges_from_pairs(usize::MAX, &[(0, 1, 0)]),
        vec![(0, 1)]
    );
    assert_eq!(
        find_bridges_from_pairs(usize::MAX, &[]),
        Vec::<(u32, u32)>::new()
    );
}
