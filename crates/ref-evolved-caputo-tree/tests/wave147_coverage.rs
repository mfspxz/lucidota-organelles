//! Wave147 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_evolved_caputo_tree::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-evolved-caputo-tree"))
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
    let v = handle_op("gamma", &json!({"z":5})).unwrap();
    assert!((v["gamma"].as_f64().unwrap() - 24.0).abs() < 1e-9, "{v}");
    let v = handle_op("gamma", &json!({"z":0.5})).unwrap();
    assert!(
        (v["gamma"].as_f64().unwrap() - std::f64::consts::PI.sqrt()).abs() < 1e-12,
        "{v}"
    );
    let v = handle_op("derivative", &json!({"values":[0,1,3],"alpha":1,"dt":1})).unwrap();
    assert_eq!(v["derivative"], json!([0.0, 1.0, 2.0]));
    let v = handle_op(
        "cost",
        &json!({"nodes":{"A":[0,0],"B":[3,4]},"edge_sequence":[["A","B"]],"root":"A"}),
    )
    .unwrap();
    assert!(v["cost"].as_f64().unwrap() > 0.0, "{v}");
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg("gamma", &json!({"z":1,"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    for name in ["A\u{e0100}", "A\u{3164}\u{2800}", "A\u{034f}", "A\u{fe0f}"] {
        let mut nodes = serde_json::Map::new();
        nodes.insert(name.to_string(), json!([0, 0]));
        assert!(
            handle_op(
                "contributions",
                &json!({"nodes":nodes,"edge_sequence":[],"root":name})
            )
            .is_err(),
            "{name:?}"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("gamma", &json!({})), "z", "missing");
    has(&msg("gamma", &json!({"z":null})), "z", "null");
    has(&msg("gamma", &json!({"z":"x"})), "z", "string");
    has(
        &msg("weights", &json!({"num_steps":null,"alpha":0.5})),
        "num_steps",
        "null",
    );
    has(
        &msg("weights", &json!({"num_steps":1.5,"alpha":0.5})),
        "num_steps",
        "number",
    );
    has(
        &msg("weights", &json!({"num_steps":2,"alpha":null})),
        "alpha",
        "null",
    );
    has(
        &msg(
            "contributions",
            &json!({"nodes":null,"edge_sequence":[],"root":"A"}),
        ),
        "nodes",
        "null",
    );
    has(
        &msg(
            "contributions",
            &json!({"nodes":{"A":[0,0]},"edge_sequence":[],"root":null}),
        ),
        "root",
        "null",
    );
    has(
        &msg(
            "contributions",
            &json!({"nodes":{"A":[null,0]},"edge_sequence":[],"root":"A"}),
        ),
        "nodes[\"A\"][0]",
        "null",
    );
    has(
        &msg(
            "contributions",
            &json!({"nodes":{"A":[0,0],"B":[1,0]},"edge_sequence":[[null,"B"]],"root":"A"}),
        ),
        "edge_sequence[0][0]",
        "null",
    );
    has(
        &msg(
            "contributions",
            &json!({"nodes":{"A":[0,0]},"edge_sequence":[],"root":"A","path_weight":null}),
        ),
        "path_weight",
        "null",
    );
    has(
        &msg("derivative", &json!({"values":[0,null],"alpha":0.5})),
        "values[1]",
        "null",
    );
    has(
        &msg("derivative", &json!({"values":[0,1],"alpha":0.5,"dt":null})),
        "dt",
        "null",
    );
    has(
        &msg(
            "derivative",
            &json!({"values":[0,1],"alpha":0.5,"window_size":"x"}),
        ),
        "window_size",
        "string",
    );
}
#[test]
fn non_object_and_core_gamma_large_and_reflection() {
    shape_named("gamma");
    // Lanczos t^(z+0.5) overflowed at z=170 although Gamma(170)=169! finite.
    let v = handle_op("gamma", &json!({"z":170})).unwrap();
    let g = v["gamma"].as_f64().unwrap();
    assert!((g / 4.269068009004705e304 - 1.0).abs() < 1e-12, "{g}");
    // Reflection divided by Gamma(101.5)=inf, returning 0 for a finite
    // tiny negative Gamma(-100.5).
    let v = handle_op("gamma", &json!({"z":-100.5})).unwrap();
    let g = v["gamma"].as_f64().unwrap();
    assert!(
        g < 0.0 && (g / -3.353690819807666e-159 - 1.0).abs() < 1e-9,
        "{g}"
    );
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "alpha in (0,1] exclusive",
        "dt > 0 exclusive",
        "path_weight default 0.2",
        "alpha default 0.5",
        "window_size positive integer",
        "gamma poles at non-positive integers",
        "integers within 2^53",
        "10000000 work cap",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("gamma", "{\"z\":5}");
    let (ok, _o, err) = run_bin(br#"{"op":"gamma","input":{"z":5,"z":6}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
