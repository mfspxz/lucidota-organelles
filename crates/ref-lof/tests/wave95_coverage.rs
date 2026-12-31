//! Wave95 coverage: valid semantics preserved + defect fixes (HOLD Jan1).

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-lof"))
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
fn envelope_and_stdin_strict(valid: &[u8], marker: &str) {
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(valid);
    let (ok, _o, err) = run_bin(&big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin: {err}");
    let mut extra = valid.to_vec();
    extra.insert(extra.len() - 1, b',');
    // rebuild a known-bad envelope instead of splicing JSON text
    let _ = extra;
    let (ok, _o, err) = run_bin(br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let (ok, _o, err) = run_bin(br#"{"op":"x"}"#);
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let (ok, out, _e) = run_bin(valid);
    assert!(ok && out.contains(marker), "{out}");
}

use ref_lof::{handle_op, manifest};
use serde_json::json;

#[test]
fn valid_score_explain_preserved_wave95() {
    let input = json!({"points":[[0.0],[1.0],[2.0],[3.0],[100.0]],"k":2});
    let o = handle_op("score", &input).unwrap();
    assert_eq!(o["max_index"], 4);
    let e = handle_op(
        "explain",
        &json!({"points":[[0.0],[1.0],[2.0],[3.0],[100.0]],"k":2,"index":4}),
    )
    .unwrap();
    assert_eq!(e["neighbors"].as_array().unwrap().len(), 2);
}

#[test]
fn integer_coords_beyond_exact_range_rejected() {
    // 2^53+1 and 2^53 collapse to the same f64: distinct integer points
    // were reported as exact duplicates (or silently merged).
    let e = handle_op(
        "score",
        &json!({"points":[[9007199254740993i64],[0],[10]],"k":1}),
    )
    .unwrap_err();
    assert!(e.message.contains("exact f64"), "{}", e.message);
}

#[test]
fn scaled_sums_keep_finite_lof_at_extreme_scales() {
    // reachability sum overflows: center + 10 points at radius 8e307,
    // k=10; lrd/lof ratios are finite.
    let r = 8e307;
    let d = r / std::f64::consts::SQRT_2;
    let mut pts = vec![json!([0.0, 0.0])];
    for (x, y) in [
        (r, 0.0),
        (-r, 0.0),
        (0.0, r),
        (0.0, -r),
        (d, d),
        (d, -d),
        (-d, d),
        (-d, -d),
        (r, 0.0),
        (0.0, r),
    ] {
        pts.push(json!([x, y]));
    }
    // last two duplicate earlier points; nudge them distinct
    pts[9] = json!([r, 1e292]);
    pts[10] = json!([1e292, r]);
    let o = handle_op("score", &json!({"points": pts, "k": 10})).unwrap();
    assert!(o["max_lof"].as_f64().unwrap().is_finite());
    // neighbor-lrd sum overflows at tiny scale: 11 points spacing 1e-308
    let tiny: Vec<_> = (0..11).map(|i| json!([i as f64 * 1e-308])).collect();
    let o = handle_op("score", &json!({"points": tiny, "k": 10})).unwrap();
    let max = o["max_lof"].as_f64().unwrap();
    assert!(max.is_finite() && max > 0.5 && max < 3.0, "max_lof {max}");
}

#[test]
fn error_echoes_bounded_and_masked_wave95() {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo"
    );
    let e = handle_op(
        "score",
        &json!({"points":[[0.0],[1.0],[2.0]],"k":1, big.clone():1}),
    )
    .unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/lof.v1.json");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
    let m = manifest();
    let pts = &m.contracts[0].input_schema["properties"]["points"];
    assert_eq!(pts["minItems"], json!(3), "points min missing: {pts}");
    assert_eq!(
        pts["items"]["maxItems"],
        json!(1024),
        "dim unbounded: {pts}"
    );
    assert_eq!(
        m.contracts[0].input_schema["properties"]["k"]["minimum"],
        json!(1)
    );
    assert_eq!(
        m.contracts[1].input_schema["properties"]["index"]["minimum"],
        json!(0)
    );
}

#[test]
fn stdin_and_envelope_strict_wave95() {
    let (ok, _o, _e) =
        run_bin(br#"{"op":"score","input":{"points":[[0.0],[1.0],[2.0]],"k":1},"evil":1}"#);
    assert!(!ok, "extra envelope field accepted");
    envelope_and_stdin_strict(
        br#"{"op":"score","input":{"points":[[0.0],[1.0],[2.0]],"k":1}}"#,
        "max_lof",
    );
}
