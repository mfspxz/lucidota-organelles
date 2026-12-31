use ref_evolved_caputo_tree::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-evolved-caputo-tree"))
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

#[test]
fn valid_semantics_preserved_wave111() {
    let mut t = json!({"nodes": {"r": [0, 0], "a": [3, 4], "b": [6, 8]},
        "edge_sequence": [["r", "a"], ["a", "b"]], "root": "r"});
    assert_eq!(
        handle_op("contributions", &t).unwrap()["material"],
        json!([5.0, 5.0])
    );
    t["alpha"] = json!(1);
    assert!((handle_op("cost", &t).unwrap()["cost"].as_f64().unwrap() - 7.0).abs() < 1e-12);
    let g = handle_op("gamma", &json!({"z": 0.5})).unwrap()["gamma"]
        .as_f64()
        .unwrap();
    assert!((g - 1.7724538509055159).abs() < 1e-12, "{g}");
}
#[test]
fn manifest_file_and_schema_bounds_current_wave111() {
    manifest_file_current("evolved-caputo-tree.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[1].input_schema["properties"]["alpha"]["minimum"],
        json!(0)
    );
    assert_eq!(
        c[1].input_schema["properties"]["alpha"]["maximum"],
        json!(1)
    );
    assert_eq!(
        c[2].input_schema["properties"]["nodes"]["additionalProperties"]["type"],
        json!("array")
    );
    assert_eq!(
        c[2].input_schema["properties"]["edge_sequence"]["items"]["items"]["maxLength"],
        json!(4096)
    );
    assert_eq!(
        c[2].input_schema["properties"]["path_weight"]["default"],
        json!(0.2)
    );
    assert_eq!(
        c[3].input_schema["properties"]["alpha"]["default"],
        json!(0.5)
    );
    assert_eq!(c[4].input_schema["properties"]["dt"]["default"], json!(1));
    assert_eq!(
        c[4].input_schema["properties"]["values"]["items"]["type"],
        json!("number")
    );
}
#[test]
fn binary_surface_bounded_wave111() {
    binary_bundle(br#"{"op":"gamma","input":{"z":5}}"#, "gamma");
}
#[test]
fn identity_lookalikes_wave111() {
    // Node/root identities rejected C0/DEL controls but not C1/bidi/
    // invisible lookalikes.
    for bad in ["a\u{202e}", "a\u{feff}", "a\u{0085}", "a\u{200b}"] {
        let mut t = json!({"nodes": {"r": [0, 0]}, "edge_sequence": [], "root": "r"});
        t["nodes"][bad] = json!([1, 0]);
        assert!(
            handle_op("contributions", &t).is_err(),
            "{bad:?} accepted as node name"
        );
    }
}
#[test]
fn cost_tiny_terms_not_rounded_wave111() {
    // Terms summed in input order: 100 genuine 1/101 terms each rounded
    // against the 1e16/101 head term (ulp 0.015625), inflating the cost.
    let mut edges: Vec<serde_json::Value> = vec![json!(["r", "a"])];
    edges.extend((0..100).map(|_| json!(["r", "b"])));
    let t = json!({"nodes": {"r": [0, 0], "a": [1e16, 0], "b": [1, 0]},
        "edge_sequence": edges, "root": "r", "path_weight": 0, "alpha": 1});
    let cost = handle_op("cost", &t).unwrap()["cost"].as_f64().unwrap();
    let want = (1e16 + 100.0) / 101.0;
    assert!((cost - want).abs() < 0.1, "{cost} vs {want}");
}
#[test]
fn derivative_diff_overflow_scaled_wave111() {
    // values[j+1]-values[j] overflowed although the weighted derivative
    // is finite (alpha 0.01 keeps coefficients O(1)).
    let o = handle_op(
        "derivative",
        &json!({"values": [0, 1.7e308, -1.7e308], "alpha": 0.01}),
    )
    .unwrap();
    let d = o["derivative"].as_array().unwrap();
    assert_eq!(d.len(), 3);
    let last = d[2].as_f64().unwrap();
    assert!(last.is_finite() && last > 1e308 && last < 1.2e308, "{o}");
}
