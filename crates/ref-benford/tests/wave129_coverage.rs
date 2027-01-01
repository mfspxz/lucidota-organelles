//! Wave129 coverage: guard + defect fixes (HOLD Jan1).
use ref_benford::{analyze, handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-benford"))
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
fn guard_exact_uniform_counts() {
    let o = analyze(&[10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0]).unwrap();
    assert_eq!(o["sample_size"], 9);
    assert_eq!(o["reliable"], false);
    assert_eq!(o["verdict"], "nonconformity");
    assert!((o["mad"].as_f64().unwrap() - 0.05971703510991756).abs() < 1e-12);
    assert!((o["chi_square"].as_f64().unwrap() - 3.6152846362096214).abs() < 1e-9);
    let total: u64 = o["digits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["count"].as_u64().unwrap())
        .sum();
    assert_eq!(total, 9);
}

#[test]
fn missing_mistyped_null_and_element_index_distinct() {
    let missing = handle_op("analyze", &json!({})).unwrap_err();
    let null = handle_op("analyze", &json!({"numbers": null})).unwrap_err();
    let mistyped = handle_op("analyze", &json!({"numbers": "123"})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    // Element errors must identify the offending index.
    let e = handle_op("analyze", &json!({"numbers": [10, 20, 0]})).unwrap_err();
    assert!(e.message.contains("numbers[2]"), "{}", e.message);
    let e = handle_op("analyze", &json!({"numbers": [10, "x"]})).unwrap_err();
    assert!(e.message.contains("numbers[1]"), "{}", e.message);
    let e = handle_op("analyze", &json!({"numbers": [10, null]})).unwrap_err();
    assert!(
        e.message.contains("numbers[1]") && e.message.contains("null"),
        "{}",
        e.message
    );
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
        assert!(
            !e.message.contains(c),
            "echo leaked U+{:04X}: {}",
            c as u32,
            e.message
        );
    }
    assert!(
        e.message.contains('\u{2026}'),
        "truncation unmarked: {}",
        e.message
    );
    assert!(e.message.chars().count() <= 200);
}

#[test]
fn manifest_contracts_declare_read_only() {
    let m = manifest();
    assert_eq!(m.contracts.len(), 2);
    for c in &m.contracts {
        assert_eq!(
            c.mutation_class,
            Some(organelle_manifest::MutationClass::ReadOnly),
            "contract {} mutation_class undeclared",
            c.op
        );
    }
}

#[test]
fn schema_items_exclude_zero_like_handler() {
    let s = &manifest().contracts[0].input_schema;
    assert_eq!(s["properties"]["numbers"]["items"]["type"], "number");
    // Validator subset refuses "not", so the non-zero constraint is
    // declared as a description the handler enforces.
    let desc = s["properties"]["numbers"]["items"]["description"]
        .as_str()
        .unwrap_or("");
    assert!(desc.contains("non-zero"), "schema silent on zero: {s}");
}

#[test]
fn cli_duplicate_json_keys_rejected() {
    let (ok, _o, err) = run_bin(br#"{"op":"expected","op":"analyze","input":{}}"#);
    assert!(
        !ok && err.contains("duplicate"),
        "dup envelope key: ok={ok} err={err}"
    );
    let (ok, _o, err) = run_bin(br#"{"op":"analyze","input":{"numbers":[10],"numbers":[20]}}"#);
    assert!(
        !ok && err.contains("duplicate"),
        "dup nested key: ok={ok} err={err}"
    );
    // Escaped spelling of the same key is still a duplicate.
    let (ok, _o, err) = run_bin(br#"{"op":"expected","o\u0070":"analyze","input":{}}"#);
    assert!(
        !ok && err.contains("duplicate"),
        "escaped dup key: ok={ok} err={err}"
    );
    let (ok, out, _e) = run_bin(br#"{"op":"expected","input":{}}"#);
    assert!(ok && out.contains("distribution"), "{out}");
}
