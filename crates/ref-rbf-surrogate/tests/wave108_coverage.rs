use ref_rbf_surrogate::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-rbf-surrogate"))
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
    let o = handle_op("gaussian", &json!({"r": 0})).unwrap();
    assert_eq!(o["value"], json!(1.0));
    let o = handle_op("euclidean", &json!({"a": [0, 0], "b": [3, 4]})).unwrap();
    assert_eq!(o["distance"], json!(5.0));
    let o = handle_op(
        "fit_predict",
        &json!({"points": [[0], [1]], "values": [1, 2],
        "queries": [[0]]}),
    )
    .unwrap();
    assert!((o["predictions"][0].as_f64().unwrap() - 1.0).abs() < 1e-6);
}
#[test]
fn manifest_file_and_schema_bounds_current_wave108() {
    manifest_file_current("rbf-surrogate.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["epsilon"]["default"],
        json!(1.0)
    );
    assert_eq!(
        c[2].input_schema["properties"]["a"]["items"]["items"]["type"],
        json!("number")
    );
    assert_eq!(
        c[3].input_schema["properties"]["points"]["items"]["items"]["type"],
        json!("number")
    );
    assert_eq!(
        c[3].input_schema["properties"]["ridge"]["default"],
        json!(1e-9)
    );
    assert_eq!(
        c[3].input_schema["properties"]["values"]["minItems"],
        json!(1)
    );
    assert_eq!(
        c[4].input_schema["properties"]["minimize"]["default"],
        json!(true)
    );
}
#[test]
fn binary_surface_bounded_wave108() {
    binary_bundle(br#"{"op":"gaussian","input":{"r":0}}"#, "gaussian");
}
#[test]
fn kernel_far_apart_overflow_wave108() {
    // diff 1e308-(-1e308)=inf made euclidean reject, although the kernel
    // between the centers is exp(-(2e308)^2)=0 and the fit is identity.
    let o = handle_op(
        "fit_predict",
        &json!({"points": [[1e308], [-1e308]],
        "values": [1, 2], "queries": [[1e308], [-1e308]]}),
    )
    .unwrap();
    assert!((o["predictions"][0].as_f64().unwrap() - 1.0).abs() < 1e-6);
    assert!((o["predictions"][1].as_f64().unwrap() - 2.0).abs() < 1e-6);
}
#[test]
fn solve_row_equilibration_wave108() {
    // diag(1e308, 1e-308) is perfectly conditioned after row scaling, but
    // the global-scale singularity test rejected the tiny pivot.
    let o = handle_op(
        "solve_linear",
        &json!({"a": [[1e308, 0], [0, 1e-308]],
        "b": [1e308, 1e-308]}),
    )
    .unwrap();
    assert_eq!(o["x"], json!([1.0, 1.0]));
    // Zero matrix: scale=0 made the singularity test 0<0 false, falling
    // through to NaN; must reject as singular.
    let e = handle_op("solve_linear", &json!({"a": [[0, 0], [0, 0]], "b": [1, 2]})).unwrap_err();
    assert!(e.message.contains("singular"), "{}", e.message);
}
#[test]
fn fit_kernel_work_cap_dimension_wave108() {
    // Kernel construction is O(n^2*d); the cap only counted n^3.
    // n=215, d=465: n^3=9.9M under cap, n^2*d=21M over.
    let points: Vec<_> = (0..215)
        .map(|i| {
            let mut row = vec![json!(0.0); 465];
            row[0] = json!(i as f64);
            json!(row)
        })
        .collect();
    let values: Vec<_> = (0..215).map(|i| json!(i as f64)).collect();
    let e = handle_op(
        "fit_predict",
        &json!({"points": points, "values": values,
        "queries": [vec![json!(0.0); 465]]}),
    )
    .unwrap_err();
    assert!(e.message.contains("work cap"), "{}", e.message);
}
