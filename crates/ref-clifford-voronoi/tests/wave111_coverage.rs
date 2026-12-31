use ref_clifford_voronoi::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-clifford-voronoi"))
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
    let o = handle_op(
        "distance",
        &json!({"point": [0, 0], "seeds": [[3, 4], [1, 0]]}),
    )
    .unwrap();
    assert_eq!(o["distances"], json!([5.0, 1.0]));
    assert_eq!(o["nearest"], json!(1));
    let o = handle_op(
        "rotate",
        &json!({"v": [1, 0], "target": [0, 1],
        "angle": std::f64::consts::FRAC_PI_2}),
    )
    .unwrap();
    let r = o["rotated"].as_array().unwrap();
    assert!(
        r[0].as_f64().unwrap().abs() < 1e-12 && (r[1].as_f64().unwrap() - 1.0).abs() < 1e-12,
        "{o}"
    );
}
#[test]
fn manifest_file_and_schema_bounds_current_wave111() {
    manifest_file_current("clifford-voronoi.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["a"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        c[0].input_schema["properties"]["a"]["properties"]["n"]["maximum"],
        json!(1024)
    );
    assert_eq!(
        c[0].input_schema["properties"]["grade"]["default"],
        json!(1)
    );
    assert_eq!(
        c[0].input_schema["properties"]["grade"]["maximum"],
        json!(1024)
    );
    assert_eq!(
        c[1].input_schema["properties"]["point"]["minItems"],
        json!(2)
    );
    assert_eq!(
        c[1].input_schema["properties"]["seeds"]["items"]["minItems"],
        json!(2)
    );
    assert_eq!(
        c[1].input_schema["properties"]["seeds"]["minItems"],
        json!(1)
    );
}
#[test]
fn binary_surface_bounded_wave111() {
    binary_bundle(
        br#"{"op":"distance","input":{"point":[0,0],"seeds":[[3,4]]}}"#,
        "distance",
    );
}
#[test]
fn duplicate_blade_tiny_coef_wave111() {
    // A first component with |coef| <= 1e-15 was dropped before the
    // duplicate check, so the same blade could be supplied twice.
    let a = json!({"n": 2, "components": [[[1], 1e-16], [[1], 2.0]]});
    let b = json!({"n": 2, "components": [[[2], 1.0]]});
    assert!(
        handle_op("product", &json!({"a": a, "b": b})).is_err(),
        "duplicate blade with tiny first coef accepted"
    );
}
#[test]
fn partition_both_distances_overflow_wave111() {
    // Both diffs overflowed to inf and tied to the first seed; the true
    // nearest is the second (1.9e308 < 2e308).
    let o = handle_op(
        "partition",
        &json!({"points": [[1e308, 0]],
        "seeds": [[-1e308, 0], [-0.9e308, 0]]}),
    )
    .unwrap();
    assert_eq!(o["regions"][0].as_array().unwrap().len(), 0, "{o}");
    assert_eq!(o["regions"][1].as_array().unwrap().len(), 1, "{o}");
}
#[test]
fn rotate_huge_plane_scaled_wave111() {
    // outer(v, target) overflowed at 1e200 scale although the rotor
    // (direction only) and the rotated point are finite.
    let o = handle_op(
        "rotate",
        &json!({"v": [1e200, 0], "target": [0, 1e200],
        "angle": std::f64::consts::FRAC_PI_2}),
    )
    .unwrap();
    let r = o["rotated"].as_array().unwrap();
    assert!(r[0].as_f64().unwrap().abs() / 1e200 < 1e-12, "{o}");
    assert!((r[1].as_f64().unwrap() / 1e200 - 1.0).abs() < 1e-12, "{o}");
}
