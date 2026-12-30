//! Wave66: closed schemas (optionals declared), exact-integer bound,
//! dance optionals parsed before required fields.
//! Composition: 1 valid + 3 defect + 2 guard/property.
use ref_honeybee::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op("update", &json!({"store":10,"inflow":[5],"outflow":[3]})).unwrap();
    assert_eq!(o["store"], json!(12.0));
    assert_eq!(o["delta"], json!(2.0));
    let d = handle_op("dance", &json!({"delta_store":2})).unwrap();
    assert_eq!(d["dance_duration"], json!(3.0));
}
#[test]
fn schema_closed_optionals_declared() {
    let want: [(&str, &[&str]); 2] = [
        (
            "update",
            &[
                "store", "inflow", "outflow", "alpha", "beta", "dt", "base", "gain", "limit",
            ],
        ),
        ("dance", &["delta_store", "base", "gain", "limit"]),
    ];
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        let fields = want.iter().find(|(op, _)| *op == c.op).unwrap().1;
        for f in fields {
            assert!(
                c.input_schema["properties"].get(f).is_some(),
                "{} {f}",
                c.op
            );
        }
        if c.op == "update" {
            assert_eq!(c.input_schema["properties"]["inflow"]["maxItems"], 1000000);
        }
    }
}
#[test]
fn integers_beyond_exact_range_rejected_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op("update", &json!({"store":big,"inflow":[],"outflow":[]})).is_err());
    assert!(handle_op("update", &json!({"store":0,"inflow":[big],"outflow":[]})).is_err());
    assert!(handle_op("dance", &json!({"delta_store":big})).is_err());
}
#[test]
fn mistyped_dance_optional_not_masked() {
    let e = handle_op("dance", &json!({"limit":"x"})).unwrap_err();
    assert!(e.message.contains("limit"), "{}", e.message);
    let e = handle_op(
        "update",
        &json!({"store":"x","inflow":[],"outflow":[],"gain":"y"}),
    )
    .unwrap_err();
    assert!(e.message.contains("gain"), "{}", e.message);
}
#[test]
fn guard_negative_zero_and_empty_flows() {
    let o = handle_op("update", &json!({"store":-0.0,"inflow":[],"outflow":[]})).unwrap();
    assert_eq!(o["store"], json!(0.0));
    assert_eq!(o["delta"], json!(0.0));
}
#[test]
fn guard_dance_saturates_at_limit() {
    let d = handle_op(
        "dance",
        &json!({"delta_store":1e308,"base":1,"gain":1e308,"limit":10}),
    )
    .unwrap();
    assert_eq!(d["dance_duration"], json!(10.0));
}
