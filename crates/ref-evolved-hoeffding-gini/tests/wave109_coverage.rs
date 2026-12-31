use ref_evolved_hoeffding_gini::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-evolved-hoeffding-gini"))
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
fn valid_semantics_preserved_wave109() {
    let o = handle_op("bound", &json!({"r":1,"delta":0.05,"n":100})).unwrap();
    let eps = o["epsilon"].as_f64().unwrap();
    assert!((eps - 0.12238734153404082).abs() < 1e-12, "eps {eps}");
    let o = handle_op("impurity", &json!({"counts":[50,50]})).unwrap();
    assert_eq!(o["impurity"], json!(0.5));
    let o = handle_op("gini_coefficient", &json!({"values":[0,0,0,10]})).unwrap();
    assert!((o["gini"].as_f64().unwrap() - 0.75).abs() < 1e-12);
    let o = handle_op(
        "gain",
        &json!({"parent":[50,50],"left":[50,0],"right":[0,50]}),
    )
    .unwrap();
    assert_eq!(o["gain"], json!(0.5));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave109() {
    manifest_file_current("evolved-hoeffding-gini.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[2].input_schema["properties"]["values"]["items"]["type"],
        json!("number")
    );
    assert_eq!(
        c[2].input_schema["properties"]["values"]["items"]["minimum"],
        json!(0)
    );
    assert_eq!(
        c[2].input_schema["properties"]["values"]["minItems"],
        json!(1)
    );
    assert_eq!(
        c[3].input_schema["properties"]["counts"]["items"]["minimum"],
        json!(0)
    );
    assert_eq!(
        c[4].input_schema["properties"]["parent"]["items"]["type"],
        json!("number")
    );
    let splits = &c[5].input_schema["properties"]["splits"]["additionalProperties"];
    assert_eq!(splits["type"], json!("array"));
    assert_eq!(splits["minItems"], json!(2));
    assert_eq!(splits["maxItems"], json!(2));
    assert_eq!(
        c[6].input_schema["properties"]["delta"]["default"],
        json!(1e-7)
    );
    assert_eq!(
        c[6].input_schema["properties"]["tie_threshold"]["default"],
        json!(0.05)
    );
    assert_eq!(
        c[6].input_schema["properties"]["n_samples"]["default"],
        json!(1)
    );
}
#[test]
fn binary_surface_bounded_wave109() {
    binary_bundle(
        br#"{"op":"bound","input":{"r":1,"delta":0.05,"n":10}}"#,
        "bound",
    );
}
#[test]
fn split_attr_identity_and_total_budget_wave109() {
    assert!(handle_op(
        "gains",
        &json!({"parent":[1,1],"splits":{"a\u{202e}":[[1,0],[0,1]]}})
    )
    .is_err());
    assert!(handle_op(
        "gains",
        &json!({"parent":[1,1],"splits":{"a\u{200b}":[[1,0],[0,1]]}})
    )
    .is_err());
    // Per-attr 4096 cap but no total: 3000 attrs x 4096 chars cloned into
    // the output map.
    let mut splits = serde_json::Map::new();
    for i in 0..3000 {
        splits.insert(
            format!("{i:04}{}", "x".repeat(4092)),
            json!([[1, 0], [0, 1]]),
        );
    }
    assert!(handle_op("gains", &json!({"parent":[1,1],"splits":splits})).is_err());
}
#[test]
fn partition_tolerance_and_cancellation_wave109() {
    // Partition tolerance 1e-9*max(parent,1) accepted children 900x the
    // parent when counts are tiny.
    assert!(handle_op(
        "gain",
        &json!({"parent":[1e-12,1e-12],"left":[9e-10,0],"right":[0,9e-10]})
    )
    .is_err());
    // Impurity 1-sum(p^2) cancelled to exactly 0 for a dominant class.
    let o = handle_op("impurity", &json!({"counts":[1,1e-16]})).unwrap();
    let v = o["impurity"].as_f64().unwrap();
    assert!(v > 1.9e-16 && v < 2.1e-16, "impurity {v}");
    // Same cancellation zeroed a genuine tiny gain.
    let o = handle_op(
        "gain",
        &json!({"parent":[1e16,1],"left":[1e16,0],"right":[0,1]}),
    )
    .unwrap();
    let v = o["gain"].as_f64().unwrap();
    assert!(v > 1.9e-16 && v < 2.1e-16, "gain {v}");
    // Gini numerator cancelled for near-equal values (true ~4.44e-13).
    let o = handle_op(
        "gini_coefficient",
        &json!({"values":[1,1.000000000001,1.000000000002]}),
    )
    .unwrap();
    let v = o["gini"].as_f64().unwrap();
    assert!(v > 4.0e-13 && v < 4.9e-13, "gini {v}");
}
#[test]
fn hybrid_parent_and_no_candidate_epsilon_wave109() {
    // Hybrid with a single-class parent and no candidates returned a
    // vacuous no_candidates decision; score rejects the same parent.
    assert!(handle_op("hybrid", &json!({"parent":[5],"splits":{}})).is_err());
    // No-candidates epsilon was 0.0, falsely signalling certainty; the
    // actual bound for parent [1,1], delta=1e-7, n=1 is ~1.419.
    let o = handle_op("hybrid", &json!({"parent":[1,1],"splits":{}})).unwrap();
    assert_eq!(o["reason"], json!("no_candidates"));
    let eps = o["epsilon"].as_f64().unwrap();
    assert!(eps > 1.41 && eps < 1.43, "epsilon {eps}");
}
