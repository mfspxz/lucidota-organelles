// Wave125: ref-geo-point 22 -> 28. 1 valid + 1 guard + 4 defect.
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_geo_point::organelle().handle(&CallContext::new("t", vec![]), &*h, op, input)
}
fn bbox(lat: f64, lon: f64, min_lat: f64, min_lon: f64, max_lat: f64, max_lon: f64) -> Value {
    call(
        "in_bbox",
        json!({"lat":lat,"lon":lon,"min_lat":min_lat,"min_lon":min_lon,
        "max_lat":max_lat,"max_lon":max_lon}),
    )
    .unwrap()["inside"]
        .clone()
}
#[test]
fn valid_distance_and_bbox_preserved_wave125() {
    let d = call("distance", json!({"lat1":0,"lon1":0,"lat2":0,"lon2":1})).unwrap()["meters"]
        .as_f64()
        .unwrap();
    assert!((d - 111194.92664455873).abs() < 1e-6);
    assert_eq!(bbox(0.0, 175.0, -10.0, 170.0, 10.0, -170.0), json!(true));
    assert_eq!(bbox(90.0, 0.0, 80.0, 170.0, 90.0, 180.0), json!(true));
}
#[test]
fn guard_wrap_pole_and_boundaries_wave125() {
    // Longitude wrap: 179 to -179 is 2 degrees, not 358.
    let d = call(
        "distance",
        json!({"lat1":0,"lon1":179,"lat2":0,"lon2":-179}),
    )
    .unwrap()["meters"]
        .as_f64()
        .unwrap();
    assert!((d - 222389.85328911747).abs() < 1e-6, "{d}");
    // Same pole, different longitudes: ~zero.
    let d = call("distance", json!({"lat1":90,"lon1":0,"lat2":90,"lon2":180})).unwrap()["meters"]
        .as_f64()
        .unwrap();
    assert!(d < 1e-6, "{d}");
    // Exact coordinate boundaries accepted, epsilon outside rejected.
    assert!(call(
        "distance",
        json!({"lat1":90,"lon1":180,"lat2":-90,"lon2":-180})
    )
    .is_ok());
    assert!(call(
        "distance",
        json!({"lat1":90.0000001,"lon1":0,"lat2":0,"lon2":0})
    )
    .is_err());
}
#[test]
fn defect_unknown_op_echo_extended_invisible() {
    let e = call(
        &format!("distance\u{fe0f}\u{202e}{}", "x".repeat(5000)),
        json!({}),
    )
    .unwrap_err();
    assert!(
        !e.message.contains('\u{fe0f}') && !e.message.contains('\u{202e}'),
        "{:?}",
        e.message
    );
    assert!(
        e.message.contains('\u{2026}'),
        "truncation unmarked: {:?}",
        e.message
    );
}
#[test]
fn defect_unknown_field_echo_extended_invisible() {
    let mut input = json!({"lat1":0,"lon1":0,"lat2":0,"lon2":1});
    input
        .as_object_mut()
        .unwrap()
        .insert(format!("units\u{115f}{}", "k".repeat(5000)), json!("miles"));
    let e = call("distance", input).unwrap_err();
    assert!(!e.message.contains('\u{115f}'), "{:?}", e.message);
    assert!(
        e.message.contains('\u{2026}'),
        "truncation unmarked: {:?}",
        e.message
    );
}
#[test]
fn defect_caller_errors_rejected_and_distinct() {
    // Caller-input errors were `failed`; missing/mistyped/out-of-range collapsed.
    let e = call("distance", json!({"lon1":0,"lat2":0,"lon2":1})).unwrap_err();
    assert_eq!(e.code, "rejected");
    assert!(e.message.contains("missing"), "{}", e.message);
    let e = call("distance", json!({"lat1":"0","lon1":0,"lat2":0,"lon2":1})).unwrap_err();
    assert_eq!(e.code, "rejected");
    assert!(e.message.contains("number"), "{}", e.message);
    let e = call("distance", json!({"lat1":91,"lon1":0,"lat2":0,"lon2":1})).unwrap_err();
    assert_eq!(e.code, "rejected");
    assert!(e.message.contains("[-90"), "{}", e.message);
    let e = call("distance", json!([0, 0, 0, 1])).unwrap_err();
    assert_eq!(e.code, "rejected");
    assert!(e.message.contains("object"), "{}", e.message);
    let e = call(
        "in_bbox",
        json!({"lat":5,"lon":5,"min_lat":10,"min_lon":0,
        "max_lat":0,"max_lon":10}),
    )
    .unwrap_err();
    assert_eq!(e.code, "rejected", "{}", e.message);
    let mut input = json!({"lat1":0,"lon1":0,"lat2":0,"lon2":1,"units":"miles"});
    let e = call("distance", input.clone()).unwrap_err();
    assert_eq!(e.code, "rejected", "{}", e.message);
    input.as_object_mut().unwrap().remove("units");
    assert!(call("distance", input).is_ok());
}
#[test]
fn defect_manifest_schema_handler_alignment() {
    let m = ref_geo_point::organelle().manifest();
    let mj = serde_json::to_value(&m).unwrap();
    for c in mj["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{} {c}", c["op"]);
        assert_eq!(c["input_schema"]["additionalProperties"], json!(false));
    }
    let d = &mj["contracts"][0]["input_schema"];
    assert_eq!(d["properties"]["lat1"]["minimum"], json!(-90.0));
    assert_eq!(d["properties"]["lon1"]["maximum"], json!(180.0));
    assert!(
        d["description"]
            .as_str()
            .unwrap_or("")
            .contains("antimeridian")
            || mj["contracts"][1]["description"]
                .as_str()
                .unwrap_or("")
                .contains("antimeridian"),
        "{mj}"
    );
}
