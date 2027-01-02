//! Wave152 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_ga_ttt::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-ga-ttt"))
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

fn mv(n: i64, comps: serde_json::Value) -> serde_json::Value {
    json!({"n":n,"components":comps})
}
fn valid() -> serde_json::Value {
    json!({"gpu_total_mb":4096})
}
#[test]
fn valid_semantics_preserved_wave152() {
    let v = handle_op("residency", &valid()).unwrap();
    assert_eq!(v["decision"], json!("allow"));
    assert_eq!(v["headroom"], json!(1134));
    let v = handle_op(
        "apply_rotor",
        &json!({
        "R":mv(2,json!([[[],1.0]])),"x":[3.0,4.0]}),
    )
    .unwrap();
    assert_eq!(v["rotated"], json!([3.0, 4.0]));
    let v = handle_op(
        "product",
        &json!({
        "a":mv(0,json!([[[],2.0]])),"b":mv(0,json!([[[],3.0]]))}),
    )
    .unwrap();
    assert_eq!(v["scalar_a"], json!(2.0));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("residency", valid());
}
#[test]
fn missing_null_mistyped_distinct() {
    has(
        &msg("product", &json!({"b":mv(0,json!([]))})),
        "a",
        "missing",
    );
    has(
        &msg("product", &json!({"a":null,"b":mv(0,json!([]))})),
        "a",
        "null",
    );
    has(
        &msg(
            "product",
            &json!({"a":{"components":[]},"b":mv(0,json!([]))}),
        ),
        "a.n",
        "missing",
    );
    has(
        &msg(
            "product",
            &json!({"a":{"n":null,"components":[]},"b":mv(0,json!([]))}),
        ),
        "a.n",
        "null",
    );
    has(
        &msg("product", &json!({"a":{"n":0},"b":mv(0,json!([]))})),
        "a.components",
        "missing",
    );
    has(
        &msg(
            "product",
            &json!({"a":{"n":0,"components":null},"b":mv(0,json!([]))}),
        ),
        "a.components",
        "null",
    );
    has(
        &msg(
            "product",
            &json!({"a":mv(0,json!([null])),"b":mv(0,json!([]))}),
        ),
        "a.components[0]",
        "null",
    );
    has(
        &msg(
            "product",
            &json!({"a":mv(1,json!([[null,1.0]])),"b":mv(1,json!([]))}),
        ),
        "blade",
        "null",
    );
    has(
        &msg(
            "product",
            &json!({"a":mv(0,json!([[[],null]])),"b":mv(0,json!([]))}),
        ),
        "coef",
        "null",
    );
    has(&msg("apply_rotor", &json!({"x":[1.0]})), "R", "missing");
    has(
        &msg("apply_rotor", &json!({"R":mv(1,json!([[[],1.0]]))})),
        "x",
        "missing",
    );
    has(
        &msg(
            "apply_rotor",
            &json!({"R":mv(1,json!([[[],1.0]])),"x":null}),
        ),
        "x",
        "null",
    );
    has(
        &msg(
            "apply_rotor",
            &json!({"R":mv(1,json!([[[],1.0]])),"x":[null]}),
        ),
        "x[0]",
        "null",
    );
    has(
        &msg("forward", &json!({"R":mv(1,json!([[[],1.0]])),"x":[1.0]})),
        "W",
        "missing",
    );
    has(
        &msg(
            "forward",
            &json!({"W":null,"R":mv(1,json!([[[],1.0]])),"x":[1.0]}),
        ),
        "W",
        "null",
    );
    has(
        &msg(
            "forward",
            &json!({"W":[[1.0]],"R":mv(1,json!([[[],1.0]])),
        "x":[1.0],"eta_w":null}),
        ),
        "eta_w",
        "null",
    );
    has(
        &msg(
            "hybrid",
            &json!({"W0":[[1.0]],"R0":mv(1,json!([[[],1.0]]))}),
        ),
        "x_seq",
        "missing",
    );
    has(
        &msg(
            "hybrid",
            &json!({"x_seq":null,"W0":[[1.0]],
        "R0":mv(1,json!([[[],1.0]]))}),
        ),
        "x_seq",
        "null",
    );
    has(
        &msg(
            "hybrid",
            &json!({"x_seq":[[1.0]],"W0":[[1.0]],
        "R0":mv(1,json!([[[],1.0]])),"gpu_total_mb":null}),
        ),
        "gpu_total_mb",
        "null",
    );
    has(
        &msg("residency", &json!({"gpu_total_mb":null})),
        "gpu_total_mb",
        "null",
    );
    has(
        &msg("residency", &json!({"include_gpu":null})),
        "include_gpu",
        "null",
    );
}
#[test]
fn non_object_and_core_tiny_vector_not_dropped() {
    non_object("residency");
    // mv_clean threshold dropped tiny vector components: identity
    // rotor silently zeroed a 1e-16 vector.
    let v = handle_op(
        "apply_rotor",
        &json!({
        "R":mv(2,json!([[[],1.0]])),"x":[1e-16,0.0]}),
    )
    .unwrap();
    assert!(
        (v["rotated"][0].as_f64().unwrap() - 1e-16).abs() < 1e-28,
        "{v}"
    );
    let v = handle_op(
        "apply_rotor",
        &json!({
        "R":mv(2,json!([[[],1e-8]])),"x":[1.0,0.0]}),
    )
    .unwrap();
    assert!(
        (v["rotated"][0].as_f64().unwrap() - 1e-16).abs() < 1e-28,
        "{v}"
    );
    assert_eq!(
        handle_op(
            "apply_rotor",
            &json!({
        "R":mv(2,json!([[[],1.0]])),"x":[0.0,0.0]})
        )
        .unwrap()["rotated"],
        json!([0.0, 0.0])
    );
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "mv.n integer in [0, 64]",
        "blade indices strictly increasing in [0, n)",
        "eta_w/eta_r finite >= 0",
        "gpu_total_mb integer >= 0",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "residency",
        r#"{"op":"residency","input":{"gpu_total_mb":4096,"gpu_total_mb":4096}}"#,
    );
}
