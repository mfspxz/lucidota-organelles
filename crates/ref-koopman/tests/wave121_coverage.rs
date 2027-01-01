// Wave121: ref-koopman 20 -> 26. Composition: 1 valid + 5 defect.
use ref_koopman::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-koopman"))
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
    let r = handle_op("fit", &json!({"trajectory": [[1.0], [2.0], [4.0], [8.0]]})).unwrap();
    assert!((r["eigenvalues"][0][0].as_f64().unwrap() - 2.0).abs() < 1e-9);
    let f = handle_op("forecast", &json!({"K": [[2.0]], "x0": [1.0], "steps": 0})).unwrap();
    assert_eq!(f["forecast"], json!([]));
    let (ok, out) = run_bin(&[], br#"{"op":"lift","input":{"x":[2.0,3.0]}}"#);
    assert!(ok && out.contains("\"lifted\""), "{out}");
}

#[test]
fn defect_manifest_file_stale_and_schema_items_wave121() {
    let path = format!("{}/manifests/koopman.v1.json", env!("CARGO_MANIFEST_DIR"));
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        on_disk,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale vs code manifest"
    );
    let by_op = |op: &str| {
        manifest()
            .contracts
            .into_iter()
            .find(|c| c.op == op)
            .unwrap()
            .input_schema
    };
    for (op, field) in [
        ("dmd", "X"),
        ("dmd", "X_prime"),
        ("fit", "trajectory"),
        ("forecast", "K"),
        ("reconstruction", "trajectory"),
        ("reconstruction", "K"),
    ] {
        let s = by_op(op);
        assert_eq!(
            s["properties"][field]["items"]["items"]["type"],
            json!("number"),
            "{op}.{field}: {s}"
        );
    }
    assert_eq!(
        by_op("fit")["properties"]["trajectory"]["maxItems"],
        json!(10000)
    );
    assert_eq!(
        by_op("dmd")["properties"]["rank"]["maximum"],
        json!(1000000)
    );
    assert_eq!(
        by_op("lift")["properties"]["degree"]["maximum"],
        json!(1000000)
    );
}

#[test]
fn defect_bidi_invisible_error_echo_wave121() {
    let mut input = json!({"x": [1.0]});
    input["deg\u{202e}ree"] = json!(2);
    let e = handle_op("lift", &input).unwrap_err();
    assert!(
        !e.message.contains('\u{202e}'),
        "raw bidi echoed: {:?}",
        e.message
    );
    let e = handle_op("lift\u{200b}", &json!({})).unwrap_err();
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
        &br#"{"op":"lift","input":{"x":[1.0]},"extra":1}"#[..],
        br#"{"op":"lift"}"#,
        br#"{"op":7,"input":{"x":[1.0]}}"#,
        br#"["lift"]"#,
    ] {
        assert!(!run_bin(&[], bad).0, "{}", String::from_utf8_lossy(bad));
    }
    let mut big = br#"{"op":"lift","input":{"x":[1.0]}}"#.to_vec();
    big.resize(16 * 1024 * 1024 + 1, b' ');
    assert!(!run_bin(&[], &big).0);
}

#[test]
fn defect_scalar_caps_before_cast_wave121() {
    // rank/degree were unbounded (rank cast u64->usize before any bound,
    // a 32-bit truncation class; degree echoed whole in the warning).
    assert!(handle_op(
        "fit",
        &json!({"trajectory": [[1.0], [2.0]], "rank": 18446744073709551615u64})
    )
    .is_err());
    assert!(handle_op(
        "fit",
        &json!({"trajectory": [[1.0], [2.0]], "rank": 1000001})
    )
    .is_err());
    assert!(handle_op("lift", &json!({"x": [1.0], "degree": 1000001})).is_err());
    // Boundary values still work: rank capped to dimension internally,
    // degree >2 keeps its pinned warning fallback.
    assert!(handle_op(
        "fit",
        &json!({"trajectory": [[1.0], [2.0], [4.0]], "rank": 1000000})
    )
    .is_ok());
    let r = handle_op("lift", &json!({"x": [1.0], "degree": 1000000})).unwrap();
    assert!(r["warning"].as_str().unwrap().contains("1000000"));
}

#[test]
fn defect_number_list_cap_wave121() {
    // f64_list had no length cap (sibling hard-truth caps at 100000):
    // an oversized x0 was fully materialized before the dimension check.
    let big: Vec<f64> = vec![1.0; 100_001];
    let e = handle_op("forecast", &json!({"K": [[1.0]], "x0": big, "steps": 1})).unwrap_err();
    assert!(
        e.message.contains("100000"),
        "cap not enforced first: {}",
        e.message
    );
    let e = handle_op("lift", &json!({"x": vec![1.0; 100_001]})).unwrap_err();
    assert!(e.message.contains("100000"), "{}", e.message);
}
