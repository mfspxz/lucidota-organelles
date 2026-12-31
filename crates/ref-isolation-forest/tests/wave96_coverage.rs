//! Wave96 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_isolation_forest::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-isolation-forest"))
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

#[test]
fn valid_score_and_c_factor_preserved_wave96() {
    let mut pts: Vec<_> = (0..50)
        .map(|i| json!([(i % 10) as f64 * 0.01, (i / 10) as f64 * 0.01]))
        .collect();
    pts.push(json!([10.0, 10.0]));
    let o = handle_op("score", &json!({"points": pts, "trees": 200, "seed": 7})).unwrap();
    assert_eq!(o["max_index"], 50);
    let c = handle_op("c_factor", &json!({"n": 3})).unwrap();
    assert!((c["c"].as_f64().unwrap() - 5.0 / 3.0).abs() < 1e-12);
    // Absent optionals keep defaults.
    let o = handle_op("score", &json!({"points": [[0.0], [1.0], [2.0], [100.0]]})).unwrap();
    assert_eq!(o["trees"], 100);
    assert_eq!(o["seed"], 42);
}

#[test]
fn integer_coords_beyond_exact_range_rejected() {
    // 2^53+1 rounds to 2^53 as f64: distinct integer points collapsed.
    let e = handle_op(
        "score",
        &json!({"points": [[9007199254740993i64], [0], [10]], "trees": 2}),
    )
    .unwrap_err();
    assert!(e.message.contains("exact f64"), "{}", e.message);
    // 2^53 itself is exact and stays accepted.
    assert!(handle_op(
        "score",
        &json!({"points": [[9007199254740992i64], [0], [10]], "trees": 2})
    )
    .is_ok());
}

#[test]
fn error_echoes_bounded_and_masked_wave96() {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo"
    );
    let e = handle_op("score", &json!({"points": [[0.0], [1.0]], big.clone(): 1})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/isolation-forest.v1.json"
    );
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
    let m = manifest();
    let props = &m.contracts[0].input_schema["properties"];
    assert_eq!(props["points"]["minItems"], json!(2), "points min: {props}");
    assert_eq!(props["points"]["maxItems"], json!(1000000));
    assert_eq!(props["points"]["items"]["maxItems"], json!(1024));
    assert_eq!(props["points"]["items"]["items"]["type"], json!("number"));
    assert_eq!(props["trees"]["minimum"], json!(1));
    assert_eq!(props["trees"]["maximum"], json!(10000));
    assert_eq!(props["subsample"]["minimum"], json!(2));
    assert_eq!(props["seed"]["minimum"], json!(1));
    assert_eq!(
        m.contracts[1].input_schema["properties"]["n"]["maximum"],
        json!(10000000)
    );
}

#[test]
fn stdin_and_envelope_strict_wave96() {
    let valid = br#"{"op":"c_factor","input":{"n":3}}"#;
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(valid);
    let (ok, _o, err) = run_bin(&big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin: {err}");
    let (ok, _o, err) = run_bin(br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let (ok, _o, err) = run_bin(br#"{"op":"c_factor"}"#);
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let (ok, _o, _e) = run_bin(br#"{"op":"c_factor","input":{"n":3},"evil":1}"#);
    assert!(!ok, "extra envelope field accepted");
    let (ok, out, _e) = run_bin(valid);
    assert!(ok && out.contains("\"c\""), "{out}");
}

#[test]
fn build_work_budget_counts_dimension() {
    // trees*n was the only work budget; tree building scans every
    // dimension per node, so dim=1024 at the trees*n cap was ~10^10
    // operations admitted as "within budget".
    let n = 200usize;
    let dim = 1024usize;
    let pts: Vec<Vec<f64>> = (0..n)
        .map(|i| (0..dim).map(|d| ((i * 31 + d * 17) % 997) as f64).collect())
        .collect();
    let e = handle_op(
        "score",
        &json!({"points": pts, "trees": 10000, "subsample": 200, "seed": 7}),
    )
    .unwrap_err();
    assert!(e.message.contains("work budget"), "{}", e.message);
}
