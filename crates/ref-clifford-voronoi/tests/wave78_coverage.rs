use ref_clifford_voronoi::{handle_op, manifest};
use serde_json::json;
fn mv(c: serde_json::Value) -> serde_json::Value {
    json!({"n": 2, "components": c})
}
#[test]
fn valid_semantics_preserved78() {
    // Absent grade defaults to 1; empty components = zero multivector.
    let out = handle_op(
        "product",
        &json!({"a": mv(json!([[[], 2.0], [[1], 3.0]])), "b": mv(json!([[[2], 1.0]]))}),
    )
    .unwrap();
    assert_eq!(out["grade_a"]["components"], json!([[[1], 3.0]]));
    let out = handle_op("distance", &json!({"point": [0, 0], "seeds": [[3, 4]]})).unwrap();
    assert_eq!(out["distances"], json!([5.0]));
}
#[test]
fn manifest_schemas_closed78() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("product", vec!["a", "b", "grade"]),
        ("distance", vec!["point", "seeds"]),
        ("partition", vec!["points", "seeds"]),
        ("rotate", vec!["v", "target", "angle"]),
    ];
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let (_, keys) = want
            .iter()
            .find(|(op, _)| *op == c["op"].as_str().unwrap())
            .unwrap();
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn exact_integer_and_echo78() {
    // Integers beyond 2^53 rounded through as_f64 (coef/point/angle).
    let big = 9007199254740993u64;
    assert!(handle_op(
        "product",
        &json!({"a": mv(json!([[[1], big]])), "b": mv(json!([[[1], 1.0]]))})
    )
    .is_err());
    assert!(handle_op("distance", &json!({"point": [big, 0], "seeds": [[0, 0]]})).is_err());
    assert!(handle_op(
        "rotate",
        &json!({"v": [1, 0], "target": [0, 1], "angle": big})
    )
    .is_err());
    let mut i = json!({"point": [0, 0], "seeds": [[0, 0]]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("distance", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order78() {
    // Mistyped grade masked by malformed a.
    let e = handle_op(
        "product",
        &json!({"a": "x", "b": mv(json!([[[1], 1.0]])), "grade": "2"}),
    )
    .unwrap_err();
    assert!(e.message.contains("grade"), "{}", e.message);
    // Seeds shape cap masked by a mistyped first seed (conversion first).
    let mut seeds: Vec<serde_json::Value> = vec![json!("x")];
    seeds.extend((0..100_000).map(|_| json!([0, 0])));
    let e = handle_op("distance", &json!({"point": [0, 0], "seeds": seeds})).unwrap_err();
    assert!(e.message.contains("seeds"), "{}", e.message);
    // Partition caps masked by a mistyped first point.
    let mut points: Vec<serde_json::Value> = vec![json!("x")];
    points.extend((0..100_000).map(|_| json!([0, 0])));
    let e = handle_op("partition", &json!({"points": points, "seeds": [[0, 0]]})).unwrap_err();
    assert!(e.message.contains("caps"), "{}", e.message);
}
#[test]
fn distance_overflow78() {
    // diff^2 overflowed although the distance itself is finite (1e308).
    let out = handle_op(
        "distance",
        &json!({"point": [1e308, 0], "seeds": [[0, 0], [1e308, 0]]}),
    )
    .unwrap();
    assert_eq!(out["distances"][0].as_f64().unwrap(), 1e308);
    assert_eq!(out["nearest"], 1);
    // Both distances overflowed to inf and tied to the first seed;
    // true nearest is the second (1e308 < 2e308).
    let out = handle_op(
        "partition",
        &json!({"points": [[1e308, 0]], "seeds": [[-1e308, 0], [0, 0]]}),
    )
    .unwrap();
    assert_eq!(out["regions"][1].as_array().unwrap().len(), 1);
    assert_eq!(out["regions"][0].as_array().unwrap().len(), 0);
    // Genuine overflow (distance 2e308) still rejected in distance op.
    assert!(handle_op(
        "distance",
        &json!({"point": [1e308, 0], "seeds": [[-1e308, 0]]})
    )
    .is_err());
}
#[test]
fn guard_property78() {
    // Rotation preserves length; distance symmetric and tie-first.
    let r = handle_op(
        "rotate",
        &json!({"v": [3, 4], "target": [0, 1], "angle": 0.7}),
    )
    .unwrap();
    let (x, y) = (
        r["rotated"][0].as_f64().unwrap(),
        r["rotated"][1].as_f64().unwrap(),
    );
    assert!(((x * x + y * y).sqrt() - 5.0).abs() < 1e-12);
    let tie = handle_op(
        "distance",
        &json!({"point": [0, 0], "seeds": [[1, 0], [-1, 0]]}),
    )
    .unwrap();
    assert_eq!(tie["nearest"], 0);
}
