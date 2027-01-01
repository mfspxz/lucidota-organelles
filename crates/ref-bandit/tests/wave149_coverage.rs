//! Wave149 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_bandit::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-bandit"))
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

#[test]
fn valid_semantics_preserved_wave149() {
    let v = handle_op("update", &json!({"updates":[{"action_id":"a","reward":2}]})).unwrap();
    assert_eq!(v["policy"]["a"], json!([2.0, 1.0]));
    let v = handle_op("select", &json!({"actions":["only"]})).unwrap();
    assert_eq!(v["action_id"], json!("only"));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("select", json!({"actions":["a"]}));
    for bad in ["a\u{e0100}", "a\u{3164}\u{2800}", "a\u{034f}"] {
        assert!(
            handle_op("select", &json!({"actions":[bad]})).is_err(),
            "{bad:?} action accepted"
        );
        assert!(
            handle_op("select", &json!({"actions":["a"],"algorithm":bad})).is_err(),
            "{bad:?} algorithm accepted"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("update", &json!({})), "updates", "missing");
    has(&msg("update", &json!({"updates":null})), "updates", "null");
    has(
        &msg("update", &json!({"updates":[{"reward":1}]})),
        "action_id",
        "missing",
    );
    has(
        &msg(
            "update",
            &json!({"updates":[{"action_id":"a","reward":null}]}),
        ),
        "reward",
        "null",
    );
    has(&msg("select", &json!({})), "actions", "missing");
    has(
        &msg("select", &json!({"actions":["a",null]})),
        "actions[1]",
        "null",
    );
    has(
        &msg("select", &json!({"actions":["a"],"epsilon":null})),
        "epsilon",
        "null",
    );
    has(
        &msg("select", &json!({"actions":["a"],"seed":"x"})),
        "seed",
        "string",
    );
    has(
        &msg("select", &json!({"actions":["a"],"context":null})),
        "context",
        "null",
    );
    has(
        &msg("select", &json!({"actions":["a"],"policy":{"a":[null,1]}})),
        "policy",
        "null",
    );
}
#[test]
fn non_object_and_core_exploration_cap_ordering() {
    non_object("select");
    // Context norm 316*1e308: both explorations cap to MAX, so capped
    // scores pick b; true scores (a 2.07e309, b 3.16e308) pick a.
    let context: serde_json::Map<String, serde_json::Value> = (0..100000)
        .map(|i| (format!("k{i}"), json!(1e308)))
        .collect();
    let v = handle_op(
        "select",
        &json!({"actions":["a","b"],
        "policy":{"a":[-1.7e308,1],"b":[0,99]},"context":context}),
    )
    .unwrap();
    assert_eq!(v["action_id"], json!("a"), "{v}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "updates capped 100000; policy n in [0, 1000000000]",
        "actions unique non-blank capped 100000",
        "algorithm default linucb; epsilon default 0.1 in [0, 1]; seed default 7 integer",
        "context values finite; integers within 2^53",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "select",
        r#"{"op":"select","input":{"actions":["a"],"actions":["b"]}}"#,
    );
}
