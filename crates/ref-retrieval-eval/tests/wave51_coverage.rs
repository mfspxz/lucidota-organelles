use ref_retrieval_eval::handle_op;
use serde_json::json;
fn self_inp() -> serde_json::Value {
    json!({"ids":["a","b"],"vectors":[[1.0,0.0],[0.0,1.0]],"query_index":0})
}
#[test]
fn valid_semantics_preserved() {
    let r = handle_op("self_retrieval", &self_inp()).unwrap();
    assert_eq!(r["top"].as_array().unwrap().len(), 2);
    let r = handle_op(
        "eval",
        &json!({"queries":[{"chunk_id":"a","answer_ids":["a"],"vector_raw":["a"]}]}),
    )
    .unwrap();
    assert_eq!(r["n_queries"], 1);
    assert_eq!(r["name"], "supplied");
}
#[test]
fn unknown_fields_and_unknown_op() {
    let mut v = self_inp();
    v["bogus"] = json!(1);
    assert!(handle_op("self_retrieval", &v).is_err());
    let mut v = self_inp();
    v["keeps"] = json!(1);
    assert!(handle_op("self_retrieval", &v).is_err(), "typo keep");
    assert!(handle_op(
        "eval",
        &json!({"queries":[{"chunk_id":"a","answer_ids":["a"],"bogus":1}]})
    )
    .is_err());
    assert!(handle_op(
        "eval",
        &json!({"queries":[{"chunk_id":"a","answer_ids":["a"]}],"bogus":1})
    )
    .is_err());
    assert!(handle_op("eval", &json!([1])).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn mistyped_optionals_and_query_selector_strict() {
    for patch in [
        json!({"keep":"1"}),
        json!({"keep":-1}),
        json!({"keep":1.5}),
        json!({"keep":0}),
        json!({"model":1}),
        json!({"query_index":"0","query_id":"a"}),
        json!({"query_index":99,"query_id":"a"}),
        json!({"query_index":0,"query_id":"b"}),
        json!({"query_index":0,"query_id":1}),
    ] {
        let mut v = self_inp();
        v.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        assert!(handle_op("self_retrieval", &v).is_err(), "{patch}");
    }
    for patch in [json!({"name":1}), json!({"seed":1})] {
        let mut v = json!({"queries":[{"chunk_id":"a","answer_ids":["a"]}]});
        v.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        assert!(handle_op("eval", &v).is_err(), "{patch}");
    }
}
#[test]
fn identities_and_rankings_strict() {
    for ids in [json!(["a", "a"]), json!(["", "b"]), json!([" a", "b"])] {
        assert!(
            handle_op(
                "self_retrieval",
                &json!({"ids":ids,"vectors":[[1.0],[0.0]],"query_index":0})
            )
            .is_err(),
            "{ids}"
        );
    }
    for q in [
        json!({"chunk_id":"","answer_ids":["a"]}),
        json!({"chunk_id":1,"answer_ids":["a"]}),
        json!({"answer_ids":["a"]}),
        json!({"chunk_id":"a","answer_ids":["a","a"]}),
        json!({"chunk_id":"a","answer_ids":[" a"]}),
        json!({"chunk_id":"a","answer_ids":[1]}),
        json!({"chunk_id":"a","answer_ids":"a"}),
        json!({"chunk_id":"a","answer_ids":["a"],"fts_phrase":"a"}),
        json!({"chunk_id":"a","answer_ids":["a"],"fts_phrase":[1]}),
        json!({"chunk_id":"a","answer_ids":["a"],"fts_phrase":["a","a"]}),
        json!({"chunk_id":"a","answer_ids":["a"],"vector_raw":["a","a"]}),
        json!({"chunk_id":"a","answer_ids":["a"],"query_id":1}),
        json!({"chunk_id":"a","answer_ids":["a"],"model":1}),
    ] {
        assert!(handle_op("eval", &json!({"queries":[q]})).is_err(), "{q}");
    }
    for groups in [
        json!({"a":1}),
        json!({"":"g"}),
        json!({"a":" g"}),
        json!({"a":""}),
        json!("x"),
    ] {
        assert!(
            handle_op(
                "eval",
                &json!({"queries":[{"chunk_id":"a","answer_ids":["a"]}],"groups":groups})
            )
            .is_err(),
            "{groups}"
        );
    }
}
#[test]
fn scaled_norm_no_overflow_or_underflow() {
    let r = handle_op(
        "self_retrieval",
        &json!({"ids":["a","b"],"vectors":[[1e308,1e308],[1.0,1.0]],"query_index":0}),
    )
    .unwrap();
    assert!(
        (r["top"][0]["cosine"].as_f64().unwrap() - 1.0).abs() < 1e-6,
        "{r}"
    );
    assert!(
        (r["top"][1]["cosine"].as_f64().unwrap() - 1.0).abs() < 1e-6,
        "{r}"
    );
    let r = handle_op(
        "self_retrieval",
        &json!({"ids":["a","b"],"vectors":[[1e-308,0.0],[1.0,0.0]],"query_index":0}),
    )
    .unwrap();
    assert!(
        (r["top"][1]["cosine"].as_f64().unwrap() - 1.0).abs() < 1e-6,
        "{r}"
    );
    // -0.0 cosine normalized to +0.0
    let r = handle_op(
        "self_retrieval",
        &json!({"ids":["a","b"],"vectors":[[1.0,0.0],[-0.0,1.0]],"query_index":0,"keep":2}),
    )
    .unwrap();
    let c = r["top"][1]["cosine"].as_f64().unwrap();
    assert_eq!(c, 0.0);
    assert!(c.is_sign_positive(), "-0.0 cosine");
}
#[test]
fn unbounded_and_vacuous_capped() {
    assert!(
        handle_op("eval", &json!({"queries":[]})).is_err(),
        "vacuous eval"
    );
    let ids: Vec<_> = (0..100_001).map(|i| format!("id{i}")).collect();
    let vecs: Vec<_> = (0..100_001).map(|_| json!([1.0])).collect();
    assert!(handle_op(
        "self_retrieval",
        &json!({"ids":ids,"vectors":vecs,"query_index":0})
    )
    .is_err());
    let ranking: Vec<_> = (0..100_001).map(|i| format!("r{i}")).collect();
    assert!(handle_op(
        "eval",
        &json!({"queries":[{"chunk_id":"a","answer_ids":["a"],"fts_phrase":ranking}]})
    )
    .is_err());
}
