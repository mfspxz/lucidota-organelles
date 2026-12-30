//! Wave68: closed schemas (+seed required), exact values, optional and
//! seed/probability validation ordering.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_pruning::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let p = handle_op("probability", &json!({"t":0})).unwrap();
    assert_eq!(p["probability"], json!(1.0));
    let p = handle_op("probability", &json!({"t":5,"lam":0.5,"alpha":0.2})).unwrap();
    let want = 0.5f64 * (-1.0f64).exp();
    assert!((p["probability"].as_f64().unwrap() - want).abs() < 1e-15);
    let kept = handle_op(
        "prune_edges",
        &json!({"t":0,"lam":0,"edges":["a","b","c"],"seed":42}),
    )
    .unwrap();
    assert_eq!(kept["n_kept"], 3);
    assert_eq!(kept["probability"], json!(0.0));
}
#[test]
fn schema_closed_seed_required() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let prob = &manifest().contracts[0].input_schema;
    for f in ["t", "lam", "alpha"] {
        assert!(prob["properties"].get(f).is_some(), "probability {f}");
    }
    let prune = &manifest().contracts[1].input_schema;
    for f in ["t", "lam", "alpha", "edges", "seed"] {
        assert!(prune["properties"].get(f).is_some(), "prune_edges {f}");
    }
    assert_eq!(prune["properties"]["edges"]["maxItems"], 100000);
    // Runtime has always required seed; the schema must say so.
    assert!(prune["required"]
        .as_array()
        .unwrap()
        .contains(&json!("seed")));
}
#[test]
fn values_beyond_exact_range_rejected_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op("probability", &json!({"t":big})).is_err());
    assert!(handle_op("probability", &json!({"t":1,"lam":big})).is_err());
    assert!(handle_op("probability", &json!({"t":1,"alpha":big})).is_err());
}
#[test]
fn mistyped_optionals_not_masked_by_t() {
    let e = handle_op("probability", &json!({"lam":"x"})).unwrap_err();
    assert!(e.message.contains("lam"), "{}", e.message);
    let e = handle_op("probability", &json!({"alpha":"x"})).unwrap_err();
    assert!(e.message.contains("alpha"), "{}", e.message);
}
#[test]
fn seed_and_probability_not_masked_by_edges() {
    let e = handle_op("prune_edges", &json!({"t":1,"edges":"x","seed":"y"})).unwrap_err();
    assert!(e.message.contains("seed"), "{}", e.message);
    let e = handle_op("prune_edges", &json!({"t":-1,"edges":"x","seed":1})).unwrap_err();
    assert!(
        e.message.contains("finite and non-negative"),
        "{}",
        e.message
    );
}
#[test]
fn guard_defaults_and_unknown_op() {
    // Absent lam/alpha keep defaults 1.0 / 0.2.
    let p = handle_op("probability", &json!({"t":5})).unwrap();
    assert!((p["probability"].as_f64().unwrap() - (-1.0f64).exp()).abs() < 1e-15);
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(handle_op("probability", &json!({"t":1,"edges":[]})).is_err());
}
