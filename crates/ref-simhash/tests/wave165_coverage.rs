// Wave165: ref-simhash 30 -> 36. Composition: 1 guard + 5 defect.
use ref_simhash::{fingerprint, handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-simhash"))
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
fn guard_valid_semantics_preserved() {
    let a = fingerprint(&[("Alpha".into(), 1.0), ("beta".into(), 1.0)]).unwrap();
    let b = fingerprint(&[("beta".into(), 1.0), ("alpha".into(), 1.0)]).unwrap();
    assert_eq!(a["fingerprint"], b["fingerprint"]);
    // Accented case folding still folds.
    let upper = fingerprint(&[("\u{c9}clair".into(), 1.0)]).unwrap();
    let lower = fingerprint(&[("\u{e9}clair".into(), 1.0)]).unwrap();
    assert_eq!(upper["fingerprint"], lower["fingerprint"]);
    let fp = a["fingerprint"].as_str().unwrap().to_string();
    let d = handle_op("distance", &json!({"a": fp, "b": fp})).unwrap();
    assert_eq!(d["hamming"], 0);
}

#[test]
fn field_and_element_shapes_named_with_index() {
    // Non-object/unknown-field errors named no shape; per-feature
    // errors named neither the index nor the actual shape, and
    // weight null conflated with mistyped.
    let e = handle_op("fingerprint", &json!([])).unwrap_err();
    assert!(e.message.contains("array"), "{}", e.message);
    let e = handle_op("fingerprint", &json!({"bogus": true})).unwrap_err();
    assert!(
        e.message.contains("bogus") && e.message.contains("boolean"),
        "{}",
        e.message
    );
    let e = handle_op("fingerprint", &json!({"features": ["ok", 42]})).unwrap_err();
    assert!(
        e.message.contains("features[1]") && e.message.contains("number"),
        "{}",
        e.message
    );
    let e = handle_op(
        "fingerprint",
        &json!({"features": [{"token": "a", "weight": null}]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("features[0]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op(
        "fingerprint",
        &json!({"features": [{"token": "a", "weight": "heavy"}]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("features[0]") && e.message.contains("string"),
        "{}",
        e.message
    );
    let e = handle_op(
        "fingerprint",
        &json!({"features": [{"token": "a", "bogus": [1]}]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("features[0]")
            && e.message.contains("bogus")
            && e.message.contains("array"),
        "{}",
        e.message
    );
    let e = handle_op("fingerprint\u{a0}", &json!({})).unwrap_err();
    assert!(!e.message.contains('\u{a0}'), "echo leaked: {}", e.message);
}

#[test]
fn fingerprint_validation_errors_name_feature_index() {
    // Token/weight validation reported no index, so a bad feature
    // in a 10k set was unactionable (cf. benford wave129).
    let e = handle_op("fingerprint", &json!({"features": ["ok", " padded"]})).unwrap_err();
    assert!(e.message.contains("features[1]"), "{}", e.message);
    let e = handle_op(
        "fingerprint",
        &json!({"features": [{"token": "ok", "weight": 1.0}, {"token": "bad", "weight": 0.0}]}),
    )
    .unwrap_err();
    assert!(e.message.contains("features[1]"), "{}", e.message);
    let e = fingerprint(&[("ok".into(), 1.0), ("bad\u{e0100}".into(), 1.0)]).unwrap_err();
    assert!(e.message.contains("features[1]"), "{}", e.message);
    // Uppercase distance fingerprints stay accepted (wave30 pin).
    assert!(handle_op(
        "distance",
        &json!({"a": "0123456789ABCDEF", "b": "0123456789abcdef"})
    )
    .is_ok());
}

#[test]
fn cli_envelope_shapes_distinct() {
    let (ok, _, stderr) = run_bin(b"[1,2]");
    assert!(!ok && stderr.contains("array"), "{stderr}");
    let (ok, _, stderr) = run_bin("{\"op\":\"distance\",\"input\":{},\"x\u{e0100}\":1}".as_bytes());
    assert!(
        !ok && stderr.contains("unknown") && !stderr.contains('\u{e0100}'),
        "{stderr}"
    );
    let (ok, _, stderr) = run_bin(br#"{"op":42,"input":{}}"#);
    assert!(!ok && stderr.contains("number"), "{stderr}");
    let (ok, _, stderr) = run_bin(br#"{"op":"distance"}"#);
    assert!(!ok && stderr.contains("missing"), "{stderr}");
}

#[test]
fn token_unicode_canonical_identity() {
    // Decomposed accents, Kelvin/Angstrom signs and dotted capital
    // I minted lookalike/colliding token identities under case
    // folding; unicode space separators did the same for spaces.
    for tok in [
        "e\u{301}clair",   // decomposed é
        "\u{212a}elvin",   // Kelvin sign folds to k
        "\u{212b}ngstrom", // Angstrom sign folds to å
        "\u{130}stanbul",  // İ lowercases to i + combining dot
        "a\u{a0}b",
        "a\u{2003}b",
    ] {
        assert!(
            fingerprint(&[(tok.into(), 1.0)]).is_err(),
            "token {tok:?} accepted"
        );
    }
    assert!(fingerprint(&[("\u{e9}clair".into(), 1.0)]).is_ok());
}

#[test]
fn manifest_declares_strict_and_checked_in_sync() {
    let m = manifest();
    assert!(m.description.contains("strict"), "{}", m.description);
    for c in &m.contracts {
        assert!(
            c.description.contains("strict"),
            "{}: {}",
            c.op,
            c.description
        );
    }
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/simhash.v1.json");
    let checked: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(checked, serde_json::to_value(&m).unwrap());
}
