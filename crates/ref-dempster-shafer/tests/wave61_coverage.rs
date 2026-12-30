//! Wave61 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_dempster_shafer::{handle_op, manifest};
use serde_json::json;

fn run(s: serde_json::Value) -> Result<serde_json::Value, organelle_host::OrganelleError> {
    handle_op("combine", &s)
}

#[test]
fn valid_combine_preserved() {
    let o = run(json!({"frame":["A","B"],"sources":[{"A":0.6,"theta":0.4},{"A":0.5,"B":0.5}]}))
        .unwrap();
    assert!((o["masses"]["A"].as_f64().unwrap() - 0.5 / 0.7).abs() < 1e-12);
    // non-canonical subset order alone still canonicalizes
    let o = run(json!({"frame":["A","B"],"sources":[{"B,A":1.0}]})).unwrap();
    assert_eq!(o["masses"]["A,B"], 1.0);
    // internal-space hypothesis names preserved
    let o = run(json!({"frame":["A B","C"],"sources":[{"A B":1.0}]})).unwrap();
    assert_eq!(o["belief"]["A B"], 1.0);
}

#[test]
fn unknown_fields_rejected_and_schema_closed() {
    assert!(run(json!({"frame":["A","B"],"sources":[{"A":1.0}],"source":[]})).is_err());
    let c = &manifest().contracts[0];
    assert_eq!(c.input_schema["additionalProperties"], json!(false));
    assert_eq!(c.input_schema["required"], json!(["frame", "sources"]));
}

#[test]
fn unknown_op_is_not_found_before_input_shape() {
    let e = handle_op("bogus", &json!([1])).unwrap_err();
    assert_eq!(e.code, "not_found", "{e}");
    let e = handle_op("bogus", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found", "{e}");
}

#[test]
fn padded_or_control_frame_names_rejected() {
    // " A" was a distinct hypothesis that subset keys (trimmed) could
    // never address before wave61
    for frame in [
        json!([" A", "B"]),
        json!(["A ", "B"]),
        json!(["A", " A"]),
        json!(["A\tB", "C"]),
        json!(["  ", "B"]),
    ] {
        assert!(
            run(json!({"frame":frame,"sources":[{"theta":1.0}]})).is_err(),
            "{frame}"
        );
    }
}

#[test]
fn duplicate_canonical_focal_elements_not_silently_merged() {
    for src in [
        json!({"A":0.5," A ":0.5}),
        json!({"theta":0.5,"":0.5}),
        json!({"A,B":0.5,"B,A":0.5}),
        json!({"A,B":0.5,"A, B":0.5}),
    ] {
        assert!(
            run(json!({"frame":["A","B"],"sources":[src]})).is_err(),
            "{src}"
        );
    }
}

#[test]
fn masses_normalized_so_belief_never_exceeds_one() {
    // sum within the 1e-9 tolerance was accepted unnormalized before
    // wave61, yielding belief 1.0000000005 > 1
    let o = run(json!({"frame":["A","B"],"sources":[{"A":1.0000000005}]})).unwrap();
    assert!(o["belief"]["A"].as_f64().unwrap() <= 1.0, "{o}");
    assert!((o["masses"]["A"].as_f64().unwrap() - 1.0).abs() < 1e-12);
    let o = run(json!({"frame":["A","B"],
        "sources":[{"A":0.50000000025,"B":0.50000000025}]}))
    .unwrap();
    let sum: f64 = o["masses"]
        .as_object()
        .unwrap()
        .values()
        .map(|v| v.as_f64().unwrap())
        .sum();
    assert!((sum - 1.0).abs() < 1e-12, "{sum}");
    assert!(o["plausibility"]["A"].as_f64().unwrap() <= 1.0);
}
