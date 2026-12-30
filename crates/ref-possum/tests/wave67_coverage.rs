//! Wave67: closed schemas, padded ids, sort_by_score parsed first, pair budget.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_possum::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let d = handle_op("haversine", &json!({"a":[0,0],"b":[0,1]})).unwrap();
    let dist = d["distance_m"].as_f64().unwrap();
    assert!((dist - 111194.9266).abs() < 0.01, "{dist}");
    let f = handle_op(
        "filter",
        &json!({"entities":[
        {"id":"a","lat":49.0,"lon":-123.0,"category":"cafe","score":1},
        {"id":"b","lat":49.0,"lon":-123.0,"category":"cafe","score":2}]}),
    )
    .unwrap();
    assert_eq!(f["kept_ids"], json!(["b"]));
    assert_eq!(f["n_in"], 2);
}
#[test]
fn schema_closed_optionals_declared() {
    let want: [(&str, &[&str]); 2] = [
        ("haversine", &["a", "b"]),
        ("filter", &["entities", "delta_m", "sort_by_score"]),
    ];
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        for f in want.iter().find(|(op, _)| *op == c.op).unwrap().1 {
            assert!(
                c.input_schema["properties"].get(f).is_some(),
                "{} {f}",
                c.op
            );
        }
        if c.op == "filter" {
            assert_eq!(c.input_schema["properties"]["entities"]["maxItems"], 100000);
            let item = &c.input_schema["properties"]["entities"]["items"];
            assert_eq!(item["additionalProperties"], false);
            for f in ["id", "lat", "lon", "category", "score", "address_signature"] {
                assert!(item["properties"].get(f).is_some(), "entity {f}");
            }
        }
    }
}
#[test]
fn padded_entity_id_rejected() {
    assert!(handle_op(
        "filter",
        &json!({"entities":[
        {"id":" a ","lat":0,"lon":0},{"id":"a","lat":10,"lon":10}]})
    )
    .is_err());
    assert!(handle_op(
        "filter",
        &json!({"entities":[
        {"id":" a","lat":0,"lon":0}]})
    )
    .is_err());
}
#[test]
fn mistyped_sort_by_score_not_masked() {
    let e = handle_op("filter", &json!({"entities":"x","sort_by_score":"y"})).unwrap_err();
    assert!(e.message.contains("sort_by_score"), "{}", e.message);
}
#[test]
fn quadratic_pair_work_budgeted() {
    // 8000 same-category entities all kept: ~32M pair checks uncapped.
    let entities: Vec<_> = (0..8000)
        .map(|i| {
            json!({
        "id": format!("e{i}"), "lat": -40.0 + i as f64 * 0.01, "lon": 0,
        "category": "cafe", "score": 0})
        })
        .collect();
    let e = handle_op("filter", &json!({"entities": entities})).unwrap_err();
    assert!(e.message.contains("budget"), "{}", e.message);
}
#[test]
fn guard_empty_and_uncategorised_never_duplicate() {
    let f = handle_op("filter", &json!({"entities":[]})).unwrap();
    assert_eq!(f, json!({"kept_ids":[],"n_in":0,"n_kept":0}));
    let f = handle_op(
        "filter",
        &json!({"entities":[
        {"id":"a","lat":0,"lon":0},{"id":"b","lat":0,"lon":0}]}),
    )
    .unwrap();
    assert_eq!(f["n_kept"], 2);
    assert!(handle_op("filter", &json!({"entities":[],"delta_m":-1})).is_err());
}
