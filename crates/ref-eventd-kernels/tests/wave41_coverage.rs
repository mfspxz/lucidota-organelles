use ref_eventd_kernels::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_rejected_all_ops() {
    assert!(handle_op("debounce_sim", &json!({"events_ms":[0],"debounce_sec":2})).is_err());
    assert!(handle_op("ledger_chunk", &json!({"data":"x\n","extra":1})).is_err());
    assert!(handle_op("interval_decision", &json!({"output":"hi","extra":1})).is_err());
    assert!(handle_op(
        "ignore_filter",
        &json!({"paths":[],"ignore_dirs":[],"extra":1})
    )
    .is_err());
    assert!(handle_op("effective", &json!({"every_sec":60})).is_err());
}
#[test]
fn unknown_op_not_found_nonobject_rejected() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    for op in [
        "debounce_sim",
        "ledger_chunk",
        "interval_decision",
        "ignore_filter",
        "effective",
    ] {
        assert!(handle_op(op, &json!([])).is_err(), "{op}");
    }
}
#[test]
fn caps_rejected() {
    assert!(handle_op("debounce_sim", &json!({"events_ms":vec![0;100_001]})).is_err());
    assert!(handle_op("ledger_chunk", &json!({"data":"a".repeat(1_000_001)})).is_err());
    assert!(handle_op(
        "interval_decision",
        &json!({"output":"a".repeat(1_000_001)})
    )
    .is_err());
    assert!(handle_op(
        "ignore_filter",
        &json!({"paths":vec!["a/b";100_001],"ignore_dirs":["target"]})
    )
    .is_err());
    assert!(handle_op(
        "ignore_filter",
        &json!({"paths":["a/b"],"ignore_dirs":vec!["target";100_001]})
    )
    .is_err());
    assert!(handle_op(
        "interval_decision",
        &json!({"output":"hi","fire_on_exit":vec![2;100_001]})
    )
    .is_err());
}
#[test]
fn padded_identities_rejected() {
    assert!(handle_op(
        "interval_decision",
        &json!({"output":"hi","emit_kind":" watch.custom "})
    )
    .is_err());
    assert!(handle_op(
        "ignore_filter",
        &json!({"paths":["a/target/b"],"ignore_dirs":[" target"]})
    )
    .is_err());
    assert!(handle_op(
        "ignore_filter",
        &json!({"paths":[" a/target/b"],"ignore_dirs":["target"]})
    )
    .is_err());
    assert!(handle_op(
        "ignore_filter",
        &json!({"paths":[""],"ignore_dirs":["target"]})
    )
    .is_err());
    assert!(handle_op(
        "ignore_filter",
        &json!({"paths":["a/b"],"ignore_dirs":["target","target"]})
    )
    .is_err());
}
#[test]
fn interval_fields_validated_always() {
    // prev_hash mistyped was silently ignored when on_change_only=false.
    assert!(handle_op("interval_decision", &json!({"output":"hi","prev_hash":7})).is_err());
    assert!(handle_op(
        "interval_decision",
        &json!({"output":"hi","fire_on_exit":[2,2]})
    )
    .is_err());
}
#[test]
fn defaults_preserved() {
    assert_eq!(
        handle_op("debounce_sim", &json!({"events_ms":[0]})).unwrap()["fires_ms"],
        json!([11000])
    );
    let o = handle_op("ledger_chunk", &json!({"data":"x\n"})).unwrap();
    assert_eq!(o["fired"][0]["source_key"], json!("ledger::0"));
    // Whitespace pattern is a legitimate substring; padded prev_hash trims.
    let o = handle_op("ledger_chunk", &json!({"data":"a b\nc\n","pattern":" "})).unwrap();
    assert_eq!(o["fired"].as_array().unwrap().len(), 1);
    let hash = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    let o = handle_op(
        "interval_decision",
        &json!({"output":"hello","on_change_only":true,
        "prev_hash":format!(" {hash} ")}),
    )
    .unwrap();
    assert_eq!(o["fire"], json!(false));
    // Non-hash prev_hash counts as changed (preserved).
    let o = handle_op(
        "interval_decision",
        &json!({"output":"hello","on_change_only":true,"prev_hash":"old"}),
    )
    .unwrap();
    assert_eq!(o["fire"], json!(true));
    assert_eq!(
        handle_op("effective", &json!({})).unwrap()["every_secs"],
        json!(30)
    );
}
