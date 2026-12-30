//! Wave65: closed schemas (evidence_ids declared), padded evidence
//! identities refused (double-apply bypass).
//! Composition: 1 valid + 2 defect + 3 guard/property.
use ref_bayes_claim::{handle_op, manifest};
use serde_json::json;
fn upd(extra: serde_json::Value) -> Result<serde_json::Value, organelle_host::OrganelleError> {
    let mut v = json!({"id":"c1","posterior":0.5,"evidence_id":"ev2","likelihood_ratio":3});
    v.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    handle_op("update", &v)
}
#[test]
fn valid_semantics_preserved() {
    let o = upd(json!({"evidence_ids":["ev1"]})).unwrap();
    assert_eq!(o["posterior"].as_f64().unwrap(), 0.75);
    assert_eq!(o["prior"].as_f64().unwrap(), 0.5);
    assert_eq!(o["evidence_ids"], json!(["ev1", "ev2"]));
}
#[test]
fn schema_closed_optional_declared() {
    let want: &[(&str, &[&str])] = &[
        (
            "update",
            &[
                "id",
                "posterior",
                "evidence_id",
                "likelihood_ratio",
                "evidence_ids",
            ],
        ),
        ("llr", &["claim_id"]),
    ];
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        let fields = want.iter().find(|(op, _)| *op == c.op).unwrap().1;
        for f in fields {
            assert!(
                c.input_schema["properties"].get(f).is_some(),
                "{} {f}",
                c.op
            );
        }
    }
}
#[test]
fn padded_evidence_identity_cannot_double_apply() {
    // " ev1 " is the same evidence as "ev1" once padding is ignored by
    // a human reader; exact-string dedupe let it apply twice.
    assert!(upd(json!({"evidence_ids":["ev2"],"evidence_id":" ev2 "})).is_err());
    assert!(upd(json!({"evidence_ids":["a"," a "]})).is_err());
    assert!(upd(json!({"evidence_id":" ev2"})).is_err());
    assert!(upd(json!({"id":" c1"})).is_err());
}
#[test]
fn guard_lr_one_is_identity_and_absent_ids_default() {
    let o = handle_op(
        "update",
        &json!({"id":"c1","posterior":0.3,"evidence_id":"e1","likelihood_ratio":1}),
    )
    .unwrap();
    assert!((o["posterior"].as_f64().unwrap() - 0.3).abs() < 1e-12);
    assert_eq!(o["evidence_ids"], json!(["e1"]));
}
#[test]
fn guard_posterior_monotonic_in_lr() {
    let lo = upd(json!({"likelihood_ratio":0.5})).unwrap()["posterior"]
        .as_f64()
        .unwrap();
    let mid = upd(json!({"likelihood_ratio":1})).unwrap()["posterior"]
        .as_f64()
        .unwrap();
    let hi = upd(json!({"likelihood_ratio":10})).unwrap()["posterior"]
        .as_f64()
        .unwrap();
    assert!(lo < mid && mid < hi && hi < 1.0);
}
#[test]
fn guard_duplicate_and_blank_evidence_still_rejected() {
    assert!(upd(json!({"evidence_ids":["ev2"]})).is_err());
    assert!(upd(json!({"evidence_ids":[""]})).is_err());
    assert!(upd(json!({"evidence_ids":[null]})).is_err());
}
