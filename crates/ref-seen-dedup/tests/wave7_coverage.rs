// Wave7 thin-coverage: ref-seen-dedup had 1 manifest test / 287 src LOC.
// Hash expectations computed independently with python hashlib.
use ref_seen_dedup::handle_op;
use serde_json::json;

#[test]
fn normalize_url_canonical_form() {
    let out = handle_op(
        "normalize_url",
        &json!({"url": "HTTPS://Example.COM:443/a/b?utm_source=x&b=2&a=1#frag"}),
    )
    .unwrap();
    assert_eq!(out["url"], "https://example.com/a/b?a=1&b=2");
    // Default http port dropped, non-default kept, missing path -> /.
    assert_eq!(
        handle_op("normalize_url", &json!({"url": "http://EXAMPLE.com:80"})).unwrap()["url"],
        "http://example.com/"
    );
    assert_eq!(
        handle_op(
            "normalize_url",
            &json!({"url": "http://example.com:8080/x?gclid=zzz"})
        )
        .unwrap()["url"],
        "http://example.com:8080/x"
    );
    // All tracking params dropped -> no dangling '?'.
    assert_eq!(
        handle_op(
            "normalize_url",
            &json!({"url": "https://e.com/p?utm_medium=m&fbclid=f"})
        )
        .unwrap()["url"],
        "https://e.com/p"
    );
    // Non-http input returned trimmed, unchanged.
    assert_eq!(
        handle_op("normalize_url", &json!({"url": "  ftp://E.com/X  "})).unwrap()["url"],
        "ftp://E.com/X"
    );
}

#[test]
fn item_id_blake2b_exact() {
    let out = handle_op(
        "item_id",
        &json!({"title": " T ", "summary": "S",
                "url": "https://Example.com/a?b=2&a=1&utm_campaign=c"}),
    )
    .unwrap();
    assert_eq!(
        out["canonical"],
        "{\"summary\":\"S\",\"title\":\"T\",\"url\":\"https://example.com/a?a=1&b=2\"}"
    );
    // hashlib.blake2b(canon, digest_size=64).hexdigest()[:64]
    assert_eq!(
        out["id"],
        "2fc6a7e755ccd1f3062bd6f27c5a1af9e1c4b3847b72a84d4e7e694db5cc49b8"
    );
    // Same item, different tracking noise -> same id (dedup property).
    let again = handle_op(
        "item_id",
        &json!({"title": "T", "summary": "S",
                "url": "https://example.com/a?a=1&b=2"}),
    )
    .unwrap();
    assert_eq!(out["id"], again["id"]);
}

#[test]
fn item_id_escapes_canonical_json() {
    let out = handle_op(
        "item_id",
        &json!({"title": "a\"b\nc", "summary": "s\\t", "url": "https://e.com/"}),
    )
    .unwrap();
    assert_eq!(
        out["canonical"],
        "{\"summary\":\"s\\\\t\",\"title\":\"a\\\"b\\nc\",\"url\":\"https://e.com/\"}"
    );
    assert_eq!(out["id"].as_str().unwrap().len(), 64);
}

#[test]
fn triple_id_sha256_exact_and_defaults() {
    let out = handle_op(
        "triple_id",
        &json!({"subject": "a", "verb": "knows", "object": "b",
                "valid_from": 10, "valid_to": 20}),
    )
    .unwrap();
    assert_eq!(
        out["id"],
        "e1a522e0c51804424265868abfb042458f1d8e2c6e73db1d907a71d3b403b45d"
    );
    let def = handle_op(
        "triple_id",
        &json!({"subject": "a", "verb": "v", "object": "b"}),
    )
    .unwrap();
    assert_eq!(
        def["canonical"],
        "{\"subject\":\"a\",\"verb\":\"v\",\"object\":\"b\",\"valid_from\":0,\"valid_to\":9223372036854775807}"
    );
    assert_eq!(
        def["id"],
        "b3f8b5ae49f3099516ccecb6448db1f2dec2663a153426dd5e9d954813156820"
    );
}

#[test]
fn load_krx_tolerates_triple_fails_closed() {
    let good = "a".repeat(64);
    let good2 = "0123456789abcdef".repeat(4);
    let text = format!("{good}\n\n{good}\nnot-hex\n{good2}\n");
    let krx = handle_op("load", &json!({"text": text, "mode": "krx"})).unwrap();
    assert_eq!(krx["ok"], true);
    assert_eq!(krx["len"], 2); // duplicate collapsed
    assert_eq!(krx["rejected"], 1);
    assert_eq!(krx["seen"][0], good);
    let triple = handle_op("load", &json!({"text": text, "mode": "triple"})).unwrap();
    assert_eq!(triple["ok"], false);
    assert_eq!(triple["rejected"], 1);
    // Clean triple load succeeds.
    let clean = handle_op(
        "load",
        &json!({"text": format!("{good}\n"), "mode": "triple"}),
    )
    .unwrap();
    assert_eq!(clean["ok"], true);
    assert_eq!(clean["len"], 1);
}

#[test]
fn check_order_appended_and_within_batch_dedup() {
    let out = handle_op(
        "check",
        &json!({"seen": ["x"], "ids": ["x", "y", "y", "z"]}),
    )
    .unwrap();
    let news: Vec<bool> = out["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["new"].as_bool().unwrap())
        .collect();
    assert_eq!(news, vec![false, true, false, true]);
    assert_eq!(out["appended"], json!(["y", "z"]));
    assert_eq!(out["len"], 3);
    assert!(handle_op("nope", &json!({})).is_err());
}
