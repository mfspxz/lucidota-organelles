use ref_patternalysis::handle_op;
use serde_json::json;
#[test]
fn digest_exact() {
    let o = handle_op(
        "digest",
        &json!({"rows":[
        {"file":"src/a.rs","finding":"bad  thing\n here"},
        {"file":"BOOKS/x.md","finding":"noise"},
        {"file":"src/b.rs","finding":"other"},
        {"file":"x/__pycache__/y.pyc","finding":"noise2"}]}),
    )
    .unwrap();
    assert_eq!(o["raw_count"], json!(4));
    assert_eq!(o["real_count"], json!(2));
    assert_eq!(
        o["digest"],
        json!("src/a.rs: bad thing here\nsrc/b.rs: other")
    );
    let long = "x".repeat(200);
    let o = handle_op("digest", &json!({"rows":[{"file":"f","finding":long}]})).unwrap();
    assert_eq!(o["digest"].as_str().unwrap().len(), 3 + 140);
    let o = handle_op("digest", &json!({"rows":[]})).unwrap();
    assert_eq!(o, json!({"raw_count":0,"real_count":0,"digest":""}));
}
#[test]
fn lenses_exact() {
    let o = handle_op("lenses", &json!({})).unwrap();
    let l = o["lenses"].as_array().unwrap();
    assert_eq!(l.len(), 20);
    assert_eq!(l[0]["title"], json!("Severity & volume"));
    assert_eq!(l[19]["title"], json!("Executive verdict"));
}
#[test]
fn payload_exact() {
    let o = handle_op(
        "payload",
        &json!({"lens_index":0,"real_count":2,"digest":"a: x\nb: y"}),
    )
    .unwrap();
    assert_eq!(o["model"], json!("llama-3.3-70b-versatile"));
    assert_eq!(o["temperature"], json!(0.2));
    assert_eq!(o["max_tokens"], json!(650));
    assert_eq!(o["messages"][0]["role"], json!("system"));
    assert_eq!(o["messages"][1]["content"], json!(
        "LENS: Severity & volume\nReal ROT/STENCH/WHIFF mix; what kind of bullshit dominates.\n\nFINDINGS (2):\na: x\nb: y"));
    let o = handle_op(
        "payload",
        &json!({"lens_index":19,"real_count":0,"digest":""}),
    )
    .unwrap();
    assert!(o["messages"][1]["content"]
        .as_str()
        .unwrap()
        .starts_with("LENS: Executive verdict\n"));
}
#[test]
fn retry_policy_exact() {
    assert_eq!(
        handle_op("retry_policy", &json!({"attempt":0,"status":429})).unwrap(),
        json!({"action":"retry","sleep_secs":4})
    );
    assert_eq!(
        handle_op("retry_policy", &json!({"attempt":2,"status":503})).unwrap(),
        json!({"action":"retry","sleep_secs":12})
    );
    assert_eq!(
        handle_op("retry_policy", &json!({"attempt":1,"status":403})).unwrap(),
        json!({"action":"retry","sleep_secs":8})
    );
    assert_eq!(
        handle_op("retry_policy", &json!({"attempt":0,"status":null})).unwrap(),
        json!({"action":"retry","sleep_secs":3})
    );
    assert_eq!(
        handle_op("retry_policy", &json!({"attempt":0,"status":500})).unwrap(),
        json!({"action":"fail","result":"(lens failed: HTTP 500)"})
    );
    assert_eq!(
        handle_op("retry_policy", &json!({"attempt":7,"status":429})).unwrap(),
        json!({"action":"fail","result":"(lens failed: exhausted retries)"})
    );
}
#[test]
fn digest_payload_malformed_rejected() {
    for inp in [
        json!({}),
        json!({"rows":"x"}),
        json!({"rows":[null]}),
        json!({"rows":["x"]}),
        json!({"rows":[{"finding":"x"}]}),
        json!({"rows":[{"file":"f"}]}),
        json!({"rows":[{"file":7,"finding":"x"}]}),
        json!({"rows":[{"file":"f","finding":7}]}),
        json!({"rows":[{"file":"","finding":"x"}]}),
    ] {
        assert!(handle_op("digest", &inp).is_err(), "{inp}");
    }
    for inp in [
        json!({"lens_index":20,"real_count":0,"digest":""}),
        json!({"lens_index":-1,"real_count":0,"digest":""}),
        json!({"lens_index":"0","real_count":0,"digest":""}),
        json!({"lens_index":0,"digest":""}),
        json!({"lens_index":0,"real_count":"2","digest":"x"}),
        json!({"lens_index":0,"real_count":-1,"digest":"x"}),
        json!({"lens_index":0,"real_count":1.5,"digest":"x"}),
        json!({"lens_index":0,"real_count":null,"digest":""}),
        json!({"lens_index":0,"real_count":2,"digest":""}),
        json!({"lens_index":0,"real_count":0,"digest":7}),
    ] {
        assert!(handle_op("payload", &inp).is_err(), "{inp}");
    }
}
#[test]
fn retry_malformed_rejected() {
    for inp in [
        json!({"status":429}),
        json!({"attempt":"0","status":429}),
        json!({"attempt":-1,"status":429}),
        json!({"attempt":1.5,"status":429}),
        json!({"attempt":true,"status":429}),
        json!({"attempt":0}),
        json!({"attempt":0,"status":"429"}),
        json!({"attempt":0,"status":true}),
        json!({"attempt":0,"status":99}),
        json!({"attempt":0,"status":600}),
        json!({"attempt":0,"status":429.0}),
    ] {
        assert!(handle_op("retry_policy", &inp).is_err(), "{inp}");
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
