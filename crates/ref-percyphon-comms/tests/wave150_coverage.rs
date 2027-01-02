//! Wave150 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_percyphon_comms::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-percyphon-comms"))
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
fn msg(op: &str, v: &serde_json::Value) -> String {
    handle_op(op, v).unwrap_err().message
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}
fn invisible_echo(good_op: &str, good: serde_json::Value) {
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
    assert!(e.message.contains("unknown op"), "{}", e.message);
    let mut v = good.clone();
    v.as_object_mut()
        .unwrap()
        .insert("bogus\u{e0100}".into(), json!(1));
    let m = msg(good_op, &v);
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}
fn non_object(op: &str) {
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
fn manifest_check(needles: &[&str]) {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in needles {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
fn dup_check(valid: &str, dup_input: &str) {
    let p = [
        "{\"op\":\"",
        valid,
        "\",\"\\u006fp\":\"",
        valid,
        "\",\"input\":{}}",
    ]
    .concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let (ok, _o, err) = run_bin(dup_input.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}

fn row() -> serde_json::Value {
    json!({"vuuid":"v1","name":"n1","persona":null,"alias":null,
        "ternary_state":"unknown","relevance_confidence_bps":100,
        "seed":7,"authority":"a1","slots":[]})
}
#[test]
fn valid_semantics_preserved_wave150() {
    let v = handle_op("classify", &json!({"text":"wireguard vpn"})).unwrap();
    assert_eq!(v["pattern_class"], json!("vpn"));
    assert_eq!(v["confidence_bps"], json!(50));
    let v = handle_op("batch", &json!({"texts":["hello"]})).unwrap();
    assert_eq!(v["results"][0]["pattern_class"], json!("none"));
    let v = handle_op("enrich", &json!({"row":row(),"text":"hello"})).unwrap();
    assert_eq!(v["slot_count"], json!(0));
    assert_eq!(v["enriched_text_snippet"], json!("hello"));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("classify", json!({"text":"hello"}));
    for bad in ["a\u{e0100}b", "a\u{3164}b", "a\u{2800}b"] {
        let mut r = row();
        r["name"] = json!(bad);
        assert!(
            handle_op("enrich", &json!({"row":r,"text":"hello"})).is_err(),
            "{bad:?} accepted"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("classify", &json!({})), "text", "missing");
    has(&msg("classify", &json!({"text":null})), "text", "null");
    has(&msg("classify", &json!({"text":1})), "text", "number");
    has(&msg("batch", &json!({})), "texts", "missing");
    has(&msg("batch", &json!({"texts":null})), "texts", "null");
    has(
        &msg("batch", &json!({"texts":["x",null]})),
        "texts[1]",
        "null",
    );
    has(&msg("enrich", &json!({"text":"x"})), "row", "missing");
    has(
        &msg("enrich", &json!({"row":null,"text":"x"})),
        "row",
        "null",
    );
    let mut r = row();
    r.as_object_mut().unwrap().remove("name");
    has(
        &msg("enrich", &json!({"row":r,"text":"x"})),
        "row.name",
        "missing",
    );
    let mut r = row();
    r["name"] = json!(null);
    has(
        &msg("enrich", &json!({"row":r,"text":"x"})),
        "row.name",
        "null",
    );
    let mut r = row();
    r.as_object_mut().unwrap().remove("persona");
    has(
        &msg("enrich", &json!({"row":r,"text":"x"})),
        "row.persona",
        "missing",
    );
    let mut r = row();
    r["relevance_confidence_bps"] = json!(null);
    has(
        &msg("enrich", &json!({"row":r,"text":"x"})),
        "relevance_confidence_bps",
        "null",
    );
    let mut r = row();
    r["slots"] = json!(null);
    has(
        &msg("enrich", &json!({"row":r,"text":"x"})),
        "row.slots",
        "null",
    );
}
#[test]
fn non_object_and_core_invisible_evasion() {
    non_object("classify");
    // Extended invisibles split keywords and evaded the filter whole.
    let v = handle_op(
        "classify",
        &json!({"text":"v\u{e0100}pn wire\u{3164}guard"}),
    )
    .unwrap();
    assert_eq!(v["pattern_class"], json!("vpn"));
    assert!(v["signals"]
        .as_array()
        .unwrap()
        .contains(&json!("vpn_protocol")));
    let v = handle_op("classify", &json!({"text":"wire\u{200b}guard"})).unwrap();
    assert_eq!(v["pattern_class"], json!("vpn"));
    let v = handle_op("batch", &json!({"texts":["socks\u{2800}5 proxy"]})).unwrap();
    assert_eq!(v["results"][0]["pattern_class"], json!("proxy"));
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "text capped 1000000 chars; extended invisibles stripped before matching",
        "texts capped 100000 entries 1000000 chars total",
        "row identity fields non-blank unpadded <=4096 no invisible/control",
        "persona alias string or null",
        "relevance_confidence_bps integer in [0, 10000]",
        "slots capped 100000; snippet 200 grapheme clusters",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "classify",
        r#"{"op":"classify","input":{"text":"a","text":"b"}}"#,
    );
}
