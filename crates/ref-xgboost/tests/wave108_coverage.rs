use ref_xgboost::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-xgboost"))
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
    let o = handle_op("sigmoid", &json!({"margin": 0})).unwrap();
    assert_eq!(o["p"], json!(0.5));
    let o = handle_op("leaf_weight", &json!({"gradient_sum": 2, "hessian_sum": 1})).unwrap();
    assert_eq!(o["weight"], json!(-1.0));
    let o = handle_op("config_kwargs", &json!({"num_class": 2})).unwrap();
    assert_eq!(o["kwargs"]["objective"], json!("binary:logistic"));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave108() {
    manifest_file_current("xgboost.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[2].input_schema["properties"]["reg_lambda"]["default"],
        json!(1.0)
    );
    assert_eq!(
        c[3].input_schema["properties"]["gamma"]["default"],
        json!(0.0)
    );
    assert_eq!(
        c[4].input_schema["properties"]["config"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        c[4].input_schema["properties"]["config"]["properties"]["n_estimators"]["default"],
        json!(96)
    );
    assert_eq!(
        c[4].input_schema["properties"]["config"]["properties"]["objective"]["type"],
        json!("string")
    );
    assert_eq!(
        c[1].input_schema["properties"]["y_true"]["items"]["maximum"],
        json!(1)
    );
}
#[test]
fn binary_surface_bounded_wave108() {
    binary_bundle(br#"{"op":"sigmoid","input":{"margin":0}}"#, "sigmoid");
}
#[test]
fn hess_tail_wave108() {
    // p rounded to exactly 1 at margin=40, so hess p(1-p)=0 although the
    // true hessian is ~4.248e-18.
    let o = handle_op("grad_hess", &json!({"y_true": [1], "margin": [40]})).unwrap();
    let h = o["hess"][0].as_f64().unwrap();
    assert!((h / 4.248354255291589e-18 - 1.0).abs() < 1e-6, "hess {h}");
    // Negative tail symmetric; empty grad_hess is pinned semantics
    // (wave14) and stays accepted.
    let o = handle_op("grad_hess", &json!({"y_true": [0], "margin": [-40]})).unwrap();
    let h = o["hess"][0].as_f64().unwrap();
    assert!((h / 4.248354255291589e-18 - 1.0).abs() < 1e-6, "hess {h}");
    assert!(handle_op("grad_hess", &json!({"y_true": [], "margin": []})).is_ok());
}
#[test]
fn split_gain_huge_denominators_wave108() {
    // hl+lam and hl+hr+lam overflowed to inf, zeroing every term: true
    // gain is 0.5*(1e-308 - 4/3e308) ~ -1.667e-309, not -0.
    let o = handle_op(
        "split_gain",
        &json!({"left_gradient": 1, "left_hessian": 1e308,
        "right_gradient": 1, "right_hessian": 1e308, "reg_lambda": 1e308}),
    )
    .unwrap();
    let g = o["gain"].as_f64().unwrap();
    assert!(
        g < 0.0 && (g / -1.6666666666667e-309 - 1.0).abs() < 0.01,
        "gain {g}"
    );
}
#[test]
fn config_objective_and_lookalikes_wave108() {
    // Any string was accepted as a multiclass objective and echoed.
    assert!(handle_op(
        "config_kwargs",
        &json!({"num_class": 3,
        "config": {"objective": "banana"}})
    )
    .is_err());
    let o = handle_op(
        "config_kwargs",
        &json!({"num_class": 3,
        "config": {"objective": "multi:softmax"}}),
    )
    .unwrap();
    assert_eq!(o["kwargs"]["objective"], json!("multi:softmax"));
    // Bidi/invisible lookalikes in echoed config strings.
    assert!(handle_op(
        "config_kwargs",
        &json!({"num_class": 2,
        "config": {"eval_metric": "mlogloss\u{202e}"}})
    )
    .is_err());
    // -0.0 reg_lambda/min_child_weight echoed as -0.0.
    let o = handle_op(
        "config_kwargs",
        &json!({"num_class": 2,
        "config": {"reg_lambda": -0.0, "min_child_weight": -0.0}}),
    )
    .unwrap();
    assert_eq!(o["kwargs"]["reg_lambda"].to_string(), "0.0");
    assert_eq!(o["kwargs"]["min_child_weight"].to_string(), "0.0");
}
