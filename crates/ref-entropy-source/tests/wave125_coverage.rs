// Wave125: ref-entropy-source 22 -> 28. 1 valid + 2 guard + 3 defect.
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_entropy_source::organelle().handle(&CallContext::new("t", vec![]), &*h, op, input)
}
#[test]
fn valid_fill_preserved_wave125() {
    let out = call("fill", json!({"len": 16})).unwrap();
    assert_eq!(out["len"], json!(16));
    assert_eq!(out["bytes_hex"].as_str().unwrap().len(), 32);
    assert!(out["bytes_hex"]
        .as_str()
        .unwrap()
        .chars()
        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    assert_eq!(
        call("fill", json!({"len": 0})).unwrap()["bytes_hex"],
        json!("")
    );
}
#[test]
fn guard_integral_float_and_boundaries_wave125() {
    assert_eq!(
        call("fill", json!({"len": 32.0})).unwrap()["len"],
        json!(32)
    );
    assert_eq!(call("fill", json!({"len": -0.0})).unwrap()["len"], json!(0));
    assert!(call("fill", json!({"len": 65536})).is_ok());
    assert!(call("fill", json!({"len": 65537})).is_err());
    let mut buf = [0u8; 64];
    ref_entropy_source::fill_bytes(&mut buf).unwrap();
    assert!(buf.iter().any(|b| *b != 0));
}
#[test]
fn guard_len_error_classes_wave125() {
    let e = call("fill", json!({})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.code == "rejected",
        "{}",
        e.message
    );
    let e = call("fill", json!({"len": 65537.0})).unwrap_err();
    assert!(e.message.contains("exceeds"), "{}", e.message);
    let e = call("fill", json!({"len": -1.0})).unwrap_err();
    assert!(e.message.contains("0..="), "{}", e.message);
}
#[test]
fn defect_echo_extended_invisible_and_marker() {
    let e = call(
        &format!("fill\u{fe0f}\u{3164}{}", "x".repeat(5000)),
        json!({"len": 1}),
    )
    .unwrap_err();
    assert!(
        !e.message.contains('\u{fe0f}') && !e.message.contains('\u{3164}'),
        "{:?}",
        e.message
    );
    assert!(
        e.message.contains('\u{2026}'),
        "truncation unmarked: {:?}",
        e.message
    );
    let mut input = serde_json::Map::new();
    input.insert("len".into(), json!(1));
    input.insert(format!("seed\u{e0001}{}", "y".repeat(5000)), json!(2));
    let e = call("fill", Value::Object(input)).unwrap_err();
    assert!(
        !e.message.contains('\u{e0001}') && e.message.contains('\u{2026}'),
        "{:?}",
        e.message
    );
}
#[test]
fn defect_entropy_error_debug_bounded_masked() {
    // Display was bounded (wave91); derived Debug echoed the pub field whole.
    let e = ref_entropy_source::EntropyError(format!("boom\u{1}\u{202e}{}", "x".repeat(5000)));
    let s = format!("{e:?}");
    assert!(s.len() < 300, "debug {} chars", s.len());
    assert!(!s.contains('\u{1}') && !s.contains('\u{202e}'), "{s:?}");
}
#[test]
fn defect_manifest_schema_handler_alignment() {
    let m = ref_entropy_source::organelle().manifest();
    let mj = serde_json::to_value(&m).unwrap();
    let c = &mj["contracts"][0];
    assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    assert_eq!(c["input_schema"]["additionalProperties"], json!(false));
    assert_eq!(
        c["input_schema"]["properties"]["len"]["maximum"],
        json!(65536)
    );
    assert!(
        c["input_schema"]["properties"]["len"]["description"]
            .as_str()
            .unwrap_or("")
            .contains("65536"),
        "{c}"
    );
}
