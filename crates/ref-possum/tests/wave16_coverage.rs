use ref_possum::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}

#[test]
fn haversine_exact() {
    let same = handle_op("haversine", &json!({"a": [49, -123], "b": [49, -123]})).unwrap();
    approx(same["distance_m"].as_f64().unwrap(), 0.0);
    // One degree at the equator / meridian: R * pi / 180.
    let lon = handle_op("haversine", &json!({"a": [0, 0], "b": [0, 1]})).unwrap();
    approx(lon["distance_m"].as_f64().unwrap(), 111194.92664455873);
    let lat = handle_op("haversine", &json!({"a": [0, 0], "b": [1, 0]})).unwrap();
    approx(lat["distance_m"].as_f64().unwrap(), 111194.92664455873);
    // Antipodal and pole-to-pole: pi * R. Boundary lat/lon are valid.
    let anti = handle_op("haversine", &json!({"a": [0, 0], "b": [0, 180]})).unwrap();
    approx(anti["distance_m"].as_f64().unwrap(), 20015086.79602057);
    let poles = handle_op("haversine", &json!({"a": [90, 0], "b": [-90, 0]})).unwrap();
    approx(poles["distance_m"].as_f64().unwrap(), 20015086.79602057);
}

#[test]
fn filter_exact() {
    // Default delta 75m: b is 55.6m from a, same category -> suppressed;
    // c is 111.2m from a -> kept; d is near a but a different category.
    let out = handle_op(
        "filter",
        &json!({"entities": [
            {"id": "a", "lat": 0, "lon": 0, "category": "cafe", "score": 10},
            {"id": "b", "lat": 0, "lon": 0.0005, "category": "cafe", "score": 9},
            {"id": "c", "lat": 0, "lon": 0.001, "category": "cafe", "score": 8},
            {"id": "d", "lat": 0, "lon": 0.0005, "category": "park", "score": 7}
        ]}),
    )
    .unwrap();
    assert_eq!(out["kept_ids"], json!(["a", "c", "d"]));
    assert_eq!(out["n_in"], json!(4));
    assert_eq!(out["n_kept"], json!(3));
    let empty = handle_op("filter", &json!({"entities": []})).unwrap();
    assert_eq!(empty["kept_ids"], json!([]));
    assert_eq!(empty["n_in"], json!(0));
}

#[test]
fn filter_order_delta_exact() {
    // sort_by_score=false: input order decides, low score first suppresses.
    let unsorted = handle_op(
        "filter",
        &json!({"sort_by_score": false, "entities": [
            {"id": "low", "lat": 0, "lon": 0, "category": "cafe", "score": 1},
            {"id": "high", "lat": 0, "lon": 0.0005, "category": "cafe", "score": 99}
        ]}),
    )
    .unwrap();
    assert_eq!(unsorted["kept_ids"], json!(["low"]));
    // Score ties break by id ascending.
    let tie = handle_op(
        "filter",
        &json!({"entities": [
            {"id": "b", "lat": 0, "lon": 0, "category": "cafe", "score": 5},
            {"id": "a", "lat": 10, "lon": 10, "category": "cafe", "score": 5}
        ]}),
    )
    .unwrap();
    assert_eq!(tie["kept_ids"], json!(["a", "b"]));
    // Delta boundary is <= : delta exactly the a-b distance suppresses.
    let d = ref_possum::haversine_m((0.0, 0.0), (0.0, 0.001));
    let boundary = handle_op(
        "filter",
        &json!({"delta_m": d, "entities": [
            {"id": "a", "lat": 0, "lon": 0, "category": "cafe", "score": 2},
            {"id": "b", "lat": 0, "lon": 0.001, "category": "cafe", "score": 1}
        ]}),
    )
    .unwrap();
    assert_eq!(boundary["kept_ids"], json!(["a"]));
    // Same address signature suppresses across categories; same category
    // suppresses across signatures.
    let sig = handle_op(
        "filter",
        &json!({"entities": [
            {"id": "a", "lat": 0, "lon": 0, "category": "cafe", "score": 3,
             "address_signature": " 1 Main St "},
            {"id": "b", "lat": 0, "lon": 0.0005, "category": "park", "score": 2,
             "address_signature": "1 main st"},
            {"id": "c", "lat": 0, "lon": 0.0005, "category": "cafe", "score": 1,
             "address_signature": "9 Other St"}
        ]}),
    )
    .unwrap();
    assert_eq!(sig["kept_ids"], json!(["a"]));
}

#[test]
fn filter_empty_category_exact() {
    // Missing category/signature must not match another missing one:
    // nearby uncategorised entities are not near-duplicates of each other.
    let out = handle_op(
        "filter",
        &json!({"entities": [
            {"id": "a", "lat": 0, "lon": 0, "score": 10},
            {"id": "b", "lat": 0, "lon": 0.0005, "score": 9},
            {"id": "c", "lat": 0, "lon": 0.0005, "category": "", "score": 8}
        ]}),
    )
    .unwrap();
    assert_eq!(out["kept_ids"], json!(["a", "b", "c"]));
    assert_eq!(out["n_kept"], json!(3));
}

#[test]
fn haversine_malformed_rejected() {
    for bad in [
        json!({"a": [91, 0], "b": [0, 0]}),
        json!({"a": [-91, 0], "b": [0, 0]}),
        json!({"a": [0, 181], "b": [0, 0]}),
        json!({"a": [0, -181], "b": [0, 0]}),
        json!({"a": [0, 0], "b": [91, 0]}),
        json!({"a": [0], "b": [0, 0]}),
        json!({"a": [0, "1"], "b": [0, 0]}),
        json!({"b": [0, 0]}),
        json!({"a": [0, 0]}),
    ] {
        assert!(handle_op("haversine", &bad).is_err(), "{bad}");
    }
}

#[test]
fn filter_malformed_rejected() {
    let one = |extra: serde_json::Value| {
        let mut e = json!({"id": "a", "lat": 0, "lon": 0, "category": "cafe"});
        e.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json!({"entities": [e]})
    };
    for bad in [
        json!({"delta_m": -1, "entities": []}),
        json!({"delta_m": "75", "entities": []}),
        json!({"entities": {}}),
        json!({}),
        json!({"entities": [7]}),
        json!({"entities": [{"id": "", "lat": 0, "lon": 0}]}),
        json!({"entities": [{"id": 7, "lat": 0, "lon": 0}]}),
        json!({"entities": [{"lat": 0, "lon": 0}]}),
        json!({"entities": [
            {"id": "a", "lat": 0, "lon": 0},
            {"id": "a", "lat": 10, "lon": 10}]}),
        one(json!({"lat": 91})),
        one(json!({"lon": 181})),
        one(json!({"category": 7})),
        one(json!({"address_signature": 7})),
        one(json!({"score": "1"})),
        json!({"sort_by_score": "yes", "entities": []}),
        json!({"sort_by_score": 1, "entities": []}),
    ] {
        assert!(handle_op("filter", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
