//! NIM-296 row 281 (C1+C2): ref-guards predicate + taint surfaces.
use ref_guards::predicate::{completion_satisfied, eval, state_matches, truthy};
use ref_guards::taint::{RootMint, Source, Tainted};
use serde_json::json;

#[test]
fn c1_r281_predicate_eval_and_completion() {
    let data = json!({"x": 5, "name": "a"});
    assert_eq!(
        eval(&json!({"==": [{"var": "x"}, 5]}), &data).unwrap(),
        json!(true)
    );
    assert!(truthy(&json!(true)));
    assert!(!truthy(&json!(false)));
    assert!(completion_satisfied(
        &json!({"==": [{"var": "x"}, 5]}),
        &json!({"x": 5, "y": 1})
    ));
    assert!(state_matches(&json!({"x": 5}), &json!({"x": 5})));
}
#[test]
fn c2_r281_unknown_operator_and_taint_fail_closed() {
    let data = json!({"x": 5});
    assert!(
        eval(&json!({"no_such_op": [1]}), &data).is_err(),
        "unknown op must Err"
    );
    assert!(!completion_satisfied(
        &json!({"==": [{"var": "x"}, 6]}),
        &json!({"x": 5})
    ));
    assert!(
        !completion_satisfied(&json!({"no_such_op": [1]}), &json!({"x": 5})),
        "invalid predicate never satisfied"
    );
    let root = RootMint::from_secret(&[7u8; 32]);
    let op = Tainted::from_operator("cmd", "test", &root.operator());
    assert_eq!(op.source(), Source::Operator);
    let untrusted = Tainted::from_untrusted("cmd", "web");
    assert_eq!(untrusted.source(), Source::Untrusted);
    assert!(root.attest(&op));
    assert!(
        root.attest(&untrusted),
        "low provenance needs no attestation and grants nothing"
    );
    let foreign = RootMint::from_secret(&[9u8; 32]);
    assert!(!foreign.attest(&op), "foreign root must not attest");
}
