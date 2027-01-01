// Wave121: ref-cusum 20 -> 26. Composition: 1 valid + 5 defect.
use ref_cusum::{cusum, handle_op, manifest, median, CusumConfig};
use serde_json::json;

fn fixture() -> Vec<f64> {
    let mut y = vec![0.0; 60];
    y.extend(vec![5.0; 60]);
    y.extend(vec![0.0; 60]);
    for (i, v) in y.iter_mut().enumerate() {
        *v += ((i * 13) % 5) as f64 * 0.05;
    }
    y
}
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-cusum"))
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
    )
}

#[test]
fn valid_semantics_preserved_wave121() {
    let out = handle_op("cusum", &json!({"series": fixture()})).unwrap();
    assert_eq!(out["n"], json!(180));
    assert!(!out["alarms"].as_array().unwrap().is_empty());
    assert_eq!(
        handle_op("cusum", &json!({"series": [1.0]})).unwrap()["alarms"],
        json!([])
    );
    let (ok, out) = run_bin(&[], br#"{"op":"cusum","input":{"series":[0,0,0]}}"#);
    assert!(ok && out.contains("\"n\":3"), "{out}");
    let (ok, out) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"cusum\""), "{out}");
}

#[test]
fn defect_manifest_file_stale_and_schema_items_wave121() {
    let path = format!("{}/manifests/cusum.v1.json", env!("CARGO_MANIFEST_DIR"));
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        on_disk,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale vs code manifest"
    );
    let s = &manifest().contracts[0].input_schema;
    assert_eq!(
        s["properties"]["series"]["items"]["type"],
        json!("number"),
        "{s}"
    );
}

#[test]
fn defect_bidi_invisible_error_echo_wave121() {
    let mut obj = serde_json::Map::new();
    obj.insert("series".into(), json!([0.0, 1.0]));
    obj.insert("k\u{202e}sigma".into(), json!(1));
    let e = handle_op("cusum", &serde_json::Value::Object(obj)).unwrap_err();
    assert!(
        !e.message.contains('\u{202e}'),
        "raw bidi echoed: {:?}",
        e.message
    );
    let e = handle_op("cusum\u{200b}", &json!({"series": []})).unwrap_err();
    assert!(
        !e.message.contains('\u{200b}'),
        "raw zwsp echoed: {:?}",
        e.message
    );
}

#[test]
fn defect_main_envelope_cli_and_stdin_cap_wave121() {
    assert!(!run_bin(&["--bogus"], b"{}").0);
    assert!(!run_bin(&["--manifest", "extra"], b"").0);
    for bad in [
        &br#"{"op":"cusum","input":{"series":[]},"extra":1}"#[..],
        br#"{"op":"cusum"}"#,
        br#"{"op":7,"input":{"series":[]}}"#,
        br#"["cusum"]"#,
    ] {
        assert!(!run_bin(&[], bad).0, "{}", String::from_utf8_lossy(bad));
    }
    let mut big = br#"{"op":"cusum","input":{"series":[]}}"#.to_vec();
    big.resize(16 * 1024 * 1024 + 1, b' ');
    assert!(!run_bin(&[], &big).0);
}

#[test]
fn defect_direct_median_nonfinite_and_negzero_wave121() {
    // Public median: NaN poisoned the sort (Equal fallback) and -0 stayed -0.
    assert_eq!(median(vec![f64::NAN, 1.0, 3.0]), 2.0);
    assert_eq!(median(vec![f64::INFINITY, 1.0, 3.0]), 2.0);
    assert_eq!(median(vec![f64::NAN]), 0.0);
    assert!(!median(vec![-0.0]).is_sign_negative());
    assert_eq!(median(vec![3.0, 1.0, 2.0]), 2.0);
}

#[test]
fn defect_direct_ineffective_rebaseline_sanitized_wave121() {
    // handle_op rejects rebaseline_window 1..=2 (can never rebaseline);
    // the direct API silently accepted it and consumed the rebaseline
    // slot. Direct invalid config falls back to documented defaults.
    let base: Vec<(usize, i8)> = cusum(&fixture(), &CusumConfig::default())
        .iter()
        .map(|a| (a.index, a.direction))
        .collect();
    for w in [1usize, 2] {
        let cfg = CusumConfig {
            rebaseline_window: w,
            ..CusumConfig::default()
        };
        let got: Vec<(usize, i8)> = cusum(&fixture(), &cfg)
            .iter()
            .map(|a| (a.index, a.direction))
            .collect();
        assert_eq!(got, base, "window {w} not sanitized to default");
    }
}
