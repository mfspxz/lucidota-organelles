use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_geo_point::organelle().handle(&CallContext::new("t", vec![]), &*h, op, input)
}
#[test]
fn exact_distances() {
    let d = call("distance", json!({"lat1":0,"lon1":0,"lat2":0,"lon2":1})).unwrap()["meters"]
        .as_f64()
        .unwrap();
    assert!((d - 111194.92664455873).abs() < 1e-6, "{d}");
    let anti = call("distance", json!({"lat1":0,"lon1":0,"lat2":0,"lon2":180})).unwrap()["meters"]
        .as_f64()
        .unwrap();
    assert!(
        (anti - std::f64::consts::PI * 6_371_000.0).abs() < 1e-6,
        "{anti}"
    );
    let poles = call("distance", json!({"lat1":90,"lon1":0,"lat2":-90,"lon2":0})).unwrap()
        ["meters"]
        .as_f64()
        .unwrap();
    assert!((poles - anti).abs() < 1e-6, "{poles}");
    // symmetry
    let a = call(
        "distance",
        json!({"lat1":49.28,"lon1":-123.12,"lat2":40.0,"lon2":-74.0}),
    )
    .unwrap()["meters"]
        .as_f64()
        .unwrap();
    let b = call(
        "distance",
        json!({"lat1":40.0,"lon1":-74.0,"lat2":49.28,"lon2":-123.12}),
    )
    .unwrap()["meters"]
        .as_f64()
        .unwrap();
    assert!((a - b).abs() < 1e-6);
}
#[test]
fn antipodal_never_nan() {
    for (la, lo) in [(10.0, 20.0), (33.3, -44.4), (-71.0, 179.0), (0.1, 0.2)] {
        let la2 = -la;
        let lo2 = if lo > 0.0 { lo - 180.0 } else { lo + 180.0 };
        let d = call(
            "distance",
            json!({"lat1":la,"lon1":lo,"lat2":la2,"lon2":lo2}),
        )
        .unwrap()["meters"]
            .as_f64()
            .unwrap();
        assert!(d.is_finite(), "{la},{lo} -> {d}");
        assert!((d - std::f64::consts::PI * 6_371_000.0).abs() < 1.0, "{d}");
    }
}
#[test]
fn missing_or_mistyped_coords_rejected() {
    for i in [
        json!({"lon1":0,"lat2":0,"lon2":1}),
        json!({"lat1":"0","lon1":0,"lat2":0,"lon2":1}),
        json!({"lat1":null,"lon1":0,"lat2":0,"lon2":1}),
        json!({"lat1":true,"lon1":0,"lat2":0,"lon2":1}),
    ] {
        assert!(call("distance", i.clone()).is_err(), "{i}");
    }
    assert!(call(
        "in_bbox",
        json!({"lat":0,"lon":0,"min_lat":-1,"min_lon":-1,"max_lat":1})
    )
    .is_err());
}
#[test]
fn out_of_range_direct_rejected() {
    for i in [
        json!({"lat1":90.0001,"lon1":0,"lat2":0,"lon2":0}),
        json!({"lat1":0,"lon1":180.0001,"lat2":0,"lon2":0}),
        json!({"lat1":0,"lon1":0,"lat2":-91,"lon2":0}),
    ] {
        assert!(call("distance", i.clone()).is_err(), "{i}");
    }
    // boundary values valid
    assert!(call(
        "distance",
        json!({"lat1":90,"lon1":180,"lat2":-90,"lon2":-180})
    )
    .is_ok());
}
#[test]
fn bbox_boundary_and_inverted() {
    let bb = |lat: f64, lon: f64| {
        call(
            "in_bbox",
            json!({"lat":lat,"lon":lon,"min_lat":0,"min_lon":0,"max_lat":10,"max_lon":10}),
        )
        .unwrap()["inside"]
            .clone()
    };
    assert_eq!(bb(0.0, 0.0), json!(true));
    assert_eq!(bb(10.0, 10.0), json!(true));
    assert_eq!(bb(10.0001, 5.0), json!(false));
    assert!(
        call(
            "in_bbox",
            json!({"lat":5,"lon":5,"min_lat":10,"min_lon":0,"max_lat":0,"max_lon":10})
        )
        .is_err(),
        "inverted lat"
    );
    // Wave90: min_lon > max_lon is an antimeridian-crossing box
    // (this assertion previously encoded the rejection defect);
    // lon 5 is outside the crossing box [10, 360-0].
    assert_eq!(
        call(
            "in_bbox",
            json!({"lat":5,"lon":5,"min_lat":0,"min_lon":10,"max_lat":10,"max_lon":0})
        )
        .unwrap()["inside"],
        json!(false)
    );
}
#[test]
fn unknown_op_not_found() {
    let e = call("nope", json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
