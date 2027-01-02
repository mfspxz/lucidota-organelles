//! Wave152 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_dendritic::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-dendritic"))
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

fn valid() -> serde_json::Value {
    json!({"V":-65.0,"m":0.05,"h":0.6,"n":0.32})
}
#[test]
fn valid_semantics_preserved_wave152() {
    let v = handle_op("currents", &valid()).unwrap();
    assert!((v["I_Na"].as_f64().unwrap() + 1.035).abs() < 1e-12);
    assert_eq!(
        handle_op("build_linear", &json!({"n_compartments":2})).unwrap()["adj"]["0"],
        json!([[1, 0.1]])
    );
    assert_eq!(
        handle_op("simulate", &json!({"node_order":["a"],"dt":0.025,"T":0.05})).unwrap()["n_steps"],
        json!(2)
    );
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("currents", valid());
    for bad in ["a\u{e0100}", "a\u{3164}", "a\u{2800}"] {
        assert!(
            handle_op("simulate", &json!({"node_order":[bad],"T":0.0})).is_err(),
            "{bad:?} node accepted"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("currents", &json!({})), "V", "missing");
    let mut v = valid();
    v["V"] = json!(null);
    has(&msg("currents", &v), "V", "null");
    let mut v = valid();
    v.as_object_mut().unwrap().remove("m");
    has(&msg("currents", &v), "m", "missing");
    let mut v = valid();
    v["h"] = json!(null);
    has(&msg("currents", &v), "h", "null");
    let mut v = valid();
    v["g_Na"] = json!(null);
    has(&msg("currents", &v), "g_Na", "null");
    let mut v = valid();
    v["E_L"] = json!(null);
    has(&msg("currents", &v), "E_L", "null");
    has(&msg("gates", &json!({})), "V", "missing");
    has(
        &msg("step", &json!({"V":-65.0,"adj_V":[],"I_syn":0.0})),
        "gating",
        "missing",
    );
    has(
        &msg(
            "step",
            &json!({"V":-65.0,"gating":null,"adj_V":[],"I_syn":0.0}),
        ),
        "gating",
        "null",
    );
    has(
        &msg(
            "step",
            &json!({"V":-65.0,"gating":{"m":0.0,"h":0.0,"n":0.0},"I_syn":0.0}),
        ),
        "adj_V",
        "missing",
    );
    has(
        &msg(
            "step",
            &json!({"V":-65.0,"gating":{"m":0.0,"h":0.0,"n":0.0},
        "adj_V":[[null,0.1]],"I_syn":0.0}),
        ),
        "adj_V[0][0]",
        "null",
    );
    has(
        &msg(
            "step",
            &json!({"V":-65.0,"gating":{"m":0.0,"h":0.0,"n":0.0},
        "adj_V":[],"I_syn":null}),
        ),
        "I_syn",
        "null",
    );
    has(&msg("simulate", &json!({})), "node_order", "missing");
    has(
        &msg("simulate", &json!({"node_order":null})),
        "node_order",
        "null",
    );
    has(
        &msg("simulate", &json!({"node_order":[null]})),
        "node_order[0]",
        "null",
    );
    has(
        &msg("simulate", &json!({"node_order":["a"],"dt":null})),
        "dt",
        "null",
    );
    has(
        &msg("simulate", &json!({"node_order":["a"],"adj":null})),
        "adj",
        "null",
    );
    has(
        &msg("build_linear", &json!({})),
        "n_compartments",
        "missing",
    );
    has(
        &msg("build_linear", &json!({"n_compartments":null})),
        "n_compartments",
        "null",
    );
    has(
        &msg("build_linear", &json!({"n_compartments":2,"g_axial":null})),
        "g_axial",
        "null",
    );
}
#[test]
fn non_object_and_core_t_not_multiple_of_dt() {
    non_object("currents");
    // T/dt truncated silently: trace ended before T (or never moved).
    has(
        &msg("simulate", &json!({"node_order":["a"],"dt":0.025,"T":0.04})),
        "T",
        "multiple",
    );
    has(
        &msg("simulate", &json!({"node_order":["a"],"dt":0.025,"T":0.01})),
        "T",
        "multiple",
    );
    assert!(handle_op("simulate", &json!({"node_order":["a"],"dt":0.1,"T":0.3})).is_ok());
    assert!(handle_op("simulate", &json!({"node_order":["a"],"T":0.0})).is_ok());
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "m/h/n in [0, 1]",
        "node_order names non-blank unpadded <=4096 no invisible/control",
        "T integer multiple of dt",
        "n_compartments integer in [0, 100000]",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check("gates", r#"{"op":"gates","input":{"V":-65,"V":-65}}"#);
}
