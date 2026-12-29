use ref_eventd_kernels::handle_op;
use serde_json::json;

#[test]
fn debounce_exact() {
    // d=2000: event 0 fires 0+1000+2000=3000, cooldown to 5000 (500 consumed
    // as <=fire); 10000 fires 13000.
    let out = handle_op(
        "debounce_sim",
        &json!({"events_ms": [10000, 0, 500], "debounce_secs": 2}),
    )
    .unwrap();
    assert_eq!(out["fires_ms"], json!([3000, 13000]));
    assert_eq!(out["debounce_ms"], json!(2000));
    // Floor: debounce 0 -> 2s. Absent debounce defaults to 10s.
    let floored = handle_op(
        "debounce_sim",
        &json!({"events_ms": [0], "debounce_secs": 0}),
    )
    .unwrap();
    assert_eq!(floored["fires_ms"], json!([3000]));
    let defaulted = handle_op("debounce_sim", &json!({"events_ms": [0]})).unwrap();
    assert_eq!(defaulted["fires_ms"], json!([11000]));
    // Event inside cooldown (4000 < 5000) is dropped; event exactly at
    // cooldown end (5000) fires again at 8000.
    let cool = handle_op(
        "debounce_sim",
        &json!({"events_ms": [0, 4000], "debounce_secs": 2}),
    )
    .unwrap();
    assert_eq!(cool["fires_ms"], json!([3000]));
    let edge = handle_op(
        "debounce_sim",
        &json!({"events_ms": [0, 5000], "debounce_secs": 2}),
    )
    .unwrap();
    assert_eq!(edge["fires_ms"], json!([3000, 8000]));
    let empty = handle_op(
        "debounce_sim",
        &json!({"events_ms": [], "debounce_secs": 2}),
    )
    .unwrap();
    assert_eq!(empty["fires_ms"], json!([]));
}

#[test]
fn ledger_exact() {
    let out = handle_op(
        "ledger_chunk",
        &json!({"data": "a\nbb\npartial", "offset": 0, "pattern": "", "path": "p"}),
    )
    .unwrap();
    assert_eq!(out["fired"][0]["line"], json!("a"));
    assert_eq!(out["fired"][0]["source_key"], json!("ledger:p:0"));
    assert_eq!(out["fired"][1]["line"], json!("bb"));
    assert_eq!(out["fired"][1]["source_key"], json!("ledger:p:2"));
    assert_eq!(out["new_offset"], json!(5));
    assert_eq!(out["rotated"], json!(false));
    // Faithful quirk: pattern-mismatch and empty lines do NOT advance
    // line_off, so the matching second line still keys at offset 0.
    let pat = handle_op(
        "ledger_chunk",
        &json!({"data": "ax\nbx\n", "offset": 0, "pattern": "b", "path": "p"}),
    )
    .unwrap();
    assert_eq!(pat["fired"].as_array().unwrap().len(), 1);
    assert_eq!(pat["fired"][0]["source_key"], json!("ledger:p:0"));
    assert_eq!(pat["new_offset"], json!(6));
    let blank = handle_op(
        "ledger_chunk",
        &json!({"data": "\n\nx\n", "offset": 0, "pattern": "", "path": "p"}),
    )
    .unwrap();
    assert_eq!(blank["fired"][0]["source_key"], json!("ledger:p:0"));
    // Rotation: offset beyond length resets to 0 and replays.
    let rot = handle_op(
        "ledger_chunk",
        &json!({"data": "x\n", "offset": 99, "pattern": "", "path": "p"}),
    )
    .unwrap();
    assert_eq!(rot["rotated"], json!(true));
    assert_eq!(rot["fired"][0]["line"], json!("x"));
    assert_eq!(rot["new_offset"], json!(2));
    // Partial line only: nothing fired, offset unmoved.
    let partial = handle_op(
        "ledger_chunk",
        &json!({"data": "abc", "offset": 0, "pattern": "", "path": "p"}),
    )
    .unwrap();
    assert_eq!(partial["fired"], json!([]));
    assert_eq!(partial["new_offset"], json!(0));
}

#[test]
fn interval_exact() {
    // sha256("hello") known vector.
    let hash = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    let out = handle_op(
        "interval_decision",
        &json!({"code": 0, "output": "hello", "fire_on_exit": []}),
    )
    .unwrap();
    assert_eq!(out["fire"], json!(true));
    assert_eq!(out["kind"], json!("watch.fired"));
    assert_eq!(out["hash"], json!(hash));
    assert_eq!(out["hash_written"], json!(false));
    // Listed exit code fires as watch.fired; unlisted nonzero is watch.error.
    let listed = handle_op(
        "interval_decision",
        &json!({"code": 2, "output": "hello", "fire_on_exit": [2]}),
    )
    .unwrap();
    assert_eq!(listed["fire"], json!(true));
    assert_eq!(listed["kind"], json!("watch.fired"));
    let unlisted = handle_op(
        "interval_decision",
        &json!({"code": 2, "output": "hello", "fire_on_exit": [3]}),
    )
    .unwrap();
    assert_eq!(unlisted["fire"], json!(true));
    assert_eq!(unlisted["kind"], json!("watch.error"));
    // on_change_only with identical prev hash: no fire, no write.
    let same = handle_op(
        "interval_decision",
        &json!({"code": 0, "output": "hello", "fire_on_exit": [9],
                "on_change_only": true, "prev_hash": hash}),
    )
    .unwrap();
    assert_eq!(same["fire"], json!(false));
    assert_eq!(same["hash_written"], json!(false));
    let changed = handle_op(
        "interval_decision",
        &json!({"code": 0, "output": "hello", "fire_on_exit": [9],
                "on_change_only": true, "prev_hash": "old"}),
    )
    .unwrap();
    assert_eq!(changed["fire"], json!(true));
    assert_eq!(changed["hash_written"], json!(true));
    let custom = handle_op(
        "interval_decision",
        &json!({"code": 0, "output": "hello", "fire_on_exit": [0],
                "emit_kind": "watch.custom"}),
    )
    .unwrap();
    assert_eq!(custom["kind"], json!("watch.custom"));
}

#[test]
fn ignore_and_effective_exact() {
    let skip = handle_op(
        "ignore_filter",
        &json!({"paths": ["a/target/b", "src/main.rs"], "ignore_dirs": ["target"]}),
    )
    .unwrap();
    assert_eq!(skip["skip"], json!(true));
    let keep = handle_op(
        "ignore_filter",
        &json!({"paths": ["src/targetx/b"], "ignore_dirs": ["target"]}),
    )
    .unwrap();
    assert_eq!(keep["skip"], json!(false));
    let none = handle_op(
        "ignore_filter",
        &json!({"paths": [], "ignore_dirs": ["target"]}),
    )
    .unwrap();
    assert_eq!(none["skip"], json!(false));
    let eff = handle_op("effective", &json!({})).unwrap();
    assert_eq!(eff["debounce_secs"], json!(10));
    assert_eq!(eff["every_secs"], json!(30));
    assert_eq!(eff["ledger_poll_secs"], json!(5));
    let floored = handle_op("effective", &json!({"debounce_secs": 1, "every_secs": 10})).unwrap();
    assert_eq!(floored["debounce_secs"], json!(2));
    assert_eq!(floored["every_secs"], json!(30));
    let set = handle_op("effective", &json!({"debounce_secs": 5, "every_secs": 60})).unwrap();
    assert_eq!(set["debounce_secs"], json!(5));
    assert_eq!(set["every_secs"], json!(60));
}

#[test]
fn malformed_debounce_and_ledger_rejected() {
    for bad in [
        json!({"events_ms": [0], "debounce_secs": "2"}),
        json!({"events_ms": [0], "debounce_secs": -1}),
        json!({"events_ms": [0], "debounce_secs": 2.5}),
        json!({"events_ms": [0, "x"], "debounce_secs": 2}),
        json!({"events_ms": [0, 1.5], "debounce_secs": 2}),
        json!({"events_ms": "0", "debounce_secs": 2}),
        // debounce_ms multiplication overflow.
        json!({"events_ms": [0], "debounce_secs": 18446744073709551615u64}),
        // fire-time overflow.
        json!({"events_ms": [9223372036854775807i64], "debounce_secs": 2}),
    ] {
        assert!(handle_op("debounce_sim", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({"data": "x\n", "offset": "0", "pattern": "", "path": "p"}),
        json!({"data": "x\n", "offset": -1, "pattern": "", "path": "p"}),
        json!({"data": "x\n", "offset": 0, "pattern": 7, "path": "p"}),
        json!({"data": "x\n", "offset": 0, "pattern": "", "path": 7}),
        // Offset inside a multi-byte char must not panic on slicing.
        json!({"data": "é\n", "offset": 1, "pattern": "", "path": "p"}),
        json!({"offset": 0, "pattern": "", "path": "p"}),
    ] {
        assert!(handle_op("ledger_chunk", &bad).is_err(), "{bad}");
    }
}

#[test]
fn malformed_interval_ignore_effective_rejected() {
    for bad in [
        json!({"code": "0", "output": "hello"}),
        json!({"code": 0, "output": "hello", "fire_on_exit": "2"}),
        json!({"code": 0, "output": "hello", "fire_on_exit": ["2"]}),
        json!({"code": 0, "output": "hello", "on_change_only": "true"}),
        json!({"code": 0, "output": "hello", "on_change_only": true, "prev_hash": 7}),
        json!({"code": 0, "output": "hello", "emit_kind": 7}),
        json!({"code": 0, "output": "hello", "emit_kind": "  "}),
    ] {
        assert!(handle_op("interval_decision", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({"paths": ["a/target/b"], "ignore_dirs": "target"}),
        json!({"paths": ["a/target/b"], "ignore_dirs": [7]}),
        json!({"paths": ["a/target/b"], "ignore_dirs": [""]}),
        json!({"paths": [7], "ignore_dirs": ["target"]}),
        json!({"ignore_dirs": ["target"]}),
    ] {
        assert!(handle_op("ignore_filter", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({"debounce_secs": "5"}),
        json!({"every_secs": -1}),
        json!({"every_secs": 1.5}),
    ] {
        assert!(handle_op("effective", &bad).is_err(), "{bad}");
    }
}
