use ref_percyphon_comms::handle_op;
use serde_json::json;
#[test]
fn classify_bps_exact() {
    let one = handle_op("classify", &json!({"text": "wireguard"})).unwrap();
    assert_eq!(
        one,
        json!({"pattern_class": "vpn", "confidence_bps": 10,
        "signals": ["vpn_protocol"]})
    );
    let two = handle_op("classify", &json!({"text": "wireguard kill switch"})).unwrap();
    assert_eq!(two["confidence_bps"], json!(50));
    assert_eq!(two["signals"], json!(["vpn_protocol", "kill_switch"]));
    let three = handle_op(
        "classify",
        &json!({"text": "wireguard kill switch exit node"}),
    )
    .unwrap();
    assert_eq!(three["confidence_bps"], json!(69));
    let five = handle_op(
        "classify",
        &json!({"text": "wireguard nordvpn vpn exit node kill switch"}),
    )
    .unwrap();
    assert_eq!(five["confidence_bps"], json!(150));
    assert_eq!(five["signals"].as_array().unwrap().len(), 5);
}
#[test]
fn classify_classes_and_tie_exact() {
    let proxy = handle_op("classify", &json!({"text": "SOCKS5 proxy server"})).unwrap();
    assert_eq!(
        proxy,
        json!({"pattern_class": "proxy", "confidence_bps": 69,
        "signals": ["socks5_proxy", "http_proxy", "proxy_generic"]})
    );
    let burn = handle_op("classify", &json!({"text": "burner phone, prepaid sim"})).unwrap();
    assert_eq!(burn["pattern_class"], json!("burn_phone"));
    assert_eq!(burn["confidence_bps"], json!(50));
    let none = handle_op("classify", &json!({"text": "hello world"})).unwrap();
    assert_eq!(
        none,
        json!({"pattern_class": "none", "confidence_bps": 0, "signals": []})
    );
    // 1-1 tie: first class in table order wins (strict >).
    let tie = handle_op("classify", &json!({"text": "wireguard socks5"})).unwrap();
    assert_eq!(tie["pattern_class"], json!("vpn"));
}
#[test]
fn batch_exact() {
    let out = handle_op(
        "batch",
        &json!({"texts": ["wireguard", "hello", "tor browser .onion"]}),
    )
    .unwrap();
    let r = out["results"].as_array().unwrap();
    assert_eq!(r.len(), 3);
    assert_eq!(r[0]["pattern_class"], json!("vpn"));
    assert_eq!(r[1]["pattern_class"], json!("none"));
    assert_eq!(r[2]["pattern_class"], json!("anonymous_relay"));
    assert_eq!(
        handle_op("batch", &json!({"texts": []})).unwrap(),
        json!({"results": []})
    );
}
#[test]
fn enrich_exact() {
    let row = json!({"vuuid": "v1", "name": "N", "persona": "p", "alias": null,
        "ternary_state": "candidate", "relevance_confidence_bps": 42, "seed": 7,
        "authority": "auth", "slots": [1, 2, 3]});
    let out = handle_op("enrich", &json!({"row": row, "text": "a".repeat(250)})).unwrap();
    assert_eq!(out["vuuid"], json!("v1"));
    assert_eq!(out["alias"], json!(null));
    assert_eq!(out["slot_count"], json!(3));
    assert_eq!(
        out["enriched_text_snippet"]
            .as_str()
            .unwrap()
            .chars()
            .count(),
        200
    );
    assert_eq!(out["mutation_class"], json!("read_only"));
    assert_eq!(out["schema"], json!("lucidota.percyphon.comms_filter.v1"));
    assert_eq!(out["comms_classification"]["pattern_class"], json!("none"));
}
#[test]
fn classify_batch_malformed_rejected() {
    for bad in [
        json!({}),
        json!({"text": 7}),
        json!({"text": null}),
        json!({"text": ["wireguard"]}),
        json!("wireguard"),
    ] {
        assert!(handle_op("classify", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({}),
        json!({"texts": "wireguard"}),
        json!({"texts": ["ok", 7]}),
        json!({"texts": [null]}),
    ] {
        assert!(handle_op("batch", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("nope", &json!({"text": "x"})).is_err());
}
#[test]
fn enrich_malformed_row_rejected() {
    let good = json!({"vuuid": "v1", "name": "N", "persona": "p", "alias": "a",
        "ternary_state": "candidate", "relevance_confidence_bps": 42, "seed": 7,
        "authority": "auth", "slots": []});
    for bad_row in [
        json!(null),
        json!("row"),
        json!([1]),
        json!({}),
        json!({"vuuid": "v1"}),
    ] {
        assert!(handle_op("enrich", &json!({"row": bad_row, "text": "x"})).is_err());
    }
    for (k, v) in [
        ("vuuid", json!(7)),
        ("vuuid", json!("")),
        ("name", json!(null)),
        ("persona", json!(7)),
        ("alias", json!(true)),
        ("ternary_state", json!("")),
        ("authority", json!(7)),
        ("relevance_confidence_bps", json!("42")),
        ("relevance_confidence_bps", json!(-1)),
        ("relevance_confidence_bps", json!(1.5)),
        ("seed", json!(null)),
        ("seed", json!(true)),
        ("slots", json!("3")),
        ("slots", json!(null)),
    ] {
        let mut row = good.clone();
        row[k] = v;
        assert!(
            handle_op("enrich", &json!({"row": row, "text": "x"})).is_err(),
            "{k}"
        );
    }
    let mut row = good.clone();
    row.as_object_mut().unwrap().remove("seed");
    assert!(handle_op("enrich", &json!({"row": row, "text": "x"})).is_err());
    assert!(handle_op("enrich", &json!({"row": good})).is_err());
}
