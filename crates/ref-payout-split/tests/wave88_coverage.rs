// Wave88: ref-payout-split (14 tests at wave start).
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

#[test]
fn valid_semantics_preserved() {
    let out = call("split", split_input()).unwrap();
    assert_eq!(out["parts_sum"], json!(1000));
    assert_eq!(out["is_simulated"], json!(true));
    let entry = out["entry"].clone();
    let v = call("verify_entry", json!({"entry": entry})).unwrap();
    assert_eq!(v["valid"], json!(true));
    // Exact large gross beyond 2^53 stays exact (integer path).
    let mut big = split_input();
    big["gross_cents"] = json!(9007199254740993u64);
    let out = call("split", big).unwrap();
    assert_eq!(out["parts_sum"], json!(9007199254740993u64));
}

#[test]
fn defect_schemas_open_nested() {
    let m = ref_payout_split::organelle().manifest();
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "op {}",
            c.op
        );
    }
    let split = &m.contracts[0].input_schema;
    assert_eq!(
        split["properties"]["table"]["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        split["properties"]["rule"]["additionalProperties"],
        json!(false)
    );
    assert!(split["properties"]["table"].get("maxItems").is_some());
    let verify = &m.contracts[1].input_schema;
    assert!(
        verify["properties"]["entry"]["properties"]
            .get("parts")
            .is_some(),
        "entry schema bare: {verify}"
    );
}

#[test]
fn defect_unknown_and_cross_fields_ignored() {
    let mut a = split_input();
    a["extra"] = json!(1);
    assert!(call("split", a).is_err(), "top-level extra accepted");
    let mut b = split_input();
    b["table"][0]["extra"] = json!(1);
    assert!(call("split", b).is_err(), "row extra accepted");
    let mut c = split_input();
    c["rule"]["party"] = json!("driver");
    assert!(
        call("split", c).is_err(),
        "party on largest_remainder accepted"
    );
    let mut d = split_input();
    d["rule"] =
        json!({"kind":"entire_remainder_to","party":"driver","tie_break":"earliest_in_table"});
    assert!(
        call("split", d).is_err(),
        "tie_break on entire_remainder_to accepted"
    );
    let out = call("split", split_input()).unwrap();
    let mut entry = out["entry"].clone();
    entry["extra"] = json!(1);
    assert!(
        call("verify_entry", json!({"entry": entry})).is_err(),
        "entry extra accepted"
    );
    let mut e = split_input();
    e["memo"] = json!(42);
    assert!(call("split", e).is_err(), "mistyped memo silently dropped");
}

#[test]
fn defect_entry_cross_field_and_memo_unbounded() {
    // Entry-side rule cross-fields were ignored on verify/load even
    // though the same shape is refused on split; entry memo unbounded.
    let out = call("split", split_input()).unwrap();
    let mut entry = out["entry"].clone();
    entry["rule"]["party"] = json!("driver");
    assert!(
        call("verify_entry", json!({"entry": entry})).is_err(),
        "entry rule party on largest_remainder accepted"
    );
    let mut entry = out["entry"].clone();
    entry["memo"] = json!("m".repeat(100_001));
    assert!(
        call("verify_entry", json!({"entry": entry})).is_err(),
        "oversized entry memo accepted"
    );
    // JSONL load path likewise (cross-field + duplicate seq gap).
    let mut ledger = SplitLedger::<Simulated>::new();
    let table = ref_payout_split::SplitTable::new(vec![
        (PartyId::new("a").unwrap(), 1),
        (PartyId::new("b").unwrap(), 1),
    ])
    .unwrap();
    ledger
        .append(
            10,
            table,
            ref_payout_split::RemainderRule::LargestRemainder {
                tie_break: ref_payout_split::TieBreak::EarliestInTable,
            },
            None,
        )
        .unwrap();
    let mut rec: Value = serde_json::from_str(ledger.to_jsonl().trim()).unwrap();
    rec["rule"]["party"] = json!("a");
    assert!(
        SplitLedger::<Simulated>::from_jsonl(&rec.to_string()).is_err(),
        "jsonl cross-field accepted"
    );
}

#[test]
fn defect_party_identity_and_memo_unbounded() {
    for party in [" padded", "padded ", "a\nb", "a\0b"] {
        assert!(PartyId::new(party).is_err(), "party {party:?} accepted");
    }
    assert!(
        PartyId::new("p".repeat(4097)).is_err(),
        "oversized party accepted"
    );
    let mut inp = split_input();
    inp["memo"] = json!("m".repeat(100_001));
    assert!(call("split", inp).is_err(), "oversized memo accepted");
    // Table size cap.
    let rows: Vec<Value> = (0..10_001)
        .map(|i| json!({"party":format!("p{i}"),"weight":1}))
        .collect();
    let mut inp = split_input();
    inp["table"] = json!(rows);
    assert!(call("split", inp).is_err(), "oversized table accepted");
}

#[test]
fn defect_jsonl_unbounded_and_echo() {
    // A single line / whole text beyond budget is refused, not parsed whole.
    let big_line = format!("{{\"seq\":0,\"memo\":\"{}\"}}", "x".repeat(2_000_000));
    let e = SplitLedger::<Simulated>::from_jsonl(&big_line).unwrap_err();
    assert!(e.to_string().len() < 300, "echo unbounded");
    // Duplicate-party error echo bounded.
    let party = "p".repeat(5000);
    let dup = ref_payout_split::SplitTable::new(vec![
        (
            PartyId::new(party.clone()).unwrap_or_else(|_| PartyId::new("x").unwrap()),
            1,
        ),
        (
            PartyId::new(party).unwrap_or_else(|_| PartyId::new("x").unwrap()),
            1,
        ),
    ]);
    if let Err(e) = dup {
        assert!(
            e.to_string().len() < 300,
            "dup echo {} chars",
            e.to_string().len()
        );
    }
    // Unknown op echo bounded.
    let e = call(&"o".repeat(5000), json!({})).unwrap_err();
    assert!(e.message.len() < 200, "op echo {} chars", e.message.len());
}
