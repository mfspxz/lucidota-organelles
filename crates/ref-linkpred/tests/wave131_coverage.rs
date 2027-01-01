//! Wave131 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_linkpred::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-linkpred"))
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
fn graph() -> serde_json::Value {
    json!({"n": 6, "edges": [[0,1],[1,2],[2,0],[3,4],[4,5],[5,3],[2,3]]})
}

#[test]
fn valid_scores_preserved_wave131() {
    let mut v = graph();
    v["pairs"] = json!([[0, 3], [0, 4]]);
    let o = handle_op("scores", &v).unwrap();
    assert_eq!(o["scores"][0]["common_neighbours"], 1);
    assert_eq!(o["scores"][1]["common_neighbours"], 0);
}

#[test]
fn extended_invisibles_rejected_and_echo_marked() {
    for bad in ["n\u{e0100}1", "n\u{3164}1", "n\u{2800}1", "n\u{fe0f}1"] {
        let mut v = graph();
        v["node_ids"] = json!(["a", "b", bad, "d", "e", "f"]);
        v["pairs"] = json!([[0, 3]]);
        assert!(handle_op("scores", &v).is_err(), "{bad:?} accepted as id");
        let mut v = graph();
        v["run_id"] = json!(bad);
        assert!(
            handle_op("predict", &v).is_err(),
            "{bad:?} accepted as run_id"
        );
    }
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
    let mut v = graph();
    v["pairs"] = json!([[0, 3]]);
    v.as_object_mut().unwrap().remove("n");
    let missing = handle_op("scores", &v).unwrap_err();
    let mut v = graph();
    v["pairs"] = json!([[0, 3]]);
    v["n"] = json!(null);
    let null = handle_op("scores", &v).unwrap_err();
    let mut v = graph();
    v["pairs"] = json!([[0, 3]]);
    v["n"] = json!("6");
    let mistyped = handle_op("scores", &v).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let mut v = graph();
    v["pairs"] = json!([[0, 3], [1, null]]);
    let e = handle_op("scores", &v).unwrap_err();
    assert!(
        e.message.contains("pairs[1]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let mut v = graph();
    v["seed"] = json!(null);
    let e = handle_op("evaluate", &v).unwrap_err();
    assert!(
        e.message.contains("seed") && e.message.contains("null"),
        "{}",
        e.message
    );
    let mut v = graph();
    v["date"] = json!(null);
    let e = handle_op("predict", &v).unwrap_err();
    assert!(
        e.message.contains("date") && e.message.contains("null"),
        "{}",
        e.message
    );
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
    let pairs = &m.contracts[0].input_schema["properties"]["pairs"];
    assert!(
        pairs["description"]
            .as_str()
            .unwrap_or("")
            .contains("unique"),
        "pairs uniqueness undeclared: {pairs}"
    );
    let date = &m.contracts[3].input_schema["properties"]["date"];
    assert!(
        date["description"]
            .as_str()
            .unwrap_or("")
            .contains("calendar"),
        "date calendar validity undeclared: {date}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/linkpred.v1.json");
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
        &br#"{"op":"scores","op":"predict","input":{"n":0,"edges":[],"pairs":[]}}"#[..],
        &br#"{"op":"scores","input":{"n":0,"n":6,"edges":[],"pairs":[]}}"#[..],
        &br#"{"op":"evaluate","input":{"n":0,"edges":[],"seed":1,"se\u0065d":2}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) =
        run_bin(br#"{"op":"scores","input":{"n":2,"edges":[[0,1]],"pairs":[[0,1]]}}"#);
    assert!(ok && out.contains("scores"), "{out}");
}

#[test]
fn predict_date_sign_spellings_rejected() {
    // Rust u32 parsing accepts a leading '+', so "+026-01-01" and
    // "2026-+1-01" passed the YYYY-MM-DD calendar check and were
    // echoed into predictions as if canonical dates.
    for bad in ["+026-01-01", "2026-+1-01", "2026-01-+1"] {
        let mut v = graph();
        v["date"] = json!(bad);
        assert!(handle_op("predict", &v).is_err(), "{bad} accepted");
    }
    let mut v = graph();
    v["date"] = json!("2024-02-29");
    assert!(handle_op("predict", &v).is_ok(), "leap date rejected");
}
