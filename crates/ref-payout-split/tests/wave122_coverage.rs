// Wave122: ref-payout-split (20 tests at wave start).
use organelle_host::{CallContext, Host};
use ref_payout_split::{
    compute_split, PartyId, RemainderRule, Simulated, SplitError, SplitLedger, SplitTable, TieBreak,
};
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
    let v = call("verify_entry", json!({"entry": out["entry"].clone()})).unwrap();
    assert_eq!(v["valid"], json!(true));
    // A party id with interior spaces / slashes is still one party.
    assert!(PartyId::new("acct 1/ops").is_ok());
}

#[test]
fn defect_party_identity_invisible_lookalikes() {
    // Bidi/invisible lookalikes were distinct parties from the
    // plain id (and echoed raw in duplicate/remainder errors).
    for id in [
        "driver\u{202e}",
        "driver\u{200b}",
        "\u{feff}driver",
        "driver\u{2066}",
        "driver\u{00ad}",
        "driver\u{061c}",
    ] {
        assert!(
            PartyId::new(id).is_err(),
            "invisible party id {id:?} accepted"
        );
    }
    let dup = SplitTable::new(vec![
        (PartyId::new("a").unwrap(), 1),
        (PartyId::new("a").unwrap(), 1),
    ])
    .unwrap_err();
    assert!(matches!(dup, SplitError::DuplicateParty(_)));
}

#[test]
fn defect_schemas_untyped_nested_fields() {
    let m = ref_payout_split::organelle().manifest();
    // NOTE: memo / rule.party are nullable strings; the supported
    // schema subset cannot express string-or-null (type arrays are
    // refused), and typing them "string" would schema-reject the
    // canonical null the handler/record carry. That gap stays
    // labelled; the expressible untyped parts are asserted here.
    let verify = &m.contracts[1].input_schema;
    let entry = &verify["properties"]["entry"]["properties"];
    // Entry table/parts rows were untyped arrays; rule kind had no
    // enum and tie_break/party were bare {}.
    assert_eq!(entry["table"]["items"]["type"], json!("array"));
    assert_eq!(entry["parts"]["items"]["type"], json!("array"));
    assert!(
        entry["rule"]["properties"]["kind"].get("enum").is_some(),
        "rule kind untyped: {}",
        entry["rule"]
    );
    assert!(
        entry["rule"]["properties"]["tie_break"]
            .get("enum")
            .is_some(),
        "tie_break untyped: {}",
        entry["rule"]
    );
}

#[test]
fn defect_oversized_entry_parts_materialized_before_cap() {
    // from_record cloned every parts row into PartyIds before any
    // cap: parts can never legitimately exceed the 10000-entry
    // table cap, and an oversized parts list must be refused as a
    // bad record up front, not after materializing it and failing
    // recompute verification.
    let mut ledger = SplitLedger::<Simulated>::new();
    let table = SplitTable::new(vec![(PartyId::new("a").unwrap(), 1)]).unwrap();
    ledger
        .append(
            10,
            table,
            RemainderRule::LargestRemainder {
                tie_break: TieBreak::EarliestInTable,
            },
            None,
        )
        .unwrap();
    let mut rec = ledger.entries()[0].to_record();
    rec.parts = (0..10_001).map(|i| (format!("p{i}"), 0)).collect();
    let err = ref_payout_split::SplitEntry::<Simulated>::from_record(rec).unwrap_err();
    assert!(
        matches!(err, SplitError::BadRecord(_)),
        "oversized parts error class: {err:?}"
    );
    // Same for an oversized table in a record.
    let mut rec2 = ledger.entries()[0].to_record();
    rec2.table = (0..10_001).map(|i| (format!("p{i}"), 1)).collect();
    let err2 = ref_payout_split::SplitEntry::<Simulated>::from_record(rec2).unwrap_err();
    assert!(
        matches!(err2, SplitError::BadRecord(_)),
        "oversized table error class: {err2:?}"
    );
}

#[test]
fn defect_serde_error_echo_unbounded() {
    // Unknown-field names inside rule/entry were echoed whole by
    // serde error messages into the organelle error.
    let mut a = split_input();
    a["rule"][format!("x{}", "y".repeat(5000))] = json!(1);
    let e = call("split", a).unwrap_err();
    assert!(e.message.len() < 200, "rule echo {} chars", e.message.len());
    let out = call("split", split_input()).unwrap();
    let mut entry = out["entry"].clone();
    entry[format!("z{}", "w".repeat(5000))] = json!(1);
    let e = call("verify_entry", json!({"entry": entry})).unwrap_err();
    assert!(
        e.message.len() < 200,
        "entry echo {} chars",
        e.message.len()
    );
}

#[test]
fn guard_u64_max_gross_and_weights_exact() {
    // Overflow guard: gross and weights at u64::MAX stay exact in
    // u128 intermediates; parts sum to the gross exactly.
    let table = SplitTable::new(vec![
        (PartyId::new("a").unwrap(), u64::MAX),
        (PartyId::new("b").unwrap(), u64::MAX),
        (PartyId::new("c").unwrap(), 1),
    ])
    .unwrap();
    let parts = compute_split(
        u64::MAX,
        &table,
        &RemainderRule::LargestRemainder {
            tie_break: TieBreak::LowestPartyId,
        },
    )
    .unwrap();
    let sum: u128 = parts.iter().map(|(_, c)| *c as u128).sum();
    assert_eq!(sum, u64::MAX as u128);
    // Floors are (MAX-1)/2 each for a/b and 0 for c; the single
    // leftover cent goes to c, whose fractional remainder is
    // largest. Exact, not float-rounded.
    assert_eq!(parts[0].1, (u64::MAX - 1) / 2);
    assert_eq!(parts[1].1, (u64::MAX - 1) / 2);
    assert_eq!(parts[2].1, 1);
}
