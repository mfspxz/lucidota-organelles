//! Wave145 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_percyphon::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-percyphon"))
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
fn shape_named(op: &str) {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op(op, &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
    }
}
fn manifest_readonly() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
}
fn msg(op: &str, v: &serde_json::Value) -> String {
    handle_op(op, v).unwrap_err().message
}
fn echo_masked() {
    let bad = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = handle_op(&bad, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{2800}'),
        "leaked {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
}
fn schema_needles(needles: &[&str]) {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in needles {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
fn cli_dup(op: &str, input: &str) {
    let p = format!("{{\"op\":\"{op}\",\"\\u006fp\":\"{op}\",\"input\":{input}}}");
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave145() {
    // Pinned wave7: 29 fixed slots (idx 1..=29) + fluid from idx 29.
    let o = handle_op(
        "scaffold",
        &json!({"villagers": ["a", "b"], "fluid_slots": 2}),
    )
    .unwrap();
    assert_eq!(o["slot_count"], json!(31));
    assert_eq!(o["fluid_slot_count"], json!(3));
    let o = handle_op("curator", &json!({"seeds": ["a", "b"], "top_k": 1})).unwrap();
    assert_eq!(o["ranked"].as_array().unwrap().len(), 1);
    let o = handle_op("expansion", &json!({"seed": "s", "n": 2})).unwrap();
    assert_eq!(o["expansion"], json!(["s:expand:0", "s:expand:1"]));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg("relevance", &json!({"seed": "a", "bogus\u{e0100}": 1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    assert!(handle_op(
        "scaffold",
        &json!({"villagers": ["a\u{e0100}"], "fluid_slots": 0})
    )
    .is_err());
    assert!(handle_op("curator", &json!({"seeds": ["a\u{3164}"]})).is_err());
    assert!(handle_op("relevance", &json!({"seed": "a\u{2800}"})).is_err());
    assert!(handle_op(
        "matrix_summary",
        &json!({"villagers": ["a"], "source": "S\u{e0100}"})
    )
    .is_err());
    assert!(handle_op("matrix_summary", &json!({"villagers": ["a\u{3164}"]})).is_err());
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("scaffold", &json!({})), "villagers", "missing");
    has(
        &msg("scaffold", &json!({"villagers": null})),
        "villagers",
        "null",
    );
    has(
        &msg("scaffold", &json!({"villagers": ["a", null]})),
        "villagers[1]",
        "null",
    );
    has(
        &msg("scaffold", &json!({"villagers": [], "fluid_slots": null})),
        "fluid_slots",
        "null",
    );
    has(
        &msg("curator", &json!({"seeds": ["a"], "top_k": "1"})),
        "top_k",
        "string",
    );
    has(&msg("expansion", &json!({})), "seed", "missing");
    has(&msg("expansion", &json!({"seed": null})), "seed", "null");
    has(
        &msg("expansion", &json!({"seed": "s", "n": true})),
        "n",
        "boolean",
    );
    has(
        &msg(
            "matrix_summary",
            &json!({"villagers": ["a"], "source": null}),
        ),
        "source",
        "null",
    );
}
#[test]
fn non_object_and_core_duplicate_identities() {
    shape_named("relevance");
    // Duplicate villager/seed identities inflated source_count and
    // ranked the same seed twice.
    assert!(handle_op(
        "scaffold",
        &json!({"villagers": ["a", "a"], "fluid_slots": 0})
    )
    .is_err());
    assert!(handle_op("curator", &json!({"seeds": ["a", "a"]})).is_err());
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "canonical unique villagers",
        "canonical unique seeds",
        "canonical seed identity",
        "canonical source identity",
        "10000000 expansion output cap",
        "integers within 2^53",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("relevance", "{\"seed\":\"a\"}");
    let (ok, _o, err) = run_bin(br#"{"op":"curator","input":{"seeds":["a"],"seeds":["b"]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
