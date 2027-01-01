//! Wave146 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_episodes::{handle_op, manifest, mine_episodes, EpisodeConfig, Event};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-episodes"))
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
    let p = [
        "{\"op\":\"",
        op,
        "\",\"\\u006fp\":\"",
        op,
        "\",\"input\":",
        input,
        "}",
    ]
    .concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave146() {
    let v = handle_op("mine", &json!({"events":[[0,0],[1,1]],"type_names":["A","B"],"window_days":1,"min_support":1,"max_len":2})).unwrap();
    assert_eq!(v["episodes"].as_array().unwrap().len(), 3);
    assert_eq!(v["total_windows"], json!(1));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg(
        "mine",
        &json!({"events":[],"type_names":["A"],"bogus\u{e0100}":1}),
    );
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    for name in ["A\u{e0100}", "A\u{3164}\u{2800}", "A\u{034f}", "A\u{fe0f}"] {
        assert!(
            handle_op("mine", &json!({"events":[],"type_names":[name]})).is_err(),
            "{name:?}"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("mine", &json!({})), "type_names", "missing");
    has(
        &msg("mine", &json!({"type_names":null})),
        "type_names",
        "null",
    );
    has(
        &msg("mine", &json!({"type_names":"A"})),
        "type_names",
        "string",
    );
    has(
        &msg("mine", &json!({"type_names":["A",null]})),
        "type_names[1]",
        "null",
    );
    has(
        &msg("mine", &json!({"type_names":["A"]})),
        "events",
        "missing",
    );
    has(
        &msg("mine", &json!({"type_names":["A"],"events":null})),
        "events",
        "null",
    );
    has(
        &msg("mine", &json!({"type_names":["A"],"events":[[null,0]]})),
        "events[0][0]",
        "null",
    );
    has(
        &msg("mine", &json!({"type_names":["A"],"events":[[0,"x"]]})),
        "events[0][1]",
        "string",
    );
    has(
        &msg(
            "mine",
            &json!({"type_names":["A"],"events":[],"window_days":null}),
        ),
        "window_days",
        "null",
    );
    has(
        &msg(
            "mine",
            &json!({"type_names":["A"],"events":[],"min_support":"x"}),
        ),
        "min_support",
        "string",
    );
    has(
        &msg(
            "mine",
            &json!({"type_names":["A"],"events":[],"max_len":null}),
        ),
        "max_len",
        "null",
    );
}
#[test]
fn non_object_and_core_epoch_and_duplicate_types() {
    shape_named("mine");
    // epoch_secs beyond 2^53 was accepted (silent rounding for JSON consumers).
    let m = msg(
        "mine",
        &json!({"type_names":["A"],"events":[[9007199254740993u64,0]],"min_support":1}),
    );
    has(&m, "epoch_secs", "2^53");
    // Direct API: duplicate type names emitted duplicate-identity episodes.
    let ev = [Event {
        epoch_secs: 0,
        type_idx: 0,
        tz_unknown: false,
    }];
    let cfg = EpisodeConfig {
        window_days: 1,
        min_support: 1,
        max_len: 1,
    };
    let (eps, total) = mine_episodes(&ev, &["A".to_string(), "A".to_string()], &cfg);
    assert!(eps.is_empty() && total == 0, "{eps:?} {total}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "canonical unique type_names identity",
        "epoch_secs within 2^53",
        "type_idx in range",
        "event day span",
        "10000000 work cap",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("mine", "{\"events\":[],\"type_names\":[\"A\"]}");
    let (ok, _o, err) =
        run_bin(br#"{"op":"mine","input":{"events":[],"events":[],"type_names":["A"]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
