//! Wave161: ref-geo-point 28 -> 34. 1 guard + 5 defect (HOLD Jan1).
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_geo_point::organelle().handle(&CallContext::new("t", vec![]), &*h, op, input)
}
#[test]
fn valid_semantics_preserved_wave161() {
    let d = call("distance", json!({"lat1":0,"lon1":0,"lat2":0,"lon2":1})).unwrap()["meters"]
        .as_f64()
        .unwrap();
    assert!((d - 111194.92664455873).abs() < 1e-6);
    let inside = call(
        "in_bbox",
        json!({"lat":0,"lon":175,"min_lat":-10,"min_lon":170,"max_lat":10,"max_lon":-170}),
    )
    .unwrap();
    assert_eq!(inside["inside"], json!(true));
    // Same pole, different longitudes: ~zero.
    let d = call("distance", json!({"lat1":90,"lon1":0,"lat2":90,"lon2":180})).unwrap()["meters"]
        .as_f64()
        .unwrap();
    assert!(d < 0.001, "{d}");
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    for bad in ['\u{17b4}', '\u{2028}', '\u{206a}', '\u{e0100}', '\u{2800}'] {
        let e = call(
            &format!("distance{bad}{}", "x".repeat(200)),
            json!({"lat1":0,"lon1":0,"lat2":0,"lon2":1}),
        )
        .unwrap_err();
        assert!(
            !e.message.contains(bad) && e.message.contains('\u{2026}'),
            "{bad:?} {:?}",
            e.message
        );
        let mut input = serde_json::Map::new();
        for (k, v) in [("lat1", 0), ("lon1", 0), ("lat2", 0), ("lon2", 1)] {
            input.insert(k.into(), json!(v));
        }
        input.insert(format!("units{bad}{}", "y".repeat(200)), json!(true));
        let e = call("distance", Value::Object(input)).unwrap_err();
        assert!(
            !e.message.contains(bad)
                && e.message.contains('\u{2026}')
                && e.message.contains("boolean"),
            "{bad:?} {:?}",
            e.message
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = call("distance", json!({"lon1":0,"lat2":0,"lon2":1}))
        .unwrap_err()
        .message;
    assert!(m.contains("lat1") && m.contains("missing"), "{m}");
    for (v, word) in [
        (json!(null), "null"),
        (json!("49"), "string"),
        (json!(true), "boolean"),
        (json!([]), "array"),
        (json!({}), "object"),
    ] {
        let m = call("distance", json!({"lat1":v,"lon1":0,"lat2":0,"lon2":1}))
            .unwrap_err()
            .message;
        assert!(m.contains("lat1") && m.contains(word), "{m} vs {word}");
    }
    // Out-of-range stays its own class.
    let m = call("distance", json!({"lat1":91,"lon1":0,"lat2":0,"lon2":1}))
        .unwrap_err()
        .message;
    assert!(m.contains("lat1") && m.contains("[-90"), "{m}");
}
#[test]
fn non_object_and_core_coord_shapes() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let m = call("distance", v).unwrap_err().message;
        assert!(m.contains(word), "{m} vs {word}");
    }
    // Antipodes: half the circumference, no NaN from asin(>1).
    let d = call("distance", json!({"lat1":0,"lon1":0,"lat2":0,"lon2":180})).unwrap()["meters"]
        .as_f64()
        .unwrap();
    assert!((d - std::f64::consts::PI * 6_371_000.0).abs() < 1e-3, "{d}");
    let m = call(
        "in_bbox",
        json!({"lat":0,"lon":0,"min_lat":10,"min_lon":0,"max_lat":-10,"max_lon":10}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("min_lat"), "{m}");
}
#[test]
fn defect_manifest_description() {
    let m = serde_json::to_value(ref_geo_point::organelle().manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
        assert!(
            c["description"]
                .as_str()
                .unwrap_or("")
                .contains("invisible"),
            "{c}"
        );
    }
    assert!(
        m["description"]
            .as_str()
            .unwrap_or("")
            .contains("invisible"),
        "{m}"
    );
}
#[test]
fn defect_unknown_field_value_shape() {
    let e = call(
        "distance",
        json!({"lat1":0,"lon1":0,"lat2":0,"lon2":1,"units":"miles"}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("units") && e.message.contains("string"),
        "{:?}",
        e.message
    );
    let e = call(
        "distance",
        json!({"lat1":0,"lon1":0,"lat2":0,"lon2":1,"extra":null}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("extra") && e.message.contains("null"),
        "{:?}",
        e.message
    );
}
