//! Wave149 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_ssim_vfe::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-ssim-vfe"))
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
        handle_op("ssim", &json!({"x":[0,10],"y":[0,10]})).unwrap()["ssim"],
        json!(1.0)
    );
    assert_eq!(
        handle_op(
            "kl",
            &json!({"mu_q":[0],"sigma_q":[1],"mu_p":[0],"sigma_p":[1]})
        )
        .unwrap()["kl"],
        json!(0.0)
    );
    // Pinned: huge identical samples stay rejected (not silently 1.0).
    assert!(handle_op("ssim", &json!({"x":[1e308,1e308],"y":[1e308,1e308]})).is_err());
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("ssim", json!({"x":[1],"y":[1]}));
    for bad in ["k\u{e0100}", "k\u{3164}\u{2800}", "k\u{034f}"] {
        let mut route = serde_json::Map::new();
        route.insert(bad.into(), json!(1));
        route.insert("text".into(), json!("hi"));
        assert!(
            handle_op("hybrid", &json!({"packet":{"text":"hi"},"route":route})).is_err(),
            "{bad:?} route key accepted"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("ssim", &json!({"y":[1]})), "x", "missing");
    has(&msg("ssim", &json!({"x":null,"y":[1]})), "x", "null");
    has(&msg("ssim", &json!({"x":1,"y":[1]})), "x", "number");
    has(
        &msg("ssim", &json!({"x":[1,null],"y":[1,2]})),
        "x[1]",
        "null",
    );
    has(
        &msg("ssim", &json!({"x":[1],"y":[1],"k1":null})),
        "k1",
        "null",
    );
    has(
        &msg("kl", &json!({"mu_q":[0],"sigma_q":[1],"mu_p":[0]})),
        "sigma_p",
        "missing",
    );
    has(
        &msg(
            "belief_update",
            &json!({"mu_q":[0],"obs":[0],"A":[[null]],"sigma_obs":[1]}),
        ),
        "A[0][0]",
        "null",
    );
    has(
        &msg("hybrid", &json!({"packet":null,"route":{}})),
        "packet",
        "null",
    );
    has(&msg("hybrid", &json!({"route":{}})), "packet", "missing");
    has(
        &msg(
            "refine",
            &json!({"packet":{"text":"hi"},"route":{"text":"hi"},"eta":"x"}),
        ),
        "eta",
        "string",
    );
}
#[test]
fn non_object_and_core_ssim_tiny_underflow() {
    non_object("ssim");
    // Scale-invariant: tiny identical samples are SSIM 1, not 0/0.
    let v = handle_op(
        "ssim",
        &json!({"x":[1e-200,2e-200],"y":[1e-200,2e-200],"dynamic_range":1e-200}),
    )
    .unwrap();
    assert!((v["ssim"].as_f64().unwrap() - 1.0).abs() < 1e-12, "{v}");
    let tiny = handle_op(
        "ssim",
        &json!({"x":[1e-200,2e-200],"y":[2e-200,1e-200],"dynamic_range":255e-200}),
    )
    .unwrap()["ssim"]
        .as_f64()
        .unwrap();
    let big = handle_op("ssim", &json!({"x":[1,2],"y":[2,1],"dynamic_range":255})).unwrap()["ssim"]
        .as_f64()
        .unwrap();
    assert!((tiny - big).abs() < 1e-12, "tiny {tiny} big {big}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "x and y equal length non-empty capped 100000",
        "dynamic_range > 0 exclusive; k1 k2 >= 0; defaults 255 0.01 0.03",
        "sigma strictly positive",
        "eta default 0.1",
        "eta default 0.05",
        "packet and route objects; text capped 1000000 chars",
        "integers within 2^53",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check("ssim", r#"{"op":"ssim","input":{"x":[1],"x":[2],"y":[1]}}"#);
}
