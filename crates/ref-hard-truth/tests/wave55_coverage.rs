use ref_hard_truth::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let r = handle_op("softmax", &json!({"scores":[1.0,2.0,3.0]})).unwrap();
    let p: Vec<f64> = r["probabilities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    assert!((p.iter().sum::<f64>() - 1.0).abs() < 1e-9);
    assert_eq!(
        handle_op("softmax", &json!({"scores":[]})).unwrap()["probabilities"],
        json!([])
    );
    // garbage / empty parse inputs still null (pre-existing)
    assert!(handle_op("parse_vector", &json!({"text":"not,numbers"})).unwrap()["vector"].is_null());
    assert!(handle_op("parse_vector", &json!({"text":""})).unwrap()["vector"].is_null());
    assert!(handle_op("parse_iso", &json!({"text":""})).unwrap()["epoch"].is_null());
    assert_eq!(
        handle_op("parse_iso", &json!({"text":"1970-01-01T00:00:00Z"})).unwrap()["epoch"],
        json!(0.0)
    );
    assert_eq!(
        handle_op("parse_iso", &json!({"text":"2024-02-29"})).unwrap()["epoch"]
            .as_f64()
            .unwrap(),
        1709164800.0
    );
    // absent dim defaults 96; small dim with short text preserved
    assert_eq!(
        handle_op("stylometry", &json!({"text":"the quick brown fox jumps"})).unwrap()["features"]
            .as_array()
            .unwrap()
            .len(),
        96
    );
    assert_eq!(
        handle_op("stylometry", &json!({"text":"hi","dim":8})).unwrap()["features"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
    // identical proper LSM vectors score 1
    let v = json!({"pronoun":0.1,"article":0.05});
    assert!(
        (handle_op("lsm_score", &json!({"a":v,"b":v})).unwrap()["score"]
            .as_f64()
            .unwrap()
            - 1.0)
            .abs()
            < 1e-6
    );
    // train_hinge absent epochs defaults; valid samples train
    let out = handle_op("train_hinge", &json!({"samples":[
        {"text":"the quick brown fox","label":"a"},{"text":"lazy dogs sleep all day","label":"b"}]})).unwrap();
    assert_eq!(out["labels"], json!(["a", "b"]));
    assert_eq!(
        handle_op("words", &json!({"text":"the quick"})).unwrap()["words"],
        json!(["the", "quick"])
    );
}
#[test]
fn unknown_op_not_found_and_unknown_fields() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    for (op, bad) in [
        ("words", json!({"text":"hi there","dim":96})),
        ("softmax", json!({"scores":[1.0],"temperature":2})),
        ("stylometry", json!({"text":"hi there friend","dims":96})),
        ("train_hinge", json!({"samples":[],"epoch":5})),
        ("parse_iso", json!({"text":"1970-01-01","tz":"UTC"})),
        ("lsm_score", json!({"a":{},"b":{},"weights":{}})),
    ] {
        assert!(handle_op(op, &bad).is_err(), "{op} {bad}");
    }
}
#[test]
fn lsm_score_mistyped_vacuous_and_range() {
    for bad in [
        json!({}),
        json!({"a":{"pronoun":0.1}}),
        json!({"a":"x","b":{}}),
        json!({"a":{"pronoun":"0.1"},"b":{"pronoun":0.1}}),
        json!({"a":{"pronoun":null},"b":{"pronoun":0.1}}),
        json!({"a":{"unknown_cat":0.5},"b":{"unknown_cat":0.5}}),
        json!({"a":{"pronoun":-0.5},"b":{"pronoun":0.1}}),
        json!({"a":{"pronoun":1.5},"b":{"pronoun":0.1}}),
        json!({"a":{"pronoun":0.1},"b":{"article":0.1}}),
    ] {
        assert!(handle_op("lsm_score", &bad).is_err(), "{bad}");
    }
}
#[test]
fn stylometry_dim_mistyped_and_unbounded() {
    for bad in [
        json!({"text":"the quick brown fox","dim":"96"}),
        json!({"text":"the quick brown fox","dim":96.5}),
        json!({"text":"the quick brown fox","dim":null}),
        json!({"text":"the quick brown fox","dim":0}),
        json!({"text":"the quick brown fox","dim":-1}),
        json!({"text":"the quick brown fox","dim":100001}),
    ] {
        assert!(handle_op("stylometry", &bad).is_err(), "{bad}");
    }
}
#[test]
fn train_hinge_mistyped_and_unbounded() {
    let good =
        json!([{"text":"the quick brown fox","label":"a"},{"text":"lazy dogs sleep","label":"b"}]);
    for bad in [
        json!({"samples":good,"epochs":"5"}),
        json!({"samples":good,"epochs":-1}),
        json!({"samples":good,"epochs":100001}),
        json!({"samples":[{"text":"hi there","label":1},{"text":"yo there","label":"b"}]}),
        json!({"samples":[{"label":"a"},{"text":"yo there","label":"b"}]}),
        json!({"samples":[{"text":"hi there"},{"text":"yo there","label":"b"}]}),
        json!({"samples":[{"text":"hi there","label":" a"},{"text":"yo there","label":"b"}]}),
        json!({"samples":[{"text":"hi there","label":""},{"text":"yo there","label":"b"}]}),
        json!({"samples":[{"text":"hi there","label":"a","weight":2},{"text":"yo there","label":"b"}]}),
        json!({"samples":[]}),
    ] {
        assert!(handle_op("train_hinge", &bad).is_err(), "{bad}");
    }
}
#[test]
fn parse_nonfinite_and_invalid_date_and_caps() {
    // inf/NaN parsed as f64 then serialized as JSON null entries
    for t in ["inf,1", "NaN,1", "1e999,1", "[inf]"] {
        let r = handle_op("parse_vector", &json!({"text":t})).unwrap();
        assert!(r["vector"].is_null(), "{t} -> {r}");
    }
    // invalid calendar/time/offset silently shifted epoch
    for t in [
        "2026-13-01",
        "2026-02-30",
        "2023-02-29",
        "2026-01-01T25:00:00Z",
        "2026-01-01T00:99:00Z",
        "2026-01-01T00:00:99Z",
        "2026-01-01T00:00:00+99:99",
        "2026-01-01T00:00:00+24:00",
        "0000-01-01",
        "2026-00-10",
        "2026-01-00",
    ] {
        let r = handle_op("parse_iso", &json!({"text":t})).unwrap();
        assert!(r["epoch"].is_null(), "{t} -> {r}");
    }
    // unbounded inputs
    let big_text = "word ".repeat(100_001);
    assert!(handle_op("words", &json!({"text":big_text})).is_err());
    let big_scores = vec![1.0; 100_001];
    assert!(handle_op("softmax", &json!({"scores":big_scores})).is_err());
}
