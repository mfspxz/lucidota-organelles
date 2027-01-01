//! Wave129 coverage: guard + defect fixes (HOLD Jan1).
use ref_bounded_capture::{capture, handle_op, manifest, verify};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-bounded-capture"))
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
fn guard_loss_metadata_reconciles() {
    let text = "a".repeat(500) + "MIDDLE" + &"z".repeat(500);
    let o = capture(&text, 128).unwrap();
    let head = o["head_chars"].as_u64().unwrap();
    let tail = o["tail_chars"].as_u64().unwrap();
    let omitted = o["omitted_chars"].as_u64().unwrap();
    assert_eq!(head + tail + omitted, o["original_chars"].as_u64().unwrap());
    assert!(o["captured_chars"].as_u64().unwrap() <= 128);
    let cap = o["captured"].as_str().unwrap().to_string();
    assert_eq!(verify(&text, &cap, 128).unwrap()["valid"], true);
}

#[test]
fn missing_mistyped_null_distinct() {
    let missing = handle_op("capture", &json!({"max_chars": 64})).unwrap_err();
    let null = handle_op("capture", &json!({"text": null, "max_chars": 64})).unwrap_err();
    let mistyped = handle_op("capture", &json!({"text": 42, "max_chars": 64})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("number"), "{}", mistyped.message);
    let e = handle_op("capture", &json!({"text": "hi"})).unwrap_err();
    assert!(e.message.contains("missing"), "{}", e.message);
    let e = handle_op("capture", &json!({"text": "hi", "max_chars": "64"})).unwrap_err();
    assert!(e.message.contains("string"), "{}", e.message);
    let e = handle_op("verify", &json!({"text": "hi", "max_chars": 64})).unwrap_err();
    assert!(e.message.contains("missing"), "{}", e.message);
    let e = handle_op(
        "verify",
        &json!({"text": "hi", "max_chars": 64, "captured": null}),
    )
    .unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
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
fn grapheme_linker_prepend_and_indic_marks_not_split() {
    // Devanagari conjunct क + virama(U+094D) + ष, Arabic prepend
    // U+0600 + digit, and nukta U+093C: head/tail cuts must not land
    // inside these clusters at any bound.
    for unit in [
        "\u{0915}\u{094d}\u{0937}",
        "\u{0600}1",
        "\u{0915}\u{093c}",
        "\u{0915}\u{093e}",
    ] {
        let text = unit.repeat(300);
        let chars: Vec<char> = text.chars().collect();
        for max in 32..=260usize {
            let o = capture(&text, max).unwrap();
            let head = o["head_chars"].as_u64().unwrap() as usize;
            let tail = o["tail_chars"].as_u64().unwrap() as usize;
            if head > 0 && head < chars.len() {
                let (prev, next) = (chars[head - 1], chars[head]);
                assert!(
                    !matches!(prev, '\u{094d}' | '\u{0600}'),
                    "head split after U+{:04X} unit {unit:?} max {max}",
                    prev as u32
                );
                assert!(
                    !matches!(next, '\u{093c}' | '\u{093e}'),
                    "head split before mark U+{:04X} unit {unit:?} max {max}",
                    next as u32
                );
            }
            if tail > 0 && tail < chars.len() {
                let idx = chars.len() - tail;
                let (prev, next) = (chars[idx - 1], chars[idx]);
                assert!(
                    !matches!(prev, '\u{094d}' | '\u{0600}'),
                    "tail split after U+{:04X} unit {unit:?} max {max}",
                    prev as u32
                );
                assert!(
                    !matches!(next, '\u{093c}' | '\u{093e}'),
                    "tail split before mark U+{:04X} unit {unit:?} max {max}",
                    next as u32
                );
            }
        }
    }
}

#[test]
fn cli_duplicate_json_keys_rejected() {
    let (ok, _o, err) =
        run_bin(br#"{"op":"capture","op":"verify","input":{"text":"hi","max_chars":64}}"#);
    assert!(
        !ok && err.contains("duplicate"),
        "dup envelope key: ok={ok} err={err}"
    );
    let (ok, _o, err) =
        run_bin(br#"{"op":"capture","input":{"text":"hi","text":"yo","max_chars":64}}"#);
    assert!(
        !ok && err.contains("duplicate"),
        "dup nested key: ok={ok} err={err}"
    );
    let (ok, out, _e) = run_bin(br#"{"op":"capture","input":{"text":"hi","max_chars":64}}"#);
    assert!(ok && out.contains("captured"), "{out}");
}
