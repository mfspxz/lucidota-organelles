use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_geo_point::organelle().handle(&CallContext::new("t", vec![]), &*h, op, input)
}
// NOTE: this crate's defect surface is one class — unknown/typo'd fields
// silently ignored on direct handle (schema not closed either). The five
// defect tests split that class by op/field; no other defect was proven.
#[test]
fn valid_distance_and_bbox_preserved() {
    let d = call("distance", json!({"lat1":0,"lon1":0,"lat2":0,"lon2":1})).unwrap()["meters"]
        .as_f64()
        .unwrap();
    assert!((d - 111194.92664455873).abs() < 1e-6);
    assert_eq!(
        call(
            "in_bbox",
            json!({"lat":5,"lon":5,"min_lat":0,"min_lon":0,"max_lat":10,"max_lon":10})
        )
        .unwrap()["inside"],
        json!(true)
    );
    // degenerate point bbox and -0.0 coordinates remain valid
    assert_eq!(
        call(
            "in_bbox",
            json!({"lat":-0.0,"lon":-0.0,"min_lat":0,"min_lon":0,"max_lat":0,"max_lon":0})
        )
        .unwrap()["inside"],
        json!(true)
    );
}
#[test]
fn distance_unknown_field_rejected() {
    assert!(call(
        "distance",
        json!({"lat1":0,"lon1":0,"lat2":0,"lon2":1,"admin":true})
    )
    .is_err());
}
#[test]
fn distance_typo_field_alongside_correct_rejected() {
    // lat3 typo'd extra coordinate silently dropped before the fix
    assert!(call(
        "distance",
        json!({"lat1":0,"lon1":0,"lat2":0,"lon2":1,"lat3":45})
    )
    .is_err());
    assert!(call(
        "distance",
        json!({"lat1":0,"lon1":0,"lat2":0,"lon2":1,"altitude_m":100})
    )
    .is_err());
}
#[test]
fn distance_units_field_not_silently_ignored() {
    // caller asking for miles got meters with no signal before the fix
    assert!(call(
        "distance",
        json!({"lat1":0,"lon1":0,"lat2":0,"lon2":1,"units":"miles"})
    )
    .is_err());
}
#[test]
fn in_bbox_unknown_field_rejected() {
    assert!(call(
        "in_bbox",
        json!({"lat":5,"lon":5,"min_lat":0,"min_lon":0,"max_lat":10,"max_lon":10,"inclusive":false})
    )
    .is_err());
    assert!(call(
        "in_bbox",
        json!({"lat":5,"lon":5,"min_lat":0,"min_lon":0,"max_lat":10,"max_lon":10,"max_latt":99})
    )
    .is_err());
}
#[test]
fn manifest_schemas_are_closed() {
    let m = ref_geo_point::organelle().manifest();
    assert_eq!(m.contracts.len(), 2);
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
    }
}
