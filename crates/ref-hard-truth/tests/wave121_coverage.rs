// Wave121: ref-hard-truth 20 -> 26. Composition: 1 valid + 5 defect.
use ref_hard_truth::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-hard-truth"))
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
    assert_eq!(
        handle_op("words", &json!({"text": "Don't stop"})).unwrap()["words"],
        json!(["don't", "stop"])
    );
    let r = handle_op("softmax", &json!({"scores": [0.0, 0.0]})).unwrap();
    assert_eq!(r["probabilities"], json!([0.5, 0.5]));
    let r = handle_op("parse_iso", &json!({"text": "1970-01-01T00:00:00Z"})).unwrap();
    assert_eq!(r["epoch"], json!(0.0));
    let (ok, out) = run_bin(&[], br#"{"op":"words","input":{"text":"hi there"}}"#);
    assert!(ok && out.contains("\"hi\""), "{out}");
}

#[test]
fn defect_manifest_file_stale_and_schema_items_wave121() {
    let path = format!(
        "{}/manifests/hard-truth.v1.json",
        env!("CARGO_MANIFEST_DIR")
    );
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
    assert_eq!(
        by_op("softmax")["properties"]["scores"]["items"]["type"],
        json!("number")
    );
    let samples = by_op("train_hinge")["properties"]["samples"].clone();
    assert_eq!(samples["items"]["type"], json!("object"), "{samples}");
    assert_eq!(
        samples["items"]["additionalProperties"],
        json!(false),
        "{samples}"
    );
    assert_eq!(
        samples["items"]["properties"]["label"]["maxLength"],
        json!(4096),
        "{samples}"
    );
    let lsm = by_op("lsm_score");
    assert_eq!(
        lsm["properties"]["a"]["additionalProperties"]["type"],
        json!("number"),
        "{lsm}"
    );
    assert_eq!(
        lsm["properties"]["a"]["additionalProperties"]["maximum"],
        json!(1),
        "{lsm}"
    );
}

#[test]
fn defect_bidi_echo_and_label_identity_wave121() {
    let mut obj = serde_json::Map::new();
    obj.insert("text".into(), json!("hi"));
    obj.insert("tex\u{202e}t".into(), json!(1));
    let e = handle_op("words", &serde_json::Value::Object(obj)).unwrap_err();
    assert!(
        !e.message.contains('\u{202e}'),
        "raw bidi echoed: {:?}",
        e.message
    );
    // Train labels are identities: bidi/invisible lookalikes refused.
    for label in ["a\u{202e}b", "a\u{200b}b", "\u{feff}ab"] {
        let samples = json!([
            {"text": "the quick brown fox", "label": label},
            {"text": "lazy dogs sleep", "label": "b"}
        ]);
        assert!(
            handle_op("train_hinge", &json!({"samples": samples, "epochs": 1})).is_err(),
            "label {label:?} accepted"
        );
    }
}

#[test]
fn defect_main_envelope_cli_and_stdin_cap_wave121() {
    assert!(!run_bin(&["--bogus"], b"{}").0);
    assert!(!run_bin(&["--manifest", "extra"], b"").0);
    for bad in [
        &br#"{"op":"words","input":{"text":"hi"},"extra":1}"#[..],
        br#"{"op":"words"}"#,
        br#"{"op":7,"input":{"text":"hi"}}"#,
        br#"["words"]"#,
    ] {
        assert!(!run_bin(&[], bad).0, "{}", String::from_utf8_lossy(bad));
    }
    let mut big = br#"{"op":"words","input":{"text":"hi"}}"#.to_vec();
    big.resize(16 * 1024 * 1024 + 1, b' ');
    assert!(!run_bin(&[], &big).0);
}

#[test]
fn defect_parse_iso_mistyped_components_wave121() {
    // f64 parsing accepted exponent/signed/trailing-dot time and offset
    // components, and single-digit dates, that fromisoformat rejects.
    for t in [
        "2026-01-01T1e1:00:00Z",
        "2026-01-01T+12:00:00Z",
        "2026-01-01T12:00:00.Z",
        "2026-01-01T12:00:00+1e1:00",
        "2026-1-01",
        "2026-01-1",
        "2026-01-01T12:00:00+00:60",
    ] {
        let r = handle_op("parse_iso", &json!({"text": t})).unwrap();
        assert!(r["epoch"].is_null(), "{t} -> {r}");
    }
    // Valid forms still parse (fractional seconds, offset seconds).
    for t in [
        "2026-01-01T12:00:00.5Z",
        "2026-01-01T12:00:00+00:00:00",
        "2026-01-01 12:00",
    ] {
        let r = handle_op("parse_iso", &json!({"text": t})).unwrap();
        assert!(r["epoch"].is_number(), "{t} -> {r}");
    }
}

#[test]
fn defect_parse_vector_python_float_forms_wave121() {
    // Source is Python float(): digit-group underscores are valid there
    // and were silently nulled here.
    let r = handle_op("parse_vector", &json!({"text": "[1_000, 2_0.5]"})).unwrap();
    assert_eq!(r["vector"], json!([1000.0, 20.5]), "{r}");
    // Malformed underscore forms stay null, as in Python.
    for t in ["[1__000]", "[_1000]", "[1000_]", "[1_.5]"] {
        let r = handle_op("parse_vector", &json!({"text": t})).unwrap();
        assert!(r["vector"].is_null(), "{t} -> {r}");
    }
}
