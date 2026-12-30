use ref_percyphon::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved79() {
    // Absent fluid_slots/top_k/n/source/wrath/shield defaults; empty
    // villagers baseline; matrix_summary trim-normalization pinned.
    let v = handle_op("expansion", &json!({"seed":"s"})).unwrap();
    assert_eq!(v["expansion"].as_array().unwrap().len(), 8);
    let v = handle_op("scaffold", &json!({"villagers":[],"fluid_slots":0})).unwrap();
    assert_eq!(v["slot_count"], json!(29));
    let v = handle_op("matrix_summary", &json!({"villagers":[" x "]})).unwrap();
    assert_eq!(v["source"], json!("Runtime"));
    let v = handle_op("curator", &json!({"seeds":["alpha","beta"]})).unwrap();
    assert_eq!(v["ranked"].as_array().unwrap().len(), 2);
}
#[test]
fn manifest_schemas_closed79() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let keys: &[&str] = match c["op"].as_str().unwrap() {
            "scaffold" => &[
                "villagers",
                "psyche_wrath_velocity",
                "psyche_forensic_shield_ratio",
                "fluid_slots",
            ],
            "curator" => &["seeds", "top_k"],
            "expansion" => &["seed", "n"],
            "relevance" => &["seed"],
            "matrix_summary" => &["villagers", "source"],
            other => panic!("unexpected op {other}"),
        };
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn exact_integer_and_echo79() {
    let big = 9007199254740993u64;
    assert!(handle_op(
        "scaffold",
        &json!({"villagers":["a"],"fluid_slots":0,"psyche_wrath_velocity":big})
    )
    .is_err());
    assert!(handle_op(
        "scaffold",
        &json!({"villagers":["a"],"fluid_slots":0,"psyche_forensic_shield_ratio":big})
    )
    .is_err());
    let mut i = json!({"seed":"a"});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("relevance", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order79() {
    // Mistyped fluid_slots masked by padded villager (required first).
    let e = handle_op("scaffold", &json!({"villagers":[" a"],"fluid_slots":"bad"})).unwrap_err();
    assert!(e.message.contains("fluid_slots"), "{}", e.message);
    // Mistyped top_k masked by padded seed.
    let e = handle_op("curator", &json!({"seeds":[" a"],"top_k":"bad"})).unwrap_err();
    assert!(e.message.contains("top_k"), "{}", e.message);
    // Mistyped source masked by malformed villagers.
    let e = handle_op("matrix_summary", &json!({"villagers":"bad","source":123})).unwrap_err();
    assert!(e.message.contains("source"), "{}", e.message);
    // Mistyped n masked by padded seed.
    let e = handle_op("expansion", &json!({"seed":" a","n":"bad"})).unwrap_err();
    assert!(e.message.contains("n must"), "{}", e.message);
}
#[test]
fn identity_caps79() {
    // Identities up to 1,000,000 chars with control characters accepted.
    assert!(handle_op("relevance", &json!({"seed":"a".repeat(5000)})).is_err());
    assert!(handle_op("relevance", &json!({"seed":"a\u{1}b"})).is_err());
    assert!(handle_op(
        "scaffold",
        &json!({"villagers":["a\u{1}b"],"fluid_slots":0})
    )
    .is_err());
    assert!(handle_op("curator", &json!({"seeds":["a".repeat(5000)]})).is_err());
    assert!(handle_op(
        "matrix_summary",
        &json!({"villagers":["x"],"source":"a\u{1}b"})
    )
    .is_err());
    // Total identity budget: 300 seeds x 4000 chars.
    let seeds: Vec<String> = (0..300)
        .map(|i| format!("{i:04}{}", "a".repeat(3996)))
        .collect();
    assert!(handle_op("curator", &json!({"seeds":seeds})).is_err());
}
#[test]
fn guard_property79() {
    // Curator output is a permutation of input; scaffold slot_count
    // is 29 fixed + fluid; expansion strings are distinct.
    let seeds = vec!["alpha", "beta", "gamma", "delta"];
    let v = handle_op("curator", &json!({"seeds":seeds})).unwrap();
    let mut ranked: Vec<&str> = v["ranked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect();
    ranked.sort();
    assert_eq!(ranked, vec!["alpha", "beta", "delta", "gamma"]);
    let v = handle_op("scaffold", &json!({"villagers":["a"],"fluid_slots":3})).unwrap();
    assert_eq!(v["slot_count"], json!(32));
    let v = handle_op("expansion", &json!({"seed":"s","n":5})).unwrap();
    let items: std::collections::BTreeSet<&str> = v["expansion"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect();
    assert_eq!(items.len(), 5);
}
