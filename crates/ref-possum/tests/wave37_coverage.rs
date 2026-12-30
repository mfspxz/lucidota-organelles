use ref_possum::handle_op;
use serde_json::json;

#[test]
fn unknown_op_not_found() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn unknown_fields_rejected() {
    // Typo'd delta_m / sort_by_score / entity score must not default.
    assert!(handle_op("filter", &json!({"entities": [], "delta": 1})).is_err());
    assert!(handle_op("filter", &json!({"entities": [], "sort_by_scor": false})).is_err());
    assert!(handle_op(
        "filter",
        &json!({"entities": [{"id": "a", "lat": 0, "lon": 0, "scor": 9}]})
    )
    .is_err());
    assert!(handle_op(
        "haversine",
        &json!({"a": [0, 0], "b": [0, 1], "delta_m": 5})
    )
    .is_err());
    assert!(handle_op("filter", &json!([1])).is_err());
}

#[test]
fn caps_enforced() {
    let entities: Vec<_> = (0..100_001)
        .map(|i| json!({"id": format!("e{i}"), "lat": 0, "lon": 0}))
        .collect();
    assert!(handle_op("filter", &json!({"entities": entities})).is_err());
}

#[test]
fn whitespace_id_rejected() {
    assert!(handle_op(
        "filter",
        &json!({"entities": [{"id": "  ", "lat": 0, "lon": 0}]})
    )
    .is_err());
}

#[test]
fn defaults_preserved() {
    // Absent category/score/signature/delta/sort: both kept (empty
    // signature never matches), input order by score tie -> id asc.
    let out = handle_op(
        "filter",
        &json!({"entities": [{"id": "b", "lat": 0, "lon": 0},
                             {"id": "a", "lat": 0, "lon": 0}]}),
    )
    .unwrap();
    assert_eq!(out["kept_ids"], json!(["a", "b"]));
}

#[test]
fn dateline_and_pole_exact() {
    // Across the dateline: 0.2 degrees at the equator.
    let out = handle_op("haversine", &json!({"a": [0, 179.9], "b": [0, -179.9]})).unwrap();
    let d = out["distance_m"].as_f64().unwrap();
    assert!((d - 22238.985328911746).abs() < 1e-6, "{d}");
    // Same pole, different lon: zero.
    let pole = handle_op("haversine", &json!({"a": [90, 0], "b": [90, 180]})).unwrap();
    assert!(pole["distance_m"].as_f64().unwrap().abs() < 1e-6);
}
