//! Wave153 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_tropical_belief::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-tropical-belief"))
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
    json!({"A":[[1.0]],"B":[[2.0]],"coeffs":[0.0,1.0],"x":[2.0]})
}
#[test]
fn valid_semantics_preserved_wave153() {
    let v = handle_op("t_ops", &valid()).unwrap();
    assert_eq!(v["t_add"], json!([2.0]));
    assert_eq!(v["t_mul"], json!([3.0]));
    assert_eq!(v["t_matmul"], json!([[3.0]]));
    assert_eq!(v["t_polyval"], json!([3.0]));
    let v = handle_op(
        "bayes",
        &json!({"prior":[0.5],"likelihood":[1.0],
        "false_positive":0.0,"log_vals":[0.0]}),
    )
    .unwrap();
    assert_eq!(v["posterior"], json!([1.0]));
    let v = handle_op(
        "tree_metrics",
        &json!({"nodes":{"a":[0,0],"b":[3,4]},
        "edges":[["a","b"]],"root":"a"}),
    )
    .unwrap();
    assert_eq!(v["dist"]["b"], json!(5.0));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("t_ops", valid());
    has(
        &msg(
            "tree_metrics",
            &json!({"nodes":{"a\u{e0100}":[0,0]},"edges":[],"root":"a\u{e0100}"}),
        ),
        "node",
        "invisible",
    );
    has(
        &msg(
            "tree_metrics",
            &json!({"nodes":{"a":[0,0]},"edges":[],"root":"a\u{3164}"}),
        ),
        "node",
        "invisible",
    );
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("t_ops", &json!({})), "A", "missing");
    has(
        &msg(
            "t_ops",
            &json!({"A":null,"B":[[1.0]],"coeffs":[0.0],"x":[1.0]}),
        ),
        "A",
        "null",
    );
    has(
        &msg(
            "t_ops",
            &json!({"A":"x","B":[[1.0]],"coeffs":[0.0],"x":[1.0]}),
        ),
        "A",
        "string",
    );
    has(
        &msg("t_ops", &json!({"A":[[null]],"B":[[1.0]],"coeffs":[0.0]})),
        "x",
        "missing",
    );
    has(
        &msg(
            "t_ops",
            &json!({"A":[[1.0]],"B":[[1.0]],"coeffs":null,"x":[1.0]}),
        ),
        "coeffs",
        "null",
    );
    has(
        &msg(
            "t_ops",
            &json!({"A":[[1.0]],"B":[[1.0]],"coeffs":[0.0],"x":["a"]}),
        ),
        "x[0]",
        "string",
    );
    has(
        &msg(
            "bayes",
            &json!({"likelihood":[1.0],"false_positive":0.0,"log_vals":[0.0]}),
        ),
        "prior",
        "missing",
    );
    has(
        &msg(
            "bayes",
            &json!({"prior":null,"likelihood":[1.0],"false_positive":0.0,"log_vals":[0.0]}),
        ),
        "prior",
        "null",
    );
    has(
        &msg(
            "bayes",
            &json!({"prior":[null],"likelihood":[1.0],"false_positive":0.0,"log_vals":[0.0]}),
        ),
        "prior[0]",
        "null",
    );
    has(
        &msg(
            "bayes",
            &json!({"prior":[0.5],"likelihood":[1.0],"log_vals":[0.0]}),
        ),
        "false_positive",
        "missing",
    );
    has(
        &msg(
            "bayes",
            &json!({"prior":[0.5],"likelihood":[1.0],"false_positive":null,"log_vals":[0.0]}),
        ),
        "false_positive",
        "null",
    );
    has(
        &msg(
            "bayes",
            &json!({"prior":[0.5],"likelihood":[1.0],"false_positive":0.0,"log_vals":null}),
        ),
        "log_vals",
        "null",
    );
    has(
        &msg("tree_metrics", &json!({"edges":[],"root":"a"})),
        "nodes",
        "missing",
    );
    has(
        &msg("tree_metrics", &json!({"nodes":null,"edges":[],"root":"a"})),
        "nodes",
        "null",
    );
    has(
        &msg("tree_metrics", &json!({"nodes":{"a":[0,0]},"root":"a"})),
        "edges",
        "missing",
    );
    has(
        &msg(
            "tree_metrics",
            &json!({"nodes":{"a":[0,0]},"edges":null,"root":"a"}),
        ),
        "edges",
        "null",
    );
    has(
        &msg("tree_metrics", &json!({"nodes":{"a":[0,0]},"edges":[]})),
        "root",
        "missing",
    );
    has(
        &msg(
            "tree_metrics",
            &json!({"nodes":{"a":[0,0]},"edges":[],"root":null}),
        ),
        "root",
        "null",
    );
    has(
        &msg(
            "tropical_bayes_log",
            &json!({"prior_log":[0.0],"likelihood_log":[0.0]}),
        ),
        "false_pos_log",
        "missing",
    );
    has(
        &msg(
            "propagation",
            &json!({"nodes":{"a":[0,0]},"edges":[],"root":"a"}),
        ),
        "init_log_belief",
        "missing",
    );
    has(
        &msg(
            "propagation",
            &json!({"nodes":{"a":[0,0]},"edges":[],"root":"a","init_log_belief":null}),
        ),
        "init_log_belief",
        "null",
    );
}
#[test]
fn non_object_and_core_polyval_at_neg_inf() {
    non_object("t_ops");
    // 0 * -inf = NaN: constant term silently became an overflow error.
    let v = handle_op(
        "t_ops",
        &json!({"A":[[1.0]],"B":[[2.0]],"coeffs":[5.0],"x":[null]}),
    )
    .unwrap();
    assert_eq!(v["t_polyval"], json!([5.0]));
    let v = handle_op(
        "t_ops",
        &json!({"A":[[1.0]],"B":[[2.0]],"coeffs":[5.0,1.0],"x":[null]}),
    )
    .unwrap();
    assert_eq!(v["t_polyval"], json!([5.0]));
    let v = handle_op(
        "t_ops",
        &json!({"A":[[1.0]],"B":[[2.0]],"coeffs":[null],"x":[null]}),
    )
    .unwrap();
    assert_eq!(v["t_polyval"], json!([null]));
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "node names non-blank unpadded <=4096 no invisible/control",
        "prior/likelihood in [0,1]",
        "coeffs/x null=-inf",
        "false_positive in [0,1]",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "t_ops",
        r#"{"op":"t_ops","input":{"A":[[1.0]],"A":[[1.0]],"B":[[2.0]],"coeffs":[0.0],"x":[1.0]}}"#,
    );
}
