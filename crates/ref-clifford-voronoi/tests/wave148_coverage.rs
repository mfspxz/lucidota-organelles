//! Wave148 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_clifford_voronoi::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-clifford-voronoi"))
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
    assert!(e.message.contains('x'), "no echo {}", e.message);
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
fn mv(c: serde_json::Value) -> serde_json::Value {
    json!({"n": 2, "components": c})
}

#[test]
fn valid_semantics_preserved_wave148() {
    let o = handle_op(
        "product",
        &json!({"a": mv(json!([[[1], 1.0]])), "b": mv(json!([[[2], 1.0]]))}),
    )
    .unwrap();
    assert_eq!(o["geometric"]["components"], json!([[[1, 2], 1.0]]));
    assert_eq!(o["grade_a"]["components"], json!([[[1], 1.0]]));
    let o = handle_op(
        "distance",
        &json!({"point": [0, 0], "seeds": [[3, 4], [1, 0]]}),
    )
    .unwrap();
    assert_eq!(o["distances"], json!([5.0, 1.0]));
    assert_eq!(o["nearest"], json!(1));
    let o = handle_op(
        "partition",
        &json!({"points": [[0, 0], [10, 0]], "seeds": [[0, 0], [10, 0]]}),
    )
    .unwrap();
    assert_eq!(o["regions"][0].as_array().unwrap().len(), 1);
    assert_eq!(o["regions"][1].as_array().unwrap().len(), 1);
    let o = handle_op(
        "rotate",
        &json!({"v": [1, 0], "target": [0, 1],
        "angle": std::f64::consts::FRAC_PI_2}),
    )
    .unwrap();
    let r = o["rotated"].as_array().unwrap();
    assert!(r[0].as_f64().unwrap().abs() < 1e-12);
    assert!((r[1].as_f64().unwrap() - 1.0).abs() < 1e-12);
}

#[test]
fn extended_invisibles_echo() {
    echo_masked();
    let a = mv(json!([[[1], 1.0]]));
    let m = msg(
        "product",
        &json!({"a": a, "b": a, "bogus\u{e0100}\u{3164}": 1}),
    );
    assert!(
        !m.contains('\u{e0100}') && !m.contains('\u{3164}') && m.contains("bogus"),
        "{m}"
    );
    // Nested mv unknown field echoed masked too.
    let bad = json!({"n": 2, "components": [[[1], 1.0]], "bogus\u{2800}": 1});
    let m = msg("product", &json!({"a": bad, "b": a}));
    assert!(!m.contains('\u{2800}') && m.contains("bogus"), "{m}");
}

#[test]
fn missing_null_mistyped_distinct() {
    let a = mv(json!([[[1], 1.0]]));
    has(&msg("product", &json!({"b": a})), "a", "missing");
    has(&msg("product", &json!({"a": null, "b": a})), "a", "null");
    has(&msg("product", &json!({"a": "x", "b": a})), "a", "string");
    has(
        &msg("product", &json!({"a": a, "b": a, "grade": null})),
        "grade",
        "null",
    );
    has(
        &msg("product", &json!({"a": a, "b": a, "grade": "2"})),
        "grade",
        "string",
    );
    has(
        &msg("product", &json!({"a": {"components": []}, "b": a})),
        "a.n",
        "missing",
    );
    has(
        &msg(
            "product",
            &json!({"a": {"n": null, "components": []}, "b": a}),
        ),
        "a.n",
        "null",
    );
    has(
        &msg(
            "product",
            &json!({"a": {"n": "2", "components": []}, "b": a}),
        ),
        "a.n",
        "string",
    );
    has(
        &msg("product", &json!({"a": {"n": 2}, "b": a})),
        "a.components",
        "missing",
    );
    has(
        &msg(
            "product",
            &json!({"a": {"n": 2, "components": null}, "b": a}),
        ),
        "a.components",
        "null",
    );
    has(
        &msg("product", &json!({"a": mv(json!([null])), "b": a})),
        "a.components[0]",
        "null",
    );
    has(
        &msg("product", &json!({"a": mv(json!([[null, 1.0]])), "b": a})),
        "a.components[0][0]",
        "null",
    );
    has(
        &msg("product", &json!({"a": mv(json!([[[null], 1.0]])), "b": a})),
        "a.components[0][0][0]",
        "null",
    );
    has(
        &msg("product", &json!({"a": mv(json!([[[1], null]])), "b": a})),
        "a.components[0][1]",
        "null",
    );
    has(
        &msg("product", &json!({"a": mv(json!([[[1], "x"]])), "b": a})),
        "a.components[0][1]",
        "string",
    );
    has(
        &msg("distance", &json!({"seeds": [[0, 0]]})),
        "point",
        "missing",
    );
    has(
        &msg("distance", &json!({"point": null, "seeds": [[0, 0]]})),
        "point",
        "null",
    );
    has(
        &msg("distance", &json!({"point": [null, 0], "seeds": [[0, 0]]})),
        "point[0]",
        "null",
    );
    has(
        &msg("distance", &json!({"point": [0, 0]})),
        "seeds",
        "missing",
    );
    has(
        &msg("distance", &json!({"point": [0, 0], "seeds": null})),
        "seeds",
        "null",
    );
    has(
        &msg("distance", &json!({"point": [0, 0], "seeds": [[0, null]]})),
        "seeds[0][1]",
        "null",
    );
    has(
        &msg(
            "partition",
            &json!({"points": [[null, 0]], "seeds": [[0, 0]]}),
        ),
        "points[0][0]",
        "null",
    );
    has(
        &msg("rotate", &json!({"v": [1, 0], "target": [0, 1]})),
        "angle",
        "missing",
    );
    has(
        &msg(
            "rotate",
            &json!({"v": [1, 0], "target": [0, 1], "angle": null}),
        ),
        "angle",
        "null",
    );
    has(
        &msg(
            "rotate",
            &json!({"v": [null, 0], "target": [0, 1], "angle": 1}),
        ),
        "v[0]",
        "null",
    );
}

#[test]
fn non_object_and_core_tiny_cancelling() {
    shape_named("product");
    shape_named("distance");
    // Cancelling scalar contributions plain-summed: 1 + 1e16 - 1e16
    // gave geometric scalar 0 instead of 1.
    let a = json!({"n": 2, "components": [[[], 1.0], [[1], 1e16], [[2], -1e16]]});
    let b = json!({"n": 2, "components": [[[], 1.0], [[1], 1.0], [[2], 1.0]]});
    let o = handle_op("product", &json!({"a": a, "b": b})).unwrap();
    let scalar = o["geometric"]["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c[0].as_array().unwrap().is_empty())
        .map(|c| c[1].as_f64().unwrap());
    assert_eq!(scalar, Some(1.0), "{o}");
    // Absolute 1e-15 clean dropped genuine tiny components: 1e-16 e1
    // times 1e16 e1 is scalar 1, not zero.
    let o = handle_op(
        "product",
        &json!({"a": mv(json!([[[1], 1e-16]])),
                "b": mv(json!([[[1], 1e16]]))}),
    )
    .unwrap();
    assert_eq!(o["geometric"]["components"], json!([[[], 1.0]]), "{o}");
    // Tiny point/seed cleaned to zero: distance was 0, partition tied
    // to the first seed, tiny rotate collapsed to the origin.
    let o = handle_op("distance", &json!({"point": [1e-16, 0], "seeds": [[0, 0]]})).unwrap();
    assert_eq!(o["distances"][0].as_f64().unwrap(), 1e-16, "{o}");
    let o = handle_op(
        "partition",
        &json!({"points": [[-1e-16, 0]],
                "seeds": [[1e-16, 0], [-1e-16, 0]]}),
    )
    .unwrap();
    assert_eq!(o["regions"][0].as_array().unwrap().len(), 0, "{o}");
    assert_eq!(o["regions"][1].as_array().unwrap().len(), 1, "{o}");
    let o = handle_op(
        "rotate",
        &json!({"v": [1e-16, 0], "target": [0, 1],
                "angle": std::f64::consts::FRAC_PI_2}),
    )
    .unwrap();
    assert!(
        (o["rotated"][1].as_f64().unwrap() / 1e-16 - 1.0).abs() < 1e-9,
        "{o}"
    );
    // Near-parallel target: plane coef ~1e-16 was cleaned away, so a
    // quarter turn toward +y silently became identity.
    let o = handle_op(
        "rotate",
        &json!({"v": [1, 0], "target": [1, 1e-16],
                "angle": std::f64::consts::FRAC_PI_2}),
    )
    .unwrap();
    let r = o["rotated"].as_array().unwrap();
    assert!(
        r[0].as_f64().unwrap().abs() < 1e-12 && (r[1].as_f64().unwrap() - 1.0).abs() < 1e-12,
        "{o}"
    );
}

#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "grade default 1",
        "integers within 2^53",
        "10000000 product work cap",
        "blade indices strictly increasing in 1..=n",
        "duplicate blade rejected",
        "nonzero components retained",
        "nearest tie first seed",
        "zero or parallel rotate unchanged",
    ]);
}

#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("distance", "{\"point\":[0,0],\"seeds\":[[3,4]]}");
    let (ok, _o, err) =
        run_bin(br#"{"op":"distance","input":{"point":[0,0],"point":[1,1],"seeds":[[3,4]]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
    let (ok, _o, err) = run_bin(
        br#"{"op":"product","input":{"a":{"n":2,"n":2,"components":[]},"b":{"n":2,"components":[]}}}"#,
    );
    assert!(!ok && err.contains("duplicate"), "{err}");
}
