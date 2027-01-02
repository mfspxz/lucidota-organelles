//! Wave150 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_vfe::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-vfe"))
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
fn valid_semantics_preserved_wave150() {
    assert_eq!(
        handle_op("kl", &json!({"mu_q":0,"sigma_q":1,"mu_p":0,"sigma_p":1})).unwrap()["kl"],
        json!(0.0)
    );
    let v = handle_op(
        "belief_update",
        &json!({"mu_q":0,"obs":2,"A":[[1]],"sigma_obs":1,"eta":0.1}),
    )
    .unwrap();
    assert!((v["mu_q_new"].as_f64().unwrap() - 0.2).abs() < 1e-12);
    assert_eq!(
        handle_op(
            "precision_weighted",
            &json!({"predictions":[[1,2],[0,0]],"obs_list":[[3,2],[1,-1]],
                "precisions":[2,0.5]})
        )
        .unwrap()["errors"],
        json!([[4.0, 0.0], [0.5, -0.5]])
    );
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("kl", json!({"mu_q":0,"sigma_q":1,"mu_p":0,"sigma_p":1}));
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("kl", &json!({})), "mu_q", "missing");
    has(
        &msg("kl", &json!({"mu_q":null,"sigma_q":1,"mu_p":0,"sigma_p":1})),
        "mu_q",
        "null",
    );
    has(
        &msg(
            "kl",
            &json!({"mu_q":[0,null],"sigma_q":1,"mu_p":0,"sigma_p":1}),
        ),
        "mu_q[1]",
        "null",
    );
    has(
        &msg("kl", &json!({"mu_q":0,"mu_p":0,"sigma_p":1})),
        "sigma_q",
        "missing",
    );
    has(
        &msg(
            "belief_update",
            &json!({"mu_q":0,"obs":2,"A":[[1]],"sigma_obs":1,"eta":null}),
        ),
        "eta",
        "null",
    );
    has(
        &msg("belief_update", &json!({"mu_q":0,"obs":2,"sigma_obs":1})),
        "A",
        "missing",
    );
    has(
        &msg(
            "belief_update",
            &json!({"mu_q":0,"obs":2,"A":[[null]],"sigma_obs":1}),
        ),
        "A[0][0]",
        "null",
    );
    has(
        &msg(
            "belief_update",
            &json!({"mu_q":0,"obs":2,"A":[[1]],"sigma_obs":null}),
        ),
        "sigma_obs",
        "null",
    );
    has(
        &msg(
            "precision_weighted",
            &json!({"predictions":[[1]],"obs_list":[[1]],"precisions":[null]}),
        ),
        "precisions[0]",
        "null",
    );
    has(
        &msg(
            "precision_weighted",
            &json!({"predictions":[[null]],"obs_list":[[1]],"precisions":[1]}),
        ),
        "predictions[0][0]",
        "null",
    );
}
#[test]
fn non_object_and_core_weighted_overflow() {
    non_object("kl");
    // weighted = (obs/sigma - pred/sigma)/sigma overflowed to inf
    // although A * weighted is finite (1e-308 * 1e400 = 1e92).
    let v = handle_op(
        "belief_update",
        &json!({"mu_q":[0],"obs":[1],"A":[[1e-308]],"sigma_obs":1e-200,"eta":1}),
    )
    .unwrap();
    let got = v["mu_q_new"].as_f64().unwrap();
    assert!((got / 1e92 - 1.0).abs() < 1e-12, "{got}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "mu_q sigma_q mu_p sigma_p number or array broadcast capped 100000",
        "sigma_q sigma_p > 0; integers within 2^53",
        "sigma_obs > 0",
        "A matrix capped 100000 elements shape obs x mu_q",
        "sigma_obs > 0 length 1 or obs; eta default 0.1",
        "eta_belief default 0.1 eta_action default 0.05",
        "obs_plus obs_minus length 1 or obs",
        "predictions obs_list equal shape non-empty rows capped 100000 elements",
        "precisions >= 0 equal length",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "kl",
        r#"{"op":"kl","input":{"mu_q":0,"mu_q":1,"sigma_q":1,"mu_p":0,"sigma_p":1}}"#,
    );
}
