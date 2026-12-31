use ref_policy_gate::{
    evaluate, organelle, EmptyPolicy, Evaluation, Gate, Inputs, MissingInput, Op, Policy,
    Predicate, PredicateOutcome, Verdict,
};
use serde_json::json;

fn policy(preds: Vec<Predicate>) -> Policy {
    Policy {
        on_empty: EmptyPolicy::Deny,
        on_missing_input: MissingInput::Fail,
        gates: vec![Gate {
            name: "G".into(),
            predicates: preds,
        }],
    }
}
fn pred(input: &str, op: Op, threshold: Option<serde_json::Value>) -> Predicate {
    Predicate {
        input: input.into(),
        op,
        threshold,
    }
}
fn inputs(pairs: &[(&str, serde_json::Value)]) -> Inputs {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}
fn outcome(p: Predicate, i: &Inputs) -> PredicateOutcome {
    evaluate(&policy(vec![p]), i).unwrap().trace[0].predicates[0].outcome
}

#[test]
fn valid_semantics_preserved_wave119() {
    let i = inputs(&[("used", json!(40))]);
    let ev = evaluate(&policy(vec![pred("used", Op::Le, Some(json!(40)))]), &i).unwrap();
    assert_eq!(ev.verdict, Verdict::Allow);
    let i = inputs(&[("used", json!(41))]);
    let ev = evaluate(&policy(vec![pred("used", Op::Le, Some(json!(40)))]), &i).unwrap();
    assert_eq!(ev.verdict, Verdict::Deny);
    assert_eq!(ev.failed_gate.as_deref(), Some("G"));
}

#[test]
fn manifest_schema_typed_wave119() {
    let m = organelle().manifest();
    let c = &m.contracts[0];
    assert_eq!(c.input_schema["additionalProperties"], json!(false));
    let gates = &c.input_schema["properties"]["policy"]["properties"]["gates"];
    assert_eq!(gates["items"]["additionalProperties"], json!(false));
    assert_eq!(gates["items"]["required"], json!(["name", "predicates"]));
    let preds = &gates["items"]["properties"]["predicates"];
    assert_eq!(preds["items"]["additionalProperties"], json!(false));
    assert_eq!(preds["items"]["required"], json!(["input", "op"]));
    assert!(preds["items"]["properties"]["op"]["enum"].is_array());
    assert_eq!(
        c.input_schema["properties"]["policy"]["properties"]["on_empty"]["type"],
        json!("string")
    );
}

#[test]
fn identity_invisibles_rejected_wave119() {
    for bad in ["a\u{202e}b", "a\u{200b}b", "a\u{feff}b"] {
        let mut p = policy(vec![pred("x", Op::Exists, None)]);
        p.gates[0].name = bad.into();
        assert!(
            evaluate(&p, &inputs(&[])).is_err(),
            "gate name {bad:?} accepted"
        );
        let p = policy(vec![pred(bad, Op::Exists, None)]);
        assert!(
            evaluate(&p, &inputs(&[])).is_err(),
            "input name {bad:?} accepted"
        );
        let p = policy(vec![pred("x", Op::Exists, None)]);
        assert!(
            evaluate(&p, &inputs(&[(bad, json!(1))])).is_err(),
            "inputs key {bad:?} accepted"
        );
    }
}

#[test]
fn numeric_equality_is_numeric_wave119() {
    use PredicateOutcome::*;
    let i = inputs(&[("n", json!(1)), ("z", json!(0)), ("arr", json!([1, 2]))]);
    assert_eq!(outcome(pred("n", Op::Eq, Some(json!(1.0))), &i), Passed);
    assert_eq!(outcome(pred("n", Op::Ne, Some(json!(1.0))), &i), Failed);
    assert_eq!(
        outcome(pred("n", Op::In, Some(json!([1.0, 2.0]))), &i),
        Passed
    );
    assert_eq!(
        outcome(pred("arr", Op::Contains, Some(json!(1.0))), &i),
        Passed
    );
    assert_eq!(outcome(pred("z", Op::Eq, Some(json!(-0.0))), &i), Passed);
    // Nested numeric leaves compare numerically too.
    let i = inputs(&[("o", json!({"a": 1}))]);
    assert_eq!(
        outcome(pred("o", Op::Eq, Some(json!({"a": 1.0}))), &i),
        Passed
    );
}

#[test]
fn trace_null_roundtrip_wave119() {
    // Present-null actual and threshold must survive serialization:
    // absent (missing) and present-null are distinct trace facts.
    let i = inputs(&[("nothing", serde_json::Value::Null)]);
    let ev = evaluate(
        &policy(vec![pred("nothing", Op::Eq, Some(serde_json::Value::Null))]),
        &i,
    )
    .unwrap();
    assert_eq!(ev.verdict, Verdict::Allow);
    let text = serde_json::to_string(&ev).unwrap();
    let back: Evaluation = serde_json::from_str(&text).unwrap();
    assert_eq!(
        back.trace[0].predicates[0].actual,
        Some(serde_json::Value::Null)
    );
    assert_eq!(
        back.trace[0].predicates[0].threshold,
        Some(serde_json::Value::Null)
    );
    assert_eq!(back, ev);
}

#[test]
fn vacuous_contains_rejected_wave119() {
    // An empty needle is contained in every string: a gate that
    // cannot fail is a malformed predicate, not a pass.
    let i = inputs(&[("s", json!("anything"))]);
    assert_eq!(
        outcome(pred("s", Op::Contains, Some(json!(""))), &i),
        PredicateOutcome::InvalidPredicate
    );
    let ev = evaluate(&policy(vec![pred("s", Op::Contains, Some(json!("")))]), &i).unwrap();
    assert_eq!(ev.verdict, Verdict::Deny);
}
