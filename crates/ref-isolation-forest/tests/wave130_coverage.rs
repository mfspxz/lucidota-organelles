//! Wave130 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_isolation_forest::{c_factor, handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-isolation-forest"))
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
fn pts() -> serde_json::Value {
    json!([[0.0], [0.1], [-0.1], [0.05], [10.0]])
}

#[test]
fn valid_score_c_factor_preserved_wave130() {
    let o = handle_op("score", &json!({"points":pts(),"trees":50,"seed":7})).unwrap();
    assert_eq!(o["max_index"], 4);
    assert_eq!(o["n"], 5);
    let o2 = handle_op("score", &json!({"points":pts(),"trees":50,"seed":7})).unwrap();
    assert_eq!(o, o2, "same seed must reproduce");
    assert!((c_factor(2) - 1.0).abs() < 1e-15);
    assert!((c_factor(3) - (2.0 * 1.5 - 4.0 / 3.0)).abs() < 1e-15);
}

#[test]
fn extended_invisibles_masked_in_echo() {
    let op = format!("x\u{e0100}\u{3164}{}", "y".repeat(100));
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}') && !e.message.contains('\u{3164}'),
        "invisible leaked: {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker: {}", e.message);
}

#[test]
fn missing_null_mistyped_and_element_errors_distinct() {
    let missing = handle_op("score", &json!({})).unwrap_err();
    let null = handle_op("score", &json!({"points":null})).unwrap_err();
    let mistyped = handle_op("score", &json!({"points":"x"})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let e = handle_op("score", &json!({"points":[[0.0],[null],[1.0]]})).unwrap_err();
    assert!(
        e.message.contains("[1]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("score", &json!({"points":pts(),"trees":null})).unwrap_err();
    assert!(
        e.message.contains("trees") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("c_factor", &json!({})).unwrap_err();
    assert!(e.message.contains("missing"), "{}", e.message);
}

#[test]
fn manifest_mutation_class_and_schema_current() {
    let m = manifest();
    for c in &m.contracts {
        assert_eq!(
            format!("{:?}", c.mutation_class),
            "Some(ReadOnly)",
            "{}",
            c.op
        );
    }
    let sub = &m.contracts[0].input_schema["properties"]["subsample"];
    assert!(
        sub["description"].as_str().unwrap_or("").contains("n"),
        "subsample<=n undeclared: {sub}"
    );
    let points = &m.contracts[0].input_schema["properties"]["points"];
    assert!(
        points["description"]
            .as_str()
            .unwrap_or("")
            .contains("finite"),
        "finite coords undeclared: {points}"
    );
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/isolation-forest.v1.json"
    );
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
}

#[test]
fn cli_duplicate_json_keys_rejected() {
    for input in [
        &br#"{"op":"score","op":"c_factor","input":{"n":3}}"#[..],
        &br#"{"op":"score","input":{"points":[[0],[1]],"points":[[0],[2]]}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"c_factor","input":{"n":3}}"#);
    assert!(ok && out.contains("\"c\""), "{out}");
}

#[test]
fn c_factor_large_n_bounded_and_accurate() {
    // Direct-API c_factor summed H(n-1) term by term: c_factor(1e12)
    // effectively hangs. Large n must use the harmonic asymptotic.
    let n = 1_000_000_000_000usize;
    let c = c_factor(n);
    // c(n) = 2H(n-1) - 2(n-1)/n; H(m) ~ ln m + gamma + 1/(2m)
    let m = (n - 1) as f64;
    let expect =
        2.0 * (m.ln() + std::f64::consts::EULER_GAMMA + 1.0 / (2.0 * m)) - 2.0 * m / n as f64;
    assert!((c - expect).abs() < 1e-9, "c={c} expect={expect}");
    // Continuity with the exact sum just below the asymptotic switch.
    let a = c_factor(999_999);
    let b = c_factor(1_000_001);
    assert!(b > a && b - a < 1e-5, "a={a} b={b}");
}
