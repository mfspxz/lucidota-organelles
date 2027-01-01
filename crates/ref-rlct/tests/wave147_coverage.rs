//! Wave147 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_rlct::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-rlct"))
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
fn valid_semantics_preserved_wave147() {
    let v = handle_op(
        "bic",
        &json!({"log_likelihood":0,"n_params":0,"n_samples":10}),
    )
    .unwrap();
    assert_eq!(v["bic"], json!(0.0));
    let v = handle_op("waic", &json!({"log_likelihoods":[[0,-2],[-1,-1]]})).unwrap();
    assert!(
        (v["waic"].as_f64().unwrap() - 5.132438339033945).abs() < 1e-9,
        "{v}"
    );
    let v = handle_op("free_energy", &json!({"n":10,"L0":1,"lambda_rlct":1})).unwrap();
    assert!(
        (v["free_energy"].as_f64().unwrap() - (10.0 + 10f64.ln())).abs() < 1e-12,
        "{v}"
    );
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg(
        "bic",
        &json!({"log_likelihood":0,"n_params":0,"n_samples":1,"bogus\u{e0100}":1}),
    );
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    let m = msg("bic", &json!({"bogus\u{3164}\u{2800}":1}));
    assert!(!m.contains('\u{3164}') && !m.contains('\u{2800}'), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("bic", &json!({})), "log_likelihood", "missing");
    has(
        &msg("bic", &json!({"log_likelihood":null})),
        "log_likelihood",
        "null",
    );
    has(
        &msg("bic", &json!({"log_likelihood":"x"})),
        "log_likelihood",
        "string",
    );
    has(
        &msg(
            "bic",
            &json!({"log_likelihood":0,"n_params":null,"n_samples":1}),
        ),
        "n_params",
        "null",
    );
    has(
        &msg("waic", &json!({"log_likelihoods":[[0,null]]})),
        "log_likelihoods[0][1]",
        "null",
    );
    has(
        &msg(
            "estimate_rlct",
            &json!({"losses":[1,"x"],"n_values":[10,20]}),
        ),
        "losses[1]",
        "string",
    );
    has(
        &msg("estimate_rlct", &json!({"losses":[1,1],"n_values":null})),
        "n_values",
        "null",
    );
    has(
        &msg(
            "free_energy",
            &json!({"n":10,"L0":1,"lambda_rlct":1,"m":null}),
        ),
        "m",
        "null",
    );
    has(
        &msg(
            "free_energy",
            &json!({"n":10,"L0":1,"lambda_rlct":1,"m":"x"}),
        ),
        "m",
        "string",
    );
    has(
        &msg(
            "grokking_threshold",
            &json!({"lambda_memorize":0,"lambda_generalize":1,"n_train":null}),
        ),
        "n_train",
        "null",
    );
    has(
        &msg(
            "grokking_threshold",
            &json!({"lambda_memorize":0,"lambda_generalize":1,"n_train":2.5}),
        ),
        "n_train",
        "number",
    );
    has(
        &msg(
            "activation_patterns",
            &json!({"W_layers":[[[1,null]]],"x_samples":[[1,1]]}),
        ),
        "W_layers[0][0][1]",
        "null",
    );
    has(
        &msg(
            "activation_patterns",
            &json!({"W_layers":[[[1,1]]],"x_samples":[[1,null]]}),
        ),
        "x_samples[0][1]",
        "null",
    );
}
#[test]
fn non_object_and_core_cancelling_waic_and_activation() {
    shape_named("bic");
    // WAIC row terms [1e16, 1, -1e16] plain sum lost the 1: waic -2, not 0.
    let v = handle_op("waic", &json!({"log_likelihoods":[[1e16],[1],[-1e16]]})).unwrap();
    assert!((v["waic"].as_f64().unwrap() + 2.0).abs() < 1e-12, "{v}");
    // Pre-activation terms [1, 1e16, -1e16] plain dot gave 0 (pattern 0)
    // for both signs instead of +1/-1 (two patterns).
    let v = handle_op(
        "activation_patterns",
        &json!({"W_layers":[[[1,1e16,-1e16]]],
        "x_samples":[[1,1,1],[-1,-1,-1]]}),
    )
    .unwrap();
    assert_eq!(v["count"], json!(2), "{v}");
    // m beyond 2^53 silently rounded through (m-1) as f64.
    let m = msg(
        "free_energy",
        &json!({"n":10,"L0":1,"lambda_rlct":1,"m":9007199254740993i64}),
    );
    has(&m, "m", "2^53");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "losses > 0 exclusive",
        "n_values > e exclusive",
        "n > 1 exclusive",
        "lambda_generalize > lambda_memorize",
        "m default 1",
        "integers within 2^53",
        "10000000 work cap",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup(
        "bic",
        "{\"log_likelihood\":0,\"n_params\":0,\"n_samples\":1}",
    );
    let (ok, _o, err) = run_bin(br#"{"op":"bic","input":{"log_likelihood":0,"log_likelihood":1,"n_params":0,"n_samples":1}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
