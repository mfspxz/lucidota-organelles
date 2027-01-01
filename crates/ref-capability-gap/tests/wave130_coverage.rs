//! Wave130 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_capability_gap::{handle_op, manifest, normalize_id, set_hash};
use serde_json::json;
use std::collections::BTreeSet;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-capability-gap"))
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
fn valid_gap_frequency_preserved_wave130() {
    let o = handle_op(
        "gap",
        &json!({"required":["Alpha One","beta","alpha-one"],"available":["alpha-one","gamma"]}),
    )
    .unwrap();
    assert_eq!(o["missing"], json!(["beta"]));
    assert_eq!(o["surplus"], json!(["gamma"]));
    assert_eq!(o["counts"]["duplicates_dropped"], 1);
    assert_eq!(o["coverage"], 0.5);
    let f = handle_op("frequency", &json!({"items":["b","A","b"]})).unwrap();
    assert_eq!(f["counts"][0], json!({"id":"b","count":2}));
}

#[test]
fn extended_invisibles_masked_in_echo_and_rejected_in_ids() {
    // Variation-selector supplement / Hangul filler / tag chars leaked
    // through error echoes and minted distinct ids; truncation unmarked.
    let op = format!("x\u{e0100}\u{3164}\u{e0001}{}", "y".repeat(100));
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{e0001}'),
        "invisible leaked: {:?}",
        e.message
    );
    assert!(
        e.message.contains('\u{2026}'),
        "no truncation marker: {}",
        e.message
    );
    for raw in ["a\u{3164}b", "a\u{2065}b", "a\u{e0001}b"] {
        assert!(normalize_id(raw).is_err(), "invisible accepted: {raw:?}");
    }
    // Dash lookalikes are separators, not distinct id characters.
    assert_eq!(normalize_id("a\u{2010}b").unwrap(), "a-b");
    assert_eq!(normalize_id("a\u{2212}b").unwrap(), "a-b");
    assert_eq!(normalize_id("a\u{ff0d}b").unwrap(), "a-b");
}

#[test]
fn missing_null_mistyped_and_element_errors_distinct() {
    let missing = handle_op("gap", &json!({"available":[]})).unwrap_err();
    let null = handle_op("gap", &json!({"required":null,"available":[]})).unwrap_err();
    let mistyped = handle_op("gap", &json!({"required":"a","available":[]})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(
        mistyped.message.contains("array") && mistyped.message.contains("string"),
        "{}",
        mistyped.message
    );
    let e = handle_op("gap", &json!({"required":["a",null],"available":[]})).unwrap_err();
    assert!(
        e.message.contains("[1]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("frequency", &json!({"items":[42]})).unwrap_err();
    assert!(
        e.message.contains("[0]") && e.message.contains("number"),
        "{}",
        e.message
    );
}

#[test]
fn manifest_mutation_class_and_schema_current() {
    let m = manifest();
    for c in &m.contracts {
        assert_eq!(
            format!("{:?}", c.mutation_class),
            "Some(ReadOnly)",
            "contract {} mutation_class undeclared",
            c.op
        );
    }
    let items = &m.contracts[0].input_schema["properties"]["required"]["items"];
    let desc = items["description"].as_str().unwrap_or("");
    assert!(desc.contains("256"), "normalized bound undeclared: {items}");
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/capability-gap.v1.json"
    );
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
}

#[test]
fn cli_duplicate_json_keys_rejected() {
    for input in [
        &br#"{"op":"gap","op":"frequency","input":{"items":[]}}"#[..],
        &br#"{"op":"gap","input":{"required":[],"required":["a"],"available":[]}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup keys accepted: {err}");
    }
    // Escaped spelling of the same key is still a duplicate.
    let (ok, _o, err) =
        run_bin(br#"{"op":"gap","input":{"required":[],"\u0072equired":["a"],"available":[]}}"#);
    assert!(
        !ok && err.contains("duplicate"),
        "escaped dup accepted: {err}"
    );
    let (ok, out, _e) = run_bin(br#"{"op":"gap","input":{"required":["a"],"available":[]}}"#);
    assert!(ok && out.contains("missing"), "{out}");
}

#[test]
fn raw_id_cap_counts_chars_not_bytes() {
    // Schema maxLength counts chars; the handler counted bytes, so a
    // schema-valid id of multibyte separators was rejected raw.
    let raw = format!("a{}b", "\u{a0}".repeat(10_000));
    assert!(raw.len() > 16_384 && raw.chars().count() <= 16_384);
    assert_eq!(normalize_id(&raw).unwrap(), "a-b");
    // The char cap itself still binds.
    let raw = format!("a{}b", "\u{a0}".repeat(16_384));
    assert!(normalize_id(&raw).is_err());
    assert_eq!(
        set_hash(&BTreeSet::new()),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}
