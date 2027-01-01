//! Wave136 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_temporal_network::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-temporal-network"))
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

#[test]
fn valid_semantics_preserved_wave136() {
    let o = handle_op("earliest_arrival", &json!({"events":[{"from":"a","to":"b","time":10}],"source":"a","target":"b","start_time":0})).unwrap();
    assert_eq!(o["arrival_time"], 10.0);
    assert_eq!(o["reachable"], true);
}

#[test]
fn extended_invisibles_masked_and_echo_marked() {
    let op = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{2800}'),
        "invisible leaked: {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker: {}", e.message);
    let mut v =
        json!({"events":[{"from":"a","to":"b","time":1}],"source":"a","target":"b","start_time":0});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("earliest_arrival", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let ev = json!([{"from":"a","to":"b","time":1}]);
    let missing = handle_op(
        "earliest_arrival",
        &json!({"events":ev,"source":"a","target":"b"}),
    )
    .unwrap_err();
    let null = handle_op(
        "earliest_arrival",
        &json!({"events":ev,"source":"a","target":"b","start_time":null}),
    )
    .unwrap_err();
    let mistyped = handle_op(
        "earliest_arrival",
        &json!({"events":ev,"source":42,"target":"b","start_time":0}),
    )
    .unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("start_time"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("number"), "{}", mistyped.message);
    let e = handle_op(
        "earliest_arrival",
        &json!({"events":[{"to":"b","time":1}],"source":"a","target":"b","start_time":0}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("events[0]") && e.message.contains("missing"),
        "{}",
        e.message
    );
    let e = handle_op("earliest_arrival", &json!({"events":[{"from":"a","to":"b","time":1,"duration":null}],"source":"a","target":"b","start_time":0})).unwrap_err();
    assert!(
        e.message.contains("duration") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op(
        "reachable",
        &json!({"events":ev,"source":"a","start_time":0,"end_time":null}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("end_time") && e.message.contains("null"),
        "{}",
        e.message
    );
    assert!(handle_op("earliest_arrival", &json!({"events":[{"from":"a\u{e0100}","to":"b","time":1}],"source":"a","target":"b","start_time":0})).is_err(), "extended-invisible node accepted");
}

#[test]
fn manifest_mutation_class_schema_and_file_current() {
    let m = manifest();
    for c in &m.contracts {
        assert_eq!(
            format!("{:?}", c.mutation_class),
            "Some(ReadOnly)",
            "{}",
            c.op
        );
    }
    let node = &m.contracts[0].input_schema["properties"]["events"];
    assert!(
        node["description"]
            .as_str()
            .unwrap_or("")
            .contains("canonical"),
        "event identity undeclared: {node}"
    );
    let node = &m.contracts[0].input_schema["properties"]["start_time"];
    assert!(
        node["description"].as_str().unwrap_or("").contains("2^53"),
        "exact-integer bound undeclared: {node}"
    );
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/temporal-network.v1.json"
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
        &br#"{"op":"earliest_arrival","op":"earliest_arrival","input":{"events":[{"from":"a","to":"b","time":1}],"source":"a","target":"b","start_time":0}}"#[..],
        &br#"{"op":"earliest_arrival","input":{"events":[{"from":"a","to":"b","time":1}],"source":"a","source":"a","target":"b","start_time":0}}"#[..],
        &br#"{"op":"earliest_arrival","input":{"events":[{"from":"a","to":"b","time":1}],"source":"a","sourc\u0065":"a","target":"b","start_time":0}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"earliest_arrival","input":{"events":[{"from":"a","to":"b","time":1}],"source":"a","target":"b","start_time":0}}"#);
    assert!(ok, "{out}");
}

#[test]
fn non_object_input_shape_named() {
    for (v, shape) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(42), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op("earliest_arrival", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
