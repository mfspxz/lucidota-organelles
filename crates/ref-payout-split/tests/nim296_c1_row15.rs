//! NIM-296 C1 row15 adjudication pin: P103 invented API shapes
//! (source absent from prompt) — DISPROVEN; real crate contract:
//! exact integer split, zero-weight party gets zero, negative control
//! duplicate/empty party refused.
use ref_payout_split::{compute_split, PartyId, RemainderRule, SplitTable, TieBreak};

#[test]
fn row15_exact_split_and_zero_weight() {
    let table = SplitTable::new(vec![
        (PartyId::new("a").unwrap(), 1),
        (PartyId::new("b").unwrap(), 1),
        (PartyId::new("z").unwrap(), 0),
    ])
    .unwrap();
    let rule = RemainderRule::LargestRemainder {
        tie_break: TieBreak::EarliestInTable,
    };
    let parts = compute_split(101, &table, &rule).unwrap();
    assert_eq!(parts.iter().map(|(_, c)| *c).sum::<u64>(), 101);
    assert_eq!(parts[2].1, 0, "zero-weight party must receive zero");
    assert!(parts[0].1 == 50 || parts[0].1 == 51);
}

#[test]
fn row15_negative_controls() {
    assert!(PartyId::new("").is_err());
    let dup = SplitTable::new(vec![
        (PartyId::new("a").unwrap(), 1),
        (PartyId::new("a").unwrap(), 1),
    ]);
    assert!(dup.is_err(), "duplicate party must be refused");
}
