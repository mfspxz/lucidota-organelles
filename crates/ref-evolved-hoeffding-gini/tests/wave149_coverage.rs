//! Wave149 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_evolved_hoeffding_gini::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-evolved-hoeffding-gini"))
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
    assert_eq!(
        handle_op("impurity", &json!({"counts":[1,1]})).unwrap()["impurity"],
        json!(0.5)
    );
    assert_eq!(
        handle_op("gain", &json!({"parent":[2,2],"left":[2,0],"right":[0,2]})).unwrap()["gain"],
        json!(0.5)
    );
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("impurity", json!({"counts":[1,1]}));
    for bad in ["a\u{e0100}", "a\u{3164}\u{2800}", "a\u{034f}"] {
        let mut splits = serde_json::Map::new();
        splits.insert(bad.into(), json!([[1, 0], [0, 1]]));
        assert!(
            handle_op("gains", &json!({"parent":[1,1],"splits":splits})).is_err(),
            "{bad:?} attr accepted"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("bound", &json!({"delta":0.1,"n":10})), "r", "missing");
    has(
        &msg("bound", &json!({"r":null,"delta":0.1,"n":10})),
        "r",
        "null",
    );
    has(
        &msg("bound", &json!({"r":1,"delta":0.1,"n":"x"})),
        "n",
        "string",
    );
    has(
        &msg("impurity", &json!({"counts":[1,null]})),
        "counts[1]",
        "null",
    );
    has(
        &msg("gain", &json!({"parent":[1,1],"left":[1,0]})),
        "right",
        "missing",
    );
    has(
        &msg("gains", &json!({"parent":[1,1],"splits":null})),
        "splits",
        "null",
    );
    has(
        &msg("hybrid", &json!({"parent":[1,1],"splits":{},"delta":null})),
        "delta",
        "null",
    );
    has(
        &msg(
            "score",
            &json!({"parent":[1,1],"left":[1,0],"right":[0,1],"n_samples":null}),
        ),
        "n_samples",
        "null",
    );
}
#[test]
fn non_object_and_core_hybrid_best_disclosed() {
    non_object("impurity");
    // Wait decision hid which attribute was best and by how much.
    let v = handle_op(
        "hybrid",
        &json!({"parent":[50,50],
        "splits":{"a":[[50,0],[0,50]],"b":[[25,25],[25,25]]},
        "delta":1e-7,"n_samples":1,"tie_threshold":0.0}),
    )
    .unwrap();
    assert_eq!(v["best_attr"], json!("a"), "{v}");
    assert!(
        (v["best_gain"].as_f64().unwrap() - 0.5).abs() < 1e-12,
        "{v}"
    );
    assert_eq!(v["second_best_gain"], json!(0.0), "{v}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "r > 0 exclusive; delta in (0, 1) exclusive; n >= 1",
        "gains and tie in [0, 1] best >= second; tie_threshold default 0.05",
        "values non-negative capped 100000; integers within 2^53",
        "counts non-negative positive total; left + right partitions parent",
        "delta default 1e-7; n_samples default 1; parent at least 2 classes for hybrid score",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "impurity",
        r#"{"op":"impurity","input":{"counts":[1,1],"counts":[2,2]}}"#,
    );
}
