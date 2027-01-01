//! Wave129 coverage: guard + defect fixes (HOLD Jan1).
use ref_allen_interval::{compose, handle_op, inverse, manifest, relate, RELATIONS};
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
fn guard_compose_inverse_duality_all_pairs() {
    for r1 in RELATIONS {
        for r2 in RELATIONS {
            let c = compose(r1, r2).unwrap();
            let inv: Vec<&str> = compose(inverse(r2).unwrap(), inverse(r1).unwrap())
                .unwrap()
                .iter()
                .map(|r| inverse(r).unwrap())
                .collect();
            assert_eq!(c.len(), inv.len(), "{r1} {r2}");
            for r in &c {
                assert!(inv.contains(r), "{r1} {r2} {r}");
            }
        }
    }
    assert_eq!(relate((0.0, 1.0), (2.0, 3.0)).unwrap(), "before");
}

#[test]
fn missing_mistyped_null_distinct() {
    let missing = handle_op("relate", &json!({"b": [2, 3]})).unwrap_err();
    let null = handle_op("relate", &json!({"a": null, "b": [2, 3]})).unwrap_err();
    let mistyped = handle_op("relate", &json!({"a": "x", "b": [2, 3]})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let e = handle_op("relate", &json!({"a": [0, null], "b": [2, 3]})).unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
    let e = handle_op("relate", &json!({"a": [0, "x"], "b": [2, 3]})).unwrap_err();
    assert!(e.message.contains("string"), "{}", e.message);
    let e = handle_op("compose", &json!({"second": "before"})).unwrap_err();
    assert!(e.message.contains("missing"), "{}", e.message);
    let e = handle_op("compose", &json!({"first": null, "second": "before"})).unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
    let e = handle_op("compose", &json!({"first": 42, "second": "before"})).unwrap_err();
    assert!(e.message.contains("number"), "{}", e.message);
}

#[test]
fn extended_invisible_echo_masked_and_truncation_marked() {
    let op = format!(
        "x\u{fe0f}\u{e0041}\u{3164}\u{034f}\u{2800}\u{115f}\u{ffa0}\u{e0100}{}",
        "y".repeat(100)
    );
    let e = handle_op(&op, &json!({})).unwrap_err();
    for c in [
        '\u{fe0f}',
        '\u{e0041}',
        '\u{3164}',
        '\u{034f}',
        '\u{2800}',
        '\u{115f}',
        '\u{ffa0}',
        '\u{e0100}',
    ] {
        assert!(!e.message.contains(c), "echo leaked U+{:04X}", c as u32);
    }
    assert!(
        e.message.contains('\u{2026}'),
        "truncation unmarked: {}",
        e.message
    );
}

#[test]
fn manifest_contracts_declare_read_only() {
    for c in &manifest().contracts {
        assert_eq!(
            c.mutation_class,
            Some(organelle_manifest::MutationClass::ReadOnly),
            "contract {} mutation_class undeclared",
            c.op
        );
    }
}

#[test]
fn relation_name_bound_counts_chars_not_bytes() {
    // Schema maxLength counts characters; the handler counted bytes, so
    // a 40-char multibyte name was "too long" instead of unknown.
    let name = "\u{00e9}".repeat(40);
    let e = compose(&name, "before").unwrap_err();
    assert!(e.message.contains("unknown relation"), "{}", e.message);
    let long = "x".repeat(65);
    let e = compose(&long, "before").unwrap_err();
    assert!(e.message.contains("too long"), "{}", e.message);
}

#[test]
fn cli_duplicate_json_keys_rejected() {
    let (ok, _o, err) = run_bin(br#"{"op":"relate","op":"compose","input":{"a":[0,1],"b":[2,3]}}"#);
    assert!(
        !ok && err.contains("duplicate"),
        "dup envelope key: ok={ok} err={err}"
    );
    let (ok, _o, err) = run_bin(br#"{"op":"relate","input":{"a":[0,1],"a":[0,2],"b":[2,3]}}"#);
    assert!(
        !ok && err.contains("duplicate"),
        "dup nested key: ok={ok} err={err}"
    );
    let (ok, out, _e) = run_bin(br#"{"op":"relate","input":{"a":[0,1],"b":[2,3]}}"#);
    assert!(ok && out.contains("before"), "{out}");
}
