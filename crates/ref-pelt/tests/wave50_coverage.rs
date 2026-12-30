use ref_pelt::handle_op;
use serde_json::json;
fn step() -> Vec<f64> {
    let mut y = vec![0.0; 10];
    y.extend(vec![10.0; 10]);
    y
}
#[test]
fn valid_semantics_preserved() {
    let v = handle_op("pelt", &json!({"series":step(),"penalty":10.0,"min_seg":2})).unwrap();
    assert_eq!(v["changepoints"], json!([10]));
    let v = handle_op(
        "bruteforce",
        &json!({"series":step(),"penalty":10.0,"min_seg":2}),
    )
    .unwrap();
    assert_eq!(v["changepoints"], json!([10]));
    let v = handle_op("pelt", &json!({"series":vec![1.0;20]})).unwrap();
    assert_eq!(v["changepoints"], json!([]));
    assert!(v["penalty"].as_f64().unwrap().is_finite());
}
#[test]
fn unknown_fields_and_unknown_op() {
    assert!(
        handle_op("pelt", &json!({"series":step(),"penaltyy":10.0})).is_err(),
        "typo penalty"
    );
    assert!(handle_op("pelt", &json!({"series":step(),"bogus":1})).is_err());
    assert!(handle_op("pelt", &json!([1])).is_err());
    assert_eq!(
        handle_op("nope", &json!({"series":"oops"}))
            .unwrap_err()
            .code,
        "not_found"
    );
}
#[test]
fn mistyped_optionals_not_defaulted() {
    assert!(handle_op("pelt", &json!({"series":step(),"penalty":"10"})).is_err());
    assert!(handle_op("pelt", &json!({"series":step(),"min_seg":"2"})).is_err());
    assert!(handle_op("pelt", &json!({"series":step(),"min_seg":2.5})).is_err());
    assert!(handle_op("pelt", &json!({"series":step(),"min_seg":-1})).is_err());
}
#[test]
fn invalid_penalty_minseg() {
    assert!(handle_op("pelt", &json!({"series":step(),"penalty":-5.0})).is_err());
    assert!(
        handle_op("pelt", &json!({"series":step(),"min_seg":0})).is_err(),
        "vacuous min_seg"
    );
    assert!(handle_op("pelt", &json!({"series":step(),"min_seg":100001})).is_err());
}
#[test]
fn vacuous_series_not_null() {
    for s in [vec![], vec![1.0]] {
        let v = handle_op("pelt", &json!({"series":s}));
        assert!(v.is_err(), "empty/single series penalty inf->null: {v:?}");
    }
    // Explicit penalty on short series stays valid and finite.
    let v = handle_op("pelt", &json!({"series":[1.0],"penalty":10.0})).unwrap();
    assert_eq!(v["penalty"], 10.0);
    assert!(v["total_cost"].as_f64().unwrap().is_finite());
}
#[test]
fn overflow_and_bruteforce_work_capped() {
    // Wave81: constant huge series cost 0 is finite; the old assertion
    // encoded the prefix-square overflow defect (scaled segmentation).
    let v = handle_op("pelt", &json!({"series":vec![1e308;20],"penalty":10.0})).unwrap();
    assert_eq!(v["total_cost"], 0.0);
    let v = handle_op("pelt", &json!({"series":[0.0,1e308,0.0,1e308,0.0,1e308]}));
    assert!(v.is_err(), "bic sigma overflow: {v:?}");
    // Bruteforce is O(n^2): 100k series was ~10^10 candidate evaluations.
    assert!(handle_op(
        "bruteforce",
        &json!({"series":vec![0.0;100_000],"penalty":10.0})
    )
    .is_err());
}
