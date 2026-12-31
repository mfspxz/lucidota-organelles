use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_geo_point::organelle().handle(&CallContext::new("t", vec![]), &*h, op, input)
}
fn bbox(lat: f64, lon: f64, min_lat: f64, min_lon: f64, max_lat: f64, max_lon: f64) -> Value {
    call("in_bbox", json!({"lat":lat,"lon":lon,"min_lat":min_lat,"min_lon":min_lon,"max_lat":max_lat,"max_lon":max_lon})).unwrap()["inside"].clone()
}
#[test]
fn valid_distance_and_bbox_preserved() {
    let d = call("distance", json!({"lat1":0,"lon1":0,"lat2":0,"lon2":1})).unwrap()["meters"]
        .as_f64()
        .unwrap();
    assert!((d - 111194.92664455873).abs() < 1e-6);
    assert_eq!(bbox(5.0, 5.0, 0.0, 0.0, 10.0, 10.0), json!(true));
    assert_eq!(bbox(5.0, 15.0, 0.0, 0.0, 10.0, 10.0), json!(false));
}
#[test]
fn unknown_op_echo_bounded_masked() {
    let op = format!("{}\nINJECT", "x".repeat(5000));
    let e = call(&op, json!({})).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    assert!(!e.message.contains('\n'));
}
#[test]
fn unknown_field_echo_bounded_masked() {
    let mut input = json!({"lat1":0,"lon1":0,"lat2":0,"lon2":1});
    input
        .as_object_mut()
        .unwrap()
        .insert(format!("{}\u{7}", "k".repeat(5000)), json!(true));
    let e = call("distance", input).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    assert!(!e.message.contains('\u{7}'));
}
#[test]
fn antimeridian_crossing_bbox() {
    // min_lon > max_lon is a box crossing the antimeridian, not an error.
    assert_eq!(bbox(0.0, 175.0, -10.0, 170.0, 10.0, -170.0), json!(true));
    assert_eq!(bbox(0.0, -175.0, -10.0, 170.0, 10.0, -170.0), json!(true));
    assert_eq!(bbox(0.0, 180.0, -10.0, 170.0, 10.0, -170.0), json!(true));
    assert_eq!(bbox(0.0, 0.0, -10.0, 170.0, 10.0, -170.0), json!(false));
    // Inverted latitude remains an error.
    assert!(call(
        "in_bbox",
        json!({"lat":5,"lon":5,"min_lat":10,"min_lon":0,"max_lat":0,"max_lon":10})
    )
    .is_err());
}
#[test]
fn antimeridian_longitude_equivalence() {
    // -180 and 180 are the same meridian.
    assert_eq!(bbox(0.0, -180.0, -10.0, 170.0, 10.0, 180.0), json!(true));
    assert_eq!(bbox(0.0, 180.0, -10.0, -180.0, 10.0, -170.0), json!(true));
    assert_eq!(bbox(0.0, -179.0, -10.0, 170.0, 10.0, 180.0), json!(false));
}
#[test]
fn pole_longitude_equivalence() {
    // At a pole every longitude is the same point.
    assert_eq!(bbox(90.0, 0.0, 80.0, 170.0, 90.0, 180.0), json!(true));
    assert_eq!(bbox(-90.0, 0.0, -90.0, 170.0, -80.0, 180.0), json!(true));
    assert_eq!(bbox(89.0, 0.0, 80.0, 170.0, 90.0, 180.0), json!(false));
}
