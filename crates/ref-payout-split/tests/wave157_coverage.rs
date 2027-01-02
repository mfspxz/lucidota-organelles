//! Wave157 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, Host};
use ref_payout_split::{PartyId, Simulated, SplitLedger};
use serde_json::{json, Value};

fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    ref_payout_split::organelle().handle(&CallContext::new("t", vec![]), &*Host::new(), op, input)
}
fn split_input() -> Value {
    json!({"gross_cents":1000,
        "table":[{"party":"customer","weight":69},{"party":"driver","weight":26},{"party":"platform","weight":5}],
        "rule":{"kind":"largest_remainder","tie_break":"earliest_in_table"}})
}
fn msg(op: &str, v: Value) -> String {
    call(op, v).unwrap_err().message
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave157() {
    let mut input = split_input();
    // Memo is content data: padded/invisible memo stays accepted.
    input["memo"] = json!("  note\u{e0100}  ");
    let out = call("split", input).unwrap();
    assert_eq!(out["parts_sum"], json!(1000));
    let v = call("verify_entry", json!({"entry": out["entry"].clone()})).unwrap();
    assert_eq!(v["valid"], json!(true));
    assert!(PartyId::new("acct 1/ops").is_ok());
    let ledger = SplitLedger::<Simulated>::new();
    assert!(ledger.is_empty());
}

#[test]
fn extended_invisibles_echo_and_rejection() {
    for id in [
        "driver\u{e0100}",
        "driver\u{3164}",
        "driver\u{2800}",
        "driver\u{115f}",
    ] {
        assert!(PartyId::new(id).is_err(), "invisible party {id:?} accepted");
    }
    // Duplicate-party echo: truncation marked U+2026, not "...".
    let long = "p".repeat(100);
    let mut input = split_input();
    input["table"] = json!([{"party":long,"weight":1},{"party":long,"weight":1}]);
    let m = msg("split", input);
    assert!(m.contains('\u{2026}'), "no marker {m}");
    let bad = format!("x\u{e0100}{}", "y".repeat(100));
    let e = call(&bad, json!({})).unwrap_err();
    assert!(!e.message.contains('\u{e0100}'), "leaked {:?}", e.message);
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
}

#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("split", json!({})), "gross_cents", "missing");
    let mut v = split_input();
    v["gross_cents"] = json!(null);
    has(&msg("split", v), "gross_cents", "null");
    let mut v = split_input();
    v["gross_cents"] = json!("1000");
    has(&msg("split", v), "gross_cents", "string");
    let mut v = split_input();
    v.as_object_mut().unwrap().remove("table");
    has(&msg("split", v), "table", "missing");
    let mut v = split_input();
    v["table"] = json!(null);
    has(&msg("split", v), "table", "null");
    let mut v = split_input();
    v["rule"] = json!("largest_remainder");
    has(&msg("split", v), "rule", "string");
    let mut v = split_input();
    v["memo"] = json!(null);
    has(&msg("split", v), "memo", "null");
    let mut v = split_input();
    v["table"][0] = json!(["customer", 69]);
    has(&msg("split", v), "table[0]", "array");
    let mut v = split_input();
    v["table"][0].as_object_mut().unwrap().remove("party");
    has(&msg("split", v), "party", "missing");
    let mut v = split_input();
    v["table"][1]["weight"] = json!(null);
    has(&msg("split", v), "weight", "null");
    let mut v = split_input();
    v["table"][1]["weight"] = json!(-1);
    has(&msg("split", v), "weight", "number");
}

#[test]
fn non_object_and_core_rule_entry_shape() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
    ] {
        let m = msg("split", v);
        assert!(m.contains("object") && m.contains(word), "{word}: {m}");
    }
    // Rule cross-fields / present-null named, not serde-masked.
    let mut v = split_input();
    v["rule"] = json!({"kind":"largest_remainder","tie_break":null});
    has(&msg("split", v), "tie_break", "null");
    let mut v = split_input();
    v["rule"] = json!({"kind":null,"tie_break":"earliest_in_table"});
    has(&msg("split", v), "kind", "null");
    let mut v = split_input();
    v["rule"] = json!({"tie_break":"earliest_in_table"});
    has(&msg("split", v), "kind", "missing");
    // verify_entry entry shape distinct.
    has(&msg("verify_entry", json!({})), "entry", "missing");
    has(&msg("verify_entry", json!({"entry":null})), "entry", "null");
    has(&msg("verify_entry", json!({"entry":[]})), "entry", "array");
}

#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(ref_payout_split::organelle().manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "missing", "null"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
    let split = &m["contracts"][0]["input_schema"]["properties"];
    assert_eq!(split["memo"]["type"], json!("string"), "{split}");
    assert_eq!(
        split["rule"]["properties"]["party"]["type"],
        json!("string"),
        "{split}"
    );
    assert!(
        !split["rule"]["properties"]["tie_break"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!(null)),
        "{split}"
    );
}

#[test]
fn defect_jsonl_missing_fields_and_duplicate_keys() {
    let out = call("split", split_input()).unwrap();
    let entry = out["entry"].clone();
    // Missing memo / rule tie_break+party were silently defaulted
    // (serde Option fields), so a truncated record verified.
    let mut no_memo = entry.clone();
    no_memo.as_object_mut().unwrap().remove("memo");
    let line = serde_json::to_string(&no_memo).unwrap();
    assert!(
        SplitLedger::<Simulated>::from_jsonl(&line).is_err(),
        "entry without memo accepted"
    );
    let mut no_rule_fields = entry.clone();
    no_rule_fields["rule"]
        .as_object_mut()
        .unwrap()
        .remove("party");
    let line = serde_json::to_string(&no_rule_fields).unwrap();
    assert!(
        SplitLedger::<Simulated>::from_jsonl(&line).is_err(),
        "rule without party field accepted"
    );
    // Duplicate keys at any depth refused (escaped spelling too).
    let text = serde_json::to_string(&entry).unwrap();
    let dup = text.replacen(
        "\"gross_cents\":1000",
        "\"gross_cents\":1,\"gross\\u005fcents\":1000",
        1,
    );
    assert_ne!(dup, text);
    let err = SplitLedger::<Simulated>::from_jsonl(&dup).unwrap_err();
    assert!(err.to_string().contains("duplicate"), "{err}");
}
