use organelle_host::{CallContext, Host};
use serde_json::{json, Value};

fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_entropy_source::organelle().handle(&CallContext::new("t", vec![]), &*h, op, input)
}

#[test]
fn exact_lengths_and_hex_shape() {
    for len in [0usize, 1, 16, 32] {
        let out = call("fill", json!({"len":len})).unwrap();
        assert_eq!(out["len"], json!(len));
        let hex = out["bytes_hex"].as_str().unwrap();
        assert_eq!(hex.len(), len * 2);
        assert!(hex
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert_eq!(out["source"], json!(ref_entropy_source::source_name()));
    }
}

#[test]
fn max_boundary_accepted_oversize_rejected() {
    let out = call("fill", json!({"len":ref_entropy_source::MAX_FILL_BYTES})).unwrap();
    assert_eq!(
        out["bytes_hex"].as_str().unwrap().len(),
        ref_entropy_source::MAX_FILL_BYTES * 2
    );
    assert!(call(
        "fill",
        json!({"len":ref_entropy_source::MAX_FILL_BYTES + 1})
    )
    .is_err());
}

#[test]
fn missing_or_mistyped_len_rejected() {
    for input in [
        json!({}),
        json!({"len":-1}),
        json!({"len":1.5}),
        json!({"len":"32"}),
        json!({"len":null}),
        json!({"len":true}),
        json!({"len":u64::MAX}),
        json!("x"),
    ] {
        assert!(call("fill", input.clone()).is_err(), "{input}");
    }
}

#[test]
fn successive_fills_differ() {
    let a = call("fill", json!({"len":32})).unwrap();
    let b = call("fill", json!({"len":32})).unwrap();
    assert_ne!(a["bytes_hex"], b["bytes_hex"]);
}

#[test]
fn fill_bytes_direct_exact_and_empty() {
    let mut buf = [0u8; 128];
    ref_entropy_source::fill_bytes(&mut buf).unwrap();
    assert!(buf.iter().any(|b| *b != 0));
    let mut empty: [u8; 0] = [];
    ref_entropy_source::fill_bytes(&mut empty).unwrap();
    assert!(!ref_entropy_source::source_name().is_empty());
}

#[test]
fn unknown_op_rejected() {
    assert!(call("seed", json!({"len":1})).is_err());
}
