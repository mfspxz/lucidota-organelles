//! Wave149 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_xgboost::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-xgboost"))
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
        handle_op("sigmoid", &json!({"margin":0})).unwrap()["p"],
        json!(0.5)
    );
    assert_eq!(
        handle_op(
            "leaf_weight",
            &json!({"gradient_sum":2,"hessian_sum":1,"reg_lambda":1})
        )
        .unwrap()["weight"],
        json!(-1.0)
    );
    let v = handle_op(
        "config_kwargs",
        &json!({"num_class":2,"config":{"tree_method":"approx"}}),
    )
    .unwrap();
    assert_eq!(v["kwargs"]["tree_method"], json!("approx"));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("sigmoid", json!({"margin":0}));
    for bad in [
        "mlogloss\u{e0100}",
        "mlogloss\u{3164}\u{2800}",
        "hist\u{034f}",
    ] {
        assert!(
            handle_op(
                "config_kwargs",
                &json!({"num_class":2,"config":{"eval_metric":bad}})
            )
            .is_err(),
            "{bad:?} accepted"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("sigmoid", &json!({})), "margin", "missing");
    has(&msg("sigmoid", &json!({"margin":null})), "margin", "null");
    has(&msg("sigmoid", &json!({"margin":"x"})), "margin", "string");
    has(
        &msg("sigmoid", &json!({"margin":[0,null]})),
        "margin[1]",
        "null",
    );
    has(
        &msg("grad_hess", &json!({"margin":[0]})),
        "y_true",
        "missing",
    );
    has(
        &msg("grad_hess", &json!({"y_true":[null],"margin":[0]})),
        "y_true[0]",
        "null",
    );
    has(
        &msg(
            "leaf_weight",
            &json!({"gradient_sum":1,"hessian_sum":1,"reg_lambda":null}),
        ),
        "reg_lambda",
        "null",
    );
    has(&msg("config_kwargs", &json!({})), "num_class", "missing");
    has(
        &msg("config_kwargs", &json!({"num_class":2,"config":null})),
        "config",
        "null",
    );
    has(
        &msg(
            "config_kwargs",
            &json!({"num_class":2,"config":{"n_estimators":null}}),
        ),
        "n_estimators",
        "null",
    );
}
#[test]
fn non_object_and_core_tree_method_allowlist() {
    non_object("sigmoid");
    // Objective was allowlisted wave108; tree_method was any string echoed.
    for bad in ["bogus", "gpu_hist_v9", "HIST"] {
        assert!(
            handle_op(
                "config_kwargs",
                &json!({"num_class":2,"config":{"tree_method":bad}})
            )
            .is_err(),
            "{bad} accepted"
        );
    }
    for good in ["auto", "exact", "approx", "hist"] {
        let v = handle_op(
            "config_kwargs",
            &json!({"num_class":2,"config":{"tree_method":good}}),
        )
        .unwrap();
        assert_eq!(v["kwargs"]["tree_method"], json!(good));
    }
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "margin number or array capped 100000; integers within 2^53",
        "y_true in [0, 1] equal length capped 100000",
        "hessian_sum reg_lambda >= 0 positive sum; reg_lambda default 1",
        "gamma default 0; denominators positive",
        "num_class in [2, 100000]; learning_rate in (0, 1] exclusive lower",
        "tree_method one of auto exact approx hist",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "sigmoid",
        r#"{"op":"sigmoid","input":{"margin":0,"margin":1}}"#,
    );
}
