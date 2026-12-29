//! NIM-296 row 18 (C1+C2): scoped seal replay, capacity fail-closed.
use ref_replay_registry::*;
#[test]
fn c1_r018_first_then_replay_and_scope_separation() {
    let mut r = Registry::new(MemoryStore::new(), Retention::unbounded());
    let seal = seal_of(b"artifact");
    assert!(r.present(&seal, 100).unwrap().is_first());
    let v = r.present(&seal.to_uppercase(), 200).unwrap();
    assert!(v.is_replay(), "case-normalized seal replays");
    assert_eq!(v.record().first_seen_ms, 100);
    assert_eq!(v.record().presentations, 2);
    // Same seal, different scope = distinct first; same scope = replay.
    let s1 = SealScope::new("dom", "alice", "sign", "digest1").unwrap();
    let s2 = SealScope::new("dom", "bob", "sign", "digest1").unwrap();
    assert!(r.present_scoped(&s1, &seal, 300).unwrap().is_first());
    assert!(r.present_scoped(&s2, &seal, 300).unwrap().is_first());
    assert!(r.present_scoped(&s1, &seal, 400).unwrap().is_replay());
    // Field-boundary forgery: ("ab","c") vs ("a","bc") differ.
    let a = SealScope::new("ab", "c", "p", "d").unwrap();
    let b = SealScope::new("a", "bc", "p", "d").unwrap();
    assert_ne!(a.bound_key(&seal).unwrap(), b.bound_key(&seal).unwrap());
}
#[test]
fn c2_r018_malformed_empty_scope_and_saturation_fail_closed() {
    let mut r = Registry::new(MemoryStore::new(), Retention::new(None, Some(1)).unwrap());
    assert!(r.present("not-hex", 0).is_err());
    assert!(r.present("", 0).is_err());
    assert!(SealScope::new("", "a", "p", "d").is_err());
    assert!(SealScope::new("d", " ", "p", "d").is_err());
    let s1 = seal_of(b"one");
    assert!(r.present(&s1, 0).unwrap().is_first());
    // At capacity: new seal refused, held seal still detected as replay.
    assert!(r.present(&seal_of(b"two"), 1).is_err());
    assert!(r.present(&s1, 2).unwrap().is_replay());
    assert_eq!(r.stats().unwrap().count, 1);
}
