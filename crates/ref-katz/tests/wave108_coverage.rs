use ref_katz::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-katz"))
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
fn valid_semantics_preserved_wave108() {
    let o = handle_op(
        "centrality",
        &json!({"edges": [
        {"from": "a", "to": "b"}, {"from": "a", "to": "c"}, {"from": "b", "to": "c"}],
        "alpha": 0.5, "beta": 1.0}),
    )
    .unwrap();
    assert_eq!(o["converged"], json!(true));
    assert!((o["centrality"][0]["katz"].as_f64().unwrap() - 2.25).abs() < 1e-9);
}
#[test]
fn manifest_file_and_schema_bounds_current_wave108() {
    manifest_file_current("katz.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["edges"]["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        c[0].input_schema["properties"]["edges"]["items"]["properties"]["weight"]["default"],
        json!(1.0)
    );
    assert_eq!(
        c[0].input_schema["properties"]["alpha"]["default"],
        json!(0.1)
    );
    assert_eq!(
        c[0].input_schema["properties"]["beta"]["default"],
        json!(1.0)
    );
    assert_eq!(
        c[0].input_schema["properties"]["nodes"]["items"]["minLength"],
        json!(1)
    );
}
#[test]
fn binary_surface_bounded_wave108() {
    binary_bundle(
        br#"{"op":"spectral_radius","input":{"edges":[{"from":"a","to":"b"}]}}"#,
        "spectral_radius",
    );
}
#[test]
fn node_lookalikes_and_total_text_budget_wave108() {
    // Bidi/invisible lookalike was a distinct node identity.
    assert!(handle_op(
        "centrality",
        &json!({"edges": [
        {"from": "a\u{202e}", "to": "b"}]})
    )
    .is_err());
    assert!(handle_op(
        "centrality",
        &json!({"edges": [
        {"from": "a", "to": "b"}], "nodes": ["c\u{200b}"]})
    )
    .is_err());
    // Per-name 4096 cap but no total: 3000 duplicate edges x 8192 chars
    // cloned into the weight map keys.
    let a = "a".repeat(4096);
    let b = "b".repeat(4096);
    let edges: Vec<_> = (0..3000).map(|_| json!({"from": a, "to": b})).collect();
    assert!(handle_op("centrality", &json!({"edges": edges, "alpha": 0.0001})).is_err());
}
#[test]
fn huge_weights_scaled_wave108() {
    // 2-cycle w=1e308: sigma_max=rho=1e308 finite, but A x overflowed to
    // inf and both ops rejected; alpha=5e-309 gives alpha*sigma=0.5, x=2.
    let edges = json!([{"from": "a", "to": "b", "weight": 1e308},
                       {"from": "b", "to": "a", "weight": 1e308}]);
    let o = handle_op("spectral_radius", &json!({"edges": edges})).unwrap();
    assert!((o["spectral_radius"].as_f64().unwrap() / 1e308 - 1.0).abs() < 1e-9);
    let o = handle_op("centrality", &json!({"edges": edges, "alpha": 5e-309})).unwrap();
    assert!((o["centrality"][0]["katz"].as_f64().unwrap() - 2.0).abs() < 1e-9);
    // beta=1e308 with two unit in-edges: A^T x overflowed although
    // alpha=1e-308 makes the increment ~2.
    let o = handle_op(
        "centrality",
        &json!({"edges": [
        {"from": "a", "to": "c"}, {"from": "b", "to": "c"}],
        "alpha": 1e-308, "beta": 1e308}),
    )
    .unwrap();
    assert!(o["centrality"][0]["katz"].as_f64().unwrap().is_finite());
}
#[test]
fn alpha_max_tiny_sigma_not_null_wave108() {
    // 1/sigma overflowed to inf, serialized as null -- indistinguishable
    // from the sigma=0 no-bound case.
    let o = handle_op(
        "spectral_radius",
        &json!({"edges": [
        {"from": "a", "to": "b", "weight": 5e-324}]}),
    )
    .unwrap();
    assert_eq!(o["alpha_max_sufficient"], json!(f64::MAX));
}
