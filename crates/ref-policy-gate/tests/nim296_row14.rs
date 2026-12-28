//! NIM-296 row 14 (C1+C2): policy evaluation determinism + fail-closed
//! empty/missing/invalid handling; signed revision tamper.
use ref_policy_gate::*;
use serde_json::json;
use std::collections::BTreeMap;

fn inputs(v: serde_json::Value) -> BTreeMap<String, serde_json::Value> {
    v.as_object()
        .unwrap()
        .iter()
        .map(|(k, x)| (k.clone(), x.clone()))
        .collect()
}
fn policy() -> Policy {
    Policy {
        on_empty: EmptyPolicy::Deny,
        on_missing_input: MissingInput::Fail,
        gates: vec![Gate {
            name: "QUOTA".into(),
            predicates: vec![
                Predicate {
                    input: "used".into(),
                    op: Op::Lt,
                    threshold: Some(json!(100)),
                },
                Predicate {
                    input: "enabled".into(),
                    op: Op::IsTrue,
                    threshold: None,
                },
            ],
        }],
    }
}

#[test]
fn c1_r014_allow_and_deterministic_trace() {
    let a = evaluate(&policy(), &inputs(json!({"used": 5, "enabled": true}))).unwrap();
    let b = evaluate(&policy(), &inputs(json!({"enabled": true, "used": 5}))).unwrap();
    assert_eq!(a.verdict, Verdict::Allow);
    assert_eq!(
        a.trace_sha256, b.trace_sha256,
        "input order must not change trace"
    );
    let d = evaluate(&policy(), &inputs(json!({"used": 500, "enabled": true}))).unwrap();
    assert_eq!(d.verdict, Verdict::Deny);
    assert_eq!(d.failed_gate.as_deref(), Some("QUOTA"));
    // Receipt binding: a different verdict/trace must hash differently.
    // (Without this, a constant trace_sha256 passes determinism+len checks.)
    assert_ne!(
        a.trace_sha256, d.trace_sha256,
        "different trace must change trace_sha256"
    );
    // Known-answer: sha256 over canonical (sorted-key, compact) JSON of
    // {verdict, failed_gate, trace} for the two evaluations above,
    // derived independently of this crate's output.
    assert_eq!(
        a.trace_sha256, "17a50ec257c52dbf0c2e5eda94b8b0f709e02a8507a1820a3296335ab08001f3",
        "allow trace KAT"
    );
    assert_eq!(
        d.trace_sha256, "ab18eb24b7b44809f1f3a49ed6c1497103fcc6ae3a97583f89e30c8ce04dc8b1",
        "deny trace KAT"
    );
}

#[test]
fn c2_r014_empty_missing_invalid_and_signed_tamper_fail_closed() {
    // Empty policy denies (caller-configured), never allows.
    let empty = Policy {
        on_empty: EmptyPolicy::Deny,
        on_missing_input: MissingInput::Fail,
        gates: vec![],
    };
    assert_eq!(
        evaluate(&empty, &inputs(json!({}))).unwrap().verdict,
        Verdict::Deny
    );
    let empty_err = Policy {
        on_empty: EmptyPolicy::Error,
        ..empty.clone()
    };
    assert!(evaluate(&empty_err, &inputs(json!({}))).is_err());
    // Missing input fails gate.
    let m = evaluate(&policy(), &inputs(json!({"enabled": true}))).unwrap();
    assert_eq!(m.verdict, Verdict::Deny);
    // Type mismatch (lt over string) fails, not panics/allows.
    let t = evaluate(&policy(), &inputs(json!({"used": "five", "enabled": true}))).unwrap();
    assert_eq!(t.verdict, Verdict::Deny);
    // Signed revision: tampered policy or wrong key refused.
    let key = [7u8; 32];
    let signed = SignedPolicyRevision::sign(&key, 1, policy());
    signed.verify(&key).unwrap();
    assert!(signed.verify(&[8u8; 32]).is_err());
    let mut tampered = signed.clone();
    tampered.policy.gates[0].predicates[0].threshold = Some(json!(100000));
    assert!(
        tampered.verify(&key).is_err(),
        "threshold tamper must break signature"
    );
}
