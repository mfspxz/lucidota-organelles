use ref_ontology_414::handle_op;
use serde_json::json;

#[test]
fn count_exact() {
    let out = handle_op("count", &json!({})).unwrap();
    assert_eq!(out["symbols"], json!(414));
    assert_eq!(out["blocks"], json!(6));
    let counts: Vec<i64> = out["block_counts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["count"].as_i64().unwrap())
        .collect();
    assert_eq!(counts, vec![69, 70, 69, 68, 69, 69]);
    assert_eq!(counts.iter().sum::<i64>(), 414);
}

#[test]
fn lookup_exact() {
    for (symbol, index, block) in [
        (
            "FACT_OBSERVED",
            1,
            "Epistemology & Investigation (Diogenes)",
        ),
        (
            "DIOGENES_LANTERN_LIT",
            69,
            "Epistemology & Investigation (Diogenes)",
        ),
        ("PALANTIR_TRAP", 70, "Context & Narrative (Wizards)"),
        ("WIZARDS_WERE_WRONG", 139, "Context & Narrative (Wizards)"),
        ("ZERO_SLOP_CONSTANT", 140, "Logic & Code (Board Games)"),
        ("?3", 276, "Vulnerability & Trauma (cPTSD)"),
        ("SACRED_CONSENT_VIOLATION", 277, "The Substrate (The Flesh)"),
        ("INDY_READS_OVERRIDE", 346, "Generator Loop (The Void)"),
        ("THE_SPIRAL_IS_COMPLETE", 414, "Generator Loop (The Void)"),
    ] {
        let out = handle_op("lookup", &json!({"symbol": symbol})).unwrap();
        assert_eq!(out["symbol"], json!(symbol));
        assert_eq!(out["index"], json!(index), "{symbol}");
        assert_eq!(out["block"], json!(block), "{symbol}");
    }
    let unknown = handle_op("lookup", &json!({"symbol": "NOT_A_SYMBOL"})).unwrap();
    assert_eq!(unknown["index"], json!(null));
    assert_eq!(unknown["block"], json!(null));
}

#[test]
fn block_exact() {
    let out = handle_op(
        "block",
        &json!({"name": "Epistemology & Investigation (Diogenes)"}),
    )
    .unwrap();
    assert_eq!(out["count"], json!(69));
    assert_eq!(out["symbols"][0], json!("FACT_OBSERVED"));
    assert_eq!(out["symbols"][68], json!("DIOGENES_LANTERN_LIT"));
    let last = handle_op("block", &json!({"name": "Generator Loop (The Void)"})).unwrap();
    assert_eq!(last["count"], json!(69));
    assert_eq!(last["symbols"][68], json!("THE_SPIRAL_IS_COMPLETE"));
    assert!(handle_op("block", &json!({"name": "GO-50"})).is_err());
}

#[test]
fn symbols_slice_exact() {
    let all = handle_op("symbols", &json!({})).unwrap();
    assert_eq!(all["total"], json!(414));
    assert_eq!(all["symbols"].as_array().unwrap().len(), 414);
    assert_eq!(all["symbols"][0], json!("FACT_OBSERVED"));
    assert_eq!(all["symbols"][413], json!("THE_SPIRAL_IS_COMPLETE"));
    // All 414 symbols are unique: 414 is its own system, no collapsed dupes.
    let mut uniq: Vec<&str> = all["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect();
    uniq.sort();
    uniq.dedup();
    assert_eq!(uniq.len(), 414);
    let slice = handle_op("symbols", &json!({"offset": 68, "limit": 2})).unwrap();
    assert_eq!(
        slice["symbols"],
        json!(["DIOGENES_LANTERN_LIT", "PALANTIR_TRAP"])
    );
    let beyond = handle_op("symbols", &json!({"offset": 1000, "limit": 5})).unwrap();
    assert_eq!(beyond["symbols"], json!([]));
    let zero = handle_op("symbols", &json!({"offset": 0, "limit": 0})).unwrap();
    assert_eq!(zero["symbols"], json!([]));
}

#[test]
fn lookup_block_malformed_rejected() {
    for bad in [
        json!({"symbol": ""}),
        json!({"symbol": "   "}),
        json!({"symbol": 7}),
        json!({}),
    ] {
        assert!(handle_op("lookup", &bad).is_err(), "{bad}");
    }
    for bad in [json!({"name": ""}), json!({"name": 7}), json!({})] {
        assert!(handle_op("block", &bad).is_err(), "{bad}");
    }
}

#[test]
fn symbols_malformed_rejected() {
    for bad in [
        json!({"offset": -1}),
        json!({"offset": 1.5}),
        json!({"offset": "1"}),
        json!({"offset": true}),
        json!({"offset": null}),
        json!({"limit": -1}),
        json!({"limit": 2.5}),
        json!({"limit": "2"}),
        json!({"limit": false}),
        json!({"limit": null}),
    ] {
        assert!(handle_op("symbols", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
