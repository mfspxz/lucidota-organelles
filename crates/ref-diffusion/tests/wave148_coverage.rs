//! Wave148 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_diffusion::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-diffusion"))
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

#[test]
fn valid_semantics_preserved_wave148() {
    let v = handle_op("schedule", &json!({"T":1})).unwrap();
    assert_eq!(v["alpha_bars"], json!([1.0, 1e-9]));
    let v = handle_op("weighting", &json!({"t":1,"alpha_bars":[1.0,0.5,0.0]})).unwrap();
    assert_eq!(v["lambda"], json!(1.0));
    let v = handle_op(
        "loss",
        &json!({"x0":[[0.0]],"eps_pred":[[1.0]],"t_seq":[1],
        "alpha_bars":[1.0,0.5],"epsilon":[[3.0]]}),
    )
    .unwrap();
    assert_eq!(v["loss"], json!(4.0));
    let v = handle_op(
        "sample_t",
        &json!({"N":5,"T":10,"clean_prefix":2,"draws":[3,4,5]}),
    )
    .unwrap();
    assert_eq!(v["t_seq"], json!([0, 0, 3, 4, 5]));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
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
    let m = msg("schedule", &json!({"T":1,"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    for bad in [
        "cosine\u{e0100}",
        "cosine\u{3164}\u{2800}",
        "cosine\u{034f}",
    ] {
        let m = msg("schedule", &json!({"T":1,"schedule":bad}));
        assert!(
            !m.contains('\u{e0100}') && !m.contains('\u{3164}') && !m.contains('\u{2800}'),
            "{m:?}"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("schedule", &json!({})), "T", "missing");
    has(&msg("schedule", &json!({"T":null})), "T", "null");
    has(&msg("schedule", &json!({"T":"x"})), "T", "string");
    has(
        &msg("schedule", &json!({"T":1,"schedule":null})),
        "schedule",
        "null",
    );
    has(
        &msg(
            "add_noise",
            &json!({"x0":[[1.0,null]],"t_seq":[0],"alpha_bars":[1.0],"epsilon":[[0.0,0.0]]}),
        ),
        "x0[0][1]",
        "null",
    );
    has(
        &msg(
            "add_noise",
            &json!({"x0":[[1.0]],"t_seq":["x"],"alpha_bars":[1.0],"epsilon":[[0.0]]}),
        ),
        "t_seq[0]",
        "string",
    );
    has(
        &msg("weighting", &json!({"t":0,"alpha_bars":[0.5,null]})),
        "alpha_bars[1]",
        "null",
    );
    has(
        &msg("weighting", &json!({"alpha_bars":[0.5]})),
        "t",
        "missing",
    );
    has(
        &msg(
            "loss",
            &json!({"x0":[[0.0]],"eps_pred":[[0.0]],"t_seq":[0],"alpha_bars":[0.5]}),
        ),
        "epsilon",
        "missing",
    );
    has(
        &msg(
            "sample_t",
            &json!({"N":2,"T":10,"clean_prefix":null,"draws":[1,2]}),
        ),
        "clean_prefix",
        "null",
    );
    has(
        &msg("sample_t", &json!({"N":2,"T":10,"draws":[1,null]})),
        "draws[1]",
        "null",
    );
}
#[test]
fn non_object_and_core_loss_underflow() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op("schedule", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
    }
    // Each diff^2 = 1e-326 underflows to 0, but 10000 of them sum to
    // a representable 1e-322 (lambda(0.5)=1).
    let width = 10_000;
    let v = handle_op(
        "loss",
        &json!({"x0":[vec![0.0; width]],"eps_pred":[vec![0.0; width]],
        "t_seq":[0],"alpha_bars":[0.5],"epsilon":[vec![1e-163; width]]}),
    )
    .unwrap();
    let loss = v["loss"].as_f64().unwrap();
    assert!(loss > 0.0 && (loss / 1e-322 - 1.0).abs() < 0.01, "{loss:e}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in [
        "schedule default cosine",
        "alpha_bars non-increasing in [0, 1]",
        "lambda clamped to [0.01, 100]",
        "integers within 2^53",
        "matrices capped at 100000 elements",
        "clean_prefix default 0",
        "draws in [0, T] with length N - clean_prefix",
    ] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p = "{\"op\":\"schedule\",\"\\u006fp\":\"schedule\",\"input\":{\"T\":1}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let (ok, _o, err) = run_bin(br#"{"op":"schedule","input":{"T":1,"T":2}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
