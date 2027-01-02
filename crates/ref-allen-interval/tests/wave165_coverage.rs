// Wave165: ref-allen-interval 30 -> 36. Composition: 1 guard + 5 defect.
use ref_allen_interval::{compose, handle_op, manifest, relate};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-allen-interval"))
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
    assert_eq!(relate((0.0, 5.0), (10.0, 20.0)).unwrap(), "before");
    assert_eq!(compose("before", "before").unwrap(), vec!["before"]);
    // Integer endpoint at exactly 2^53 is exact and accepted.
    let o = handle_op(
        "relate",
        &json!({"a": [0, 9007199254740992i64], "b": [9007199254740992i64, 9007199254740993i64]}),
    );
    // 2^53+1 as an integer literal is beyond exact range: rejected.
    assert!(o.is_err());
    let o = handle_op("relate", &json!({"a": [0, 10], "b": [10, 20]})).unwrap();
    assert_eq!(o["relation"], "meets");
}

#[test]
fn field_shapes_named_and_interval_length_named() {
    let e = handle_op("relate", &json!([])).unwrap_err();
    assert!(e.message.contains("array"), "{}", e.message);
    let e = handle_op("relate", &json!({"bogus": [1]})).unwrap_err();
    assert!(
        e.message.contains("bogus") && e.message.contains("array"),
        "{}",
        e.message
    );
    // Wrong-length interval did not name the actual length.
    let e = handle_op("relate", &json!({"a": [0, 1, 2], "b": [3, 4]})).unwrap_err();
    assert!(
        e.message.contains('a') && e.message.contains('3'),
        "{}",
        e.message
    );
    let e = handle_op("relate\u{a0}", &json!({})).unwrap_err();
    assert!(!e.message.contains('\u{a0}'), "echo leaked: {}", e.message);
}

#[test]
fn relate_errors_name_interval_and_endpoint() {
    // relate() reported one generic message for every degenerate
    // interval, naming neither the interval nor the endpoint.
    let e = relate((5.0, 5.0), (0.0, 1.0)).unwrap_err();
    assert!(e.message.contains("a must"), "{}", e.message);
    let e = relate((0.0, 1.0), (2.0, 2.0)).unwrap_err();
    assert!(e.message.contains("b must"), "{}", e.message);
    let e = relate((f64::NAN, 1.0), (0.0, 1.0)).unwrap_err();
    assert!(e.message.contains("a start"), "{}", e.message);
    let e = relate((0.0, 1.0), (0.0, f64::INFINITY)).unwrap_err();
    assert!(e.message.contains("b end"), "{}", e.message);
    // Represented float endpoints at/above 2^53 stay accepted
    // (wave31 pin); integer literals beyond exact range reject.
    let o = handle_op(
        "relate",
        &json!({"a": [0, 9007199254740992u64], "b": [9007199254740992u64, 9007199254740994.0]}),
    )
    .unwrap();
    assert_eq!(o["relation"], "meets");
}

#[test]
fn compose_unknown_relation_names_field() {
    // compose errors echoed both names without saying which one
    // was unknown/too long, and padded names echoed raw spaces.
    let e = compose("bogus", "before").unwrap_err();
    assert!(e.message.contains("first"), "{}", e.message);
    let e = compose("before", "bogus").unwrap_err();
    assert!(e.message.contains("second"), "{}", e.message);
    let long = "x".repeat(65);
    let e = compose(&long, "before").unwrap_err();
    assert!(e.message.contains("first"), "{}", e.message);
    let e = compose(" before", "before").unwrap_err();
    assert!(
        e.message.contains("first") && !e.message.contains(" before"),
        "{}",
        e.message
    );
    let e = compose("before\u{e0100}", "before").unwrap_err();
    assert!(!e.message.contains('\u{e0100}'), "{}", e.message);
}

#[test]
fn cli_envelope_shapes_distinct() {
    let (ok, _, stderr) = run_bin(b"[1,2]");
    assert!(!ok && stderr.contains("array"), "{stderr}");
    let (ok, _, stderr) = run_bin("{\"op\":\"relate\",\"input\":{},\"x\u{e0100}\":1}".as_bytes());
    assert!(
        !ok && stderr.contains("unknown") && !stderr.contains('\u{e0100}'),
        "{stderr}"
    );
    let (ok, _, stderr) = run_bin(br#"{"op":42,"input":{}}"#);
    assert!(!ok && stderr.contains("number"), "{stderr}");
    let (ok, _, stderr) = run_bin(br#"{"op":"relate"}"#);
    assert!(!ok && stderr.contains("missing"), "{stderr}");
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
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/allen-interval.v1.json"
    );
    let checked: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(checked, serde_json::to_value(&m).unwrap());
}
