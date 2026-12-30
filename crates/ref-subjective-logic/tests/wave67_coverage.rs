//! Wave67: closed schemas (nested opinion fields), direct fuse() validates.
//! Composition: 1 valid + 2 defect + 3 guard/property.
use ref_subjective_logic::{fuse, handle_op, manifest, Opinion};
use serde_json::json;
fn opinion(b: f64, d: f64, u: f64, a: f64) -> serde_json::Value {
    json!({"belief":b,"disbelief":d,"uncertainty":u,"base_rate":a})
}
#[test]
fn valid_semantics_preserved() {
    let f = handle_op(
        "fuse",
        &json!({"a":opinion(0.8,0.0,0.2,0.5),
        "b":opinion(0.8,0.0,0.2,0.5)}),
    )
    .unwrap();
    assert!((f["fused"]["belief"].as_f64().unwrap() - 0.32 / 0.36).abs() < 1e-12);
    let d = handle_op(
        "discount",
        &json!({"trust":opinion(1.0,0.0,0.0,0.5),
        "opinion":opinion(0.8,0.1,0.1,0.3)}),
    )
    .unwrap();
    assert!((d["discounted"]["belief"].as_f64().unwrap() - 0.8).abs() < 1e-12);
}
#[test]
fn schema_closed_nested_declared() {
    let want: [(&str, &[&str]); 2] = [("fuse", &["a", "b"]), ("discount", &["trust", "opinion"])];
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        for f in want.iter().find(|(op, _)| *op == c.op).unwrap().1 {
            let sub = &c.input_schema["properties"][f];
            assert_eq!(sub["additionalProperties"], false, "{} {f}", c.op);
            for k in ["belief", "disbelief", "uncertainty", "base_rate"] {
                assert!(sub["properties"].get(k).is_some(), "{} {f} {k}", c.op);
            }
        }
    }
}
#[test]
fn direct_fuse_rejects_invalid_opinions() {
    let vacuous = Opinion {
        b: 0.0,
        d: 0.0,
        u: 1.0,
        a: 0.5,
    };
    assert!(fuse(
        Opinion {
            b: 2.0,
            d: 0.0,
            u: 0.0,
            a: 0.5
        },
        vacuous
    )
    .is_err());
    assert!(fuse(
        Opinion {
            b: f64::NAN,
            d: 0.0,
            u: 1.0,
            a: 0.5
        },
        vacuous
    )
    .is_err());
    assert!(fuse(
        vacuous,
        Opinion {
            b: 0.5,
            d: 0.5,
            u: 0.5,
            a: 0.5
        }
    )
    .is_err());
    assert!(fuse(
        Opinion {
            b: 0.5,
            d: 0.0,
            u: 0.5,
            a: 1.5
        },
        vacuous
    )
    .is_err());
}
#[test]
fn guard_dogmatic_conflict_and_identity() {
    assert!(handle_op(
        "fuse",
        &json!({"a":opinion(1.0,0.0,0.0,0.5),
        "b":opinion(0.0,1.0,0.0,0.5)})
    )
    .is_err());
    let f = handle_op(
        "fuse",
        &json!({"a":opinion(1.0,0.0,0.0,0.2),
        "b":opinion(1.0,0.0,0.0,0.8)}),
    )
    .unwrap();
    assert_eq!(f["fused"]["base_rate"], json!(0.2));
}
#[test]
fn guard_discount_zero_trust_vacuous() {
    let d = handle_op(
        "discount",
        &json!({"trust":opinion(0.0,1.0,0.0,0.5),
        "opinion":opinion(0.8,0.1,0.1,0.3)}),
    )
    .unwrap();
    assert_eq!(d["discounted"]["belief"], json!(0.0));
    assert_eq!(d["discounted"]["uncertainty"], json!(1.0));
}
#[test]
fn guard_unknown_and_sum_rejected() {
    let mut bad = opinion(0.5, 0.0, 0.5, 0.5);
    bad["extra"] = json!(1);
    assert!(handle_op("fuse", &json!({"a":bad,"b":opinion(0.5,0.0,0.5,0.5)})).is_err());
    assert!(handle_op(
        "fuse",
        &json!({"a":opinion(0.5,0.5,0.5,0.5),
        "b":opinion(0.5,0.0,0.5,0.5)})
    )
    .is_err());
}
