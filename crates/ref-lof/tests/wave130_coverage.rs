//! Wave130 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_lof::{compute, handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-lof"))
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
    json!([[0.0], [0.1], [0.2], [0.3], [5.0]])
}

#[test]
fn valid_score_explain_preserved_wave130() {
    let o = handle_op("score", &json!({"points":pts(),"k":2})).unwrap();
    assert_eq!(o["max_index"], 4);
    let e = handle_op("explain", &json!({"points":pts(),"k":2,"index":4})).unwrap();
    assert_eq!(e["index"], 4);
    assert!(e["lof"].as_f64().unwrap() > 1.0);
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
    let missing = handle_op("score", &json!({"k":2})).unwrap_err();
    let null = handle_op("score", &json!({"points":null,"k":2})).unwrap_err();
    let mistyped = handle_op("score", &json!({"points":"x","k":2})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let e = handle_op("score", &json!({"points":[[0.0],[null],[1.0]],"k":1})).unwrap_err();
    assert!(
        e.message.contains("[1]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("score", &json!({"points":pts(),"k":null})).unwrap_err();
    assert!(
        e.message.contains("k") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("explain", &json!({"points":pts(),"k":2})).unwrap_err();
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
    let k = &m.contracts[0].input_schema["properties"]["k"];
    assert!(
        k["description"].as_str().unwrap_or("").contains("k < n"),
        "k<n undeclared: {k}"
    );
    let points = &m.contracts[0].input_schema["properties"]["points"];
    assert!(
        points["description"]
            .as_str()
            .unwrap_or("")
            .contains("finite"),
        "finite coords undeclared: {points}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/lof.v1.json");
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
        &br#"{"op":"score","op":"explain","input":{"points":[[0],[1],[2]],"k":1,"index":0}}"#[..],
        &br#"{"op":"score","input":{"points":[[0],[1],[2]],"k":1,"k":2}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"score","input":{"points":[[0],[1],[2],[9]],"k":1}}"#);
    assert!(ok && out.contains("scores"), "{out}");
}

#[test]
fn lof_permutation_invariant() {
    // Reachability/lrd sums ran in neighbor-index order, so permuting
    // the same point set changed scores in the last ulps.
    let pts: Vec<Vec<f64>> = (0..60)
        .map(|i| {
            let x = (i as f64) * 0.371_390_676_354_103_7 % 7.0;
            let y = (i as f64) * 1.123_456_789 % 5.0;
            vec![x, y]
        })
        .collect();
    let a = compute(&pts, 5).unwrap();
    let mut rev = pts.clone();
    rev.reverse();
    let b = compute(&rev, 5).unwrap();
    let n = pts.len();
    for i in 0..n {
        assert_eq!(a.lof[i], b.lof[n - 1 - i], "lof[{i}] permutation drift");
        assert_eq!(a.lrd[i], b.lrd[n - 1 - i], "lrd[{i}] permutation drift");
        assert_eq!(a.kdist[i], b.kdist[n - 1 - i]);
    }
}
