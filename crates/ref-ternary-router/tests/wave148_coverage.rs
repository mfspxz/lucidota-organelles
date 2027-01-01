//! Wave148 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_ternary_router::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-ternary-router"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let data = input.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let out = child.wait_with_output().unwrap();
    let _ = writer.join();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}
fn msg(op: &str, v: &serde_json::Value) -> String {
    handle_op(op, v).unwrap_err().message
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave148() {
    // Fallback chains, defaults, stamps overwritten, truncation, nulls.
    let o = handle_op("route_packet", &json!({"packet":{"text_surface":"","raw_command":"cmd","normalized_intent":"","intent":"greet","source":null,"ontology_terms":null,"payload":null},"route":{"engine_channel":"spoof","outbound_state":"sent","target":"cpu"}})).unwrap();
    assert_eq!(o["backend_text"], json!("cmd"));
    assert_eq!(o["backend_intent"], json!("greet"));
    assert_eq!(o["route"]["engine_channel"], json!("cpu_fairyfuse_ternary"));
    assert_eq!(o["route"]["outbound_state"], json!("draft_only"));
    assert_eq!(o["route"]["target"], json!("cpu"));
    assert_eq!(o["backend_context"]["source"], json!(null));
    assert_eq!(o["backend_context"]["ontology_terms"], json!([]));
    assert_eq!(o["backend_context"]["payload"], json!({}));
    let o = handle_op(
        "route_packet",
        &json!({"packet":{"text":"a".repeat(5000)},"route":{}}),
    )
    .unwrap();
    assert_eq!(o["backend_intent"], json!("bytewax_rete_bandit"));
    assert_eq!(o["backend_text"].as_str().unwrap().chars().count(), 4096);
    assert_eq!(
        handle_op("parse_context", &json!({})).unwrap()["context"],
        json!({})
    );
    assert_eq!(
        handle_op("parse_context", &json!({"text":""})).unwrap()["context"],
        json!({})
    );
    assert_eq!(
        handle_op(
            "parse_context",
            &json!({"text":"{\"a\":[1,2.5,true,null]}"})
        )
        .unwrap()["context"],
        json!({"a":[1,2.5,true,null]})
    );
    let o = handle_op(
        "heartbeat",
        &json!({"created_at":"t","cycle":0,"pid":1,"status":"ok"}),
    )
    .unwrap();
    assert_eq!(o["always_on"], json!(true));
    assert_eq!(o["cycle"], json!(0));
    assert_eq!(
        o["schema"],
        json!("lucidota.fairyfuse.ternary_router_heartbeat.v1")
    );
}

#[test]
fn extended_invisibles_echo_and_identity() {
    // Extended invisible set leaked through unknown-op/field echoes and
    // passed identity checks as distinct intents/sources/terms/statuses.
    let bad_op = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let m = msg(&bad_op, &json!({}));
    assert!(
        !m.contains('\u{e0100}') && !m.contains('\u{3164}') && !m.contains('\u{2800}'),
        "leaked {m:?}"
    );
    assert!(m.contains("unknown op") && m.contains('x'), "{m}");
    assert!(m.contains('\u{2026}'), "no truncation marker {m}");
    let m = msg("parse_context", &json!({"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    let m = msg(
        "route_packet",
        &json!({"packet":{"bogus\u{fe0f}":1},"route":{}}),
    );
    assert!(!m.contains('\u{fe0f}') && m.contains("bogus"), "{m}");
    for bad in [
        "a\u{e0100}",
        "a\u{3164}\u{2800}",
        "a\u{034f}",
        "a\u{fe0f}",
        "a\u{115f}",
        "a\u{e0041}",
        "a\u{2065}",
        "a\u{ffa0}",
    ] {
        for pkt in [
            json!({"intent":bad}),
            json!({"source":bad}),
            json!({"source_ref":bad}),
            json!({"epistemic_flag":bad}),
            json!({"ontology_terms":[bad]}),
        ] {
            assert!(
                handle_op("route_packet", &json!({"packet":pkt,"route":{}})).is_err(),
                "{pkt}"
            );
        }
        assert!(
            handle_op(
                "heartbeat",
                &json!({"created_at":bad,"cycle":1,"pid":2,"status":"ok"})
            )
            .is_err(),
            "{bad:?}"
        );
        assert!(
            handle_op(
                "heartbeat",
                &json!({"created_at":"t","cycle":1,"pid":2,"status":bad})
            )
            .is_err(),
            "{bad:?}"
        );
    }
}

#[test]
fn missing_null_mistyped_distinct() {
    // parse_context text: missing/empty pinned to {}, null vs mistyped named.
    has(&msg("parse_context", &json!({"text":null})), "text", "null");
    has(&msg("parse_context", &json!({"text":42})), "text", "number");
    has(&msg("parse_context", &json!({"text":[]})), "text", "array");
    // route_packet packet/route presence and shape.
    has(
        &msg("route_packet", &json!({"route":{}})),
        "packet",
        "missing",
    );
    has(
        &msg("route_packet", &json!({"packet":null,"route":{}})),
        "packet",
        "null",
    );
    has(
        &msg("route_packet", &json!({"packet":[],"route":{}})),
        "packet",
        "array",
    );
    has(
        &msg("route_packet", &json!({"packet":{}})),
        "route",
        "missing",
    );
    has(
        &msg("route_packet", &json!({"packet":{},"route":null})),
        "route",
        "null",
    );
    has(
        &msg("route_packet", &json!({"packet":{},"route":"x"})),
        "route",
        "string",
    );
    // Packet fields: null pinned-allowed, mistyped named; term indices.
    has(
        &msg("route_packet", &json!({"packet":{"intent":42},"route":{}})),
        "packet.intent",
        "number",
    );
    has(
        &msg(
            "route_packet",
            &json!({"packet":{"ontology_terms":"x"},"route":{}}),
        ),
        "ontology_terms",
        "string",
    );
    has(
        &msg(
            "route_packet",
            &json!({"packet":{"ontology_terms":["ok",null]},"route":{}}),
        ),
        "ontology_terms[1]",
        "null",
    );
    has(
        &msg(
            "route_packet",
            &json!({"packet":{"ontology_terms":["ok",42]},"route":{}}),
        ),
        "ontology_terms[1]",
        "number",
    );
    has(
        &msg(
            "route_packet",
            &json!({"packet":{"ontology_terms":["ok"," padded"]},"route":{}}),
        ),
        "ontology_terms[1]",
        "unpadded",
    );
    has(
        &msg("route_packet", &json!({"packet":{"payload":[]},"route":{}})),
        "payload",
        "array",
    );
    // Heartbeat fields.
    has(
        &msg("heartbeat", &json!({"cycle":1,"pid":2,"status":"ok"})),
        "created_at",
        "missing",
    );
    has(
        &msg(
            "heartbeat",
            &json!({"created_at":null,"cycle":1,"pid":2,"status":"ok"}),
        ),
        "created_at",
        "null",
    );
    has(
        &msg(
            "heartbeat",
            &json!({"created_at":"t","cycle":1,"pid":2,"status":42}),
        ),
        "status",
        "number",
    );
    has(
        &msg(
            "heartbeat",
            &json!({"created_at":"t","pid":2,"status":"ok"}),
        ),
        "cycle",
        "missing",
    );
    has(
        &msg(
            "heartbeat",
            &json!({"created_at":"t","cycle":null,"pid":2,"status":"ok"}),
        ),
        "cycle",
        "null",
    );
    has(
        &msg(
            "heartbeat",
            &json!({"created_at":"t","cycle":"1","pid":2,"status":"ok"}),
        ),
        "cycle",
        "string",
    );
    has(
        &msg(
            "heartbeat",
            &json!({"created_at":"t","cycle":1.5,"pid":2,"status":"ok"}),
        ),
        "cycle",
        "number",
    );
    has(
        &msg(
            "heartbeat",
            &json!({"created_at":"t","cycle":1,"pid":0,"status":"ok"}),
        ),
        "pid",
        "9007199254740991",
    );
    has(
        &msg(
            "heartbeat",
            &json!({"created_at":"t","cycle":1,"status":"ok"}),
        ),
        "pid",
        "missing",
    );
}

#[test]
fn non_object_shape_and_context_integer_fidelity() {
    for op in ["parse_context", "route_packet", "heartbeat"] {
        for (v, word) in [
            (json!([]), "array"),
            (json!(null), "null"),
            (json!("x"), "string"),
            (json!(1), "number"),
            (json!(true), "boolean"),
        ] {
            let m = msg(op, &v);
            assert!(m.contains("object") && m.contains(word), "{op} {word}: {m}");
        }
    }
    // Context top-level shape named too.
    has(
        &msg("parse_context", &json!({"text":"[1,2]"})),
        "object",
        "array",
    );
    // Core: integer literals beyond i64/u64 were silently rounded to f64
    // (18446744073709551617 came back as 1.8446744073709552e19).
    has(
        &msg(
            "parse_context",
            &json!({"text":"{\"a\":18446744073709551617}"}),
        ),
        "integer",
        "exact",
    );
    assert!(handle_op(
        "parse_context",
        &json!({"text":"{\"a\":-9223372036854775809}"})
    )
    .is_err());
    assert!(handle_op(
        "parse_context",
        &json!({"text":"{\"a\":[123456789012345678901234567890]}"})
    )
    .is_err());
    // Exact bounds, float literals, and digit strings still pass.
    let o = handle_op(
        "parse_context",
        &json!({"text":"{\"a\":18446744073709551615,\"b\":-9223372036854775808,\"c\":1e19,\"d\":\"18446744073709551617\"}"}),
    )
    .unwrap();
    assert_eq!(o["context"]["a"], json!(18446744073709551615u64));
    assert_eq!(o["context"]["b"], json!(-9223372036854775808i64));
    assert_eq!(o["context"]["d"], json!("18446744073709551617"));
}

#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in [
        "text optional, missing or empty text gives empty context",
        "duplicate JSON keys rejected at any depth",
        "integer literals must fit exact range",
        "context budget 100000 nodes",
        "packet string fields may be null",
        "identity fields unpadded at most 4096 chars with no control/invisible characters",
        "ontology_terms unique non-blank unpadded, total at most 1000000 chars",
        "backend_text truncated to 4096 chars",
        "intent defaults to bytewax_rete_bandit",
        "engine_channel and outbound_state overwritten",
        "created_at and status non-blank unpadded at most 4096 chars",
        "cycle integer 0..9007199254740991",
        "pid integer 1..9007199254740991",
    ] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
    // Checked-in manifest JSON stays current with manifest().
    let path = format!(
        "{}/manifests/ternary-router.v1.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(on_disk, m, "manifest file stale");
}

#[test]
fn cli_duplicate_keys_rejected() {
    // Envelope-level duplicate, escaped spelling.
    let (ok, _o, err) = run_bin(
        br#"{"op":"heartbeat","op":"heartbeat","input":{"created_at":"t","cycle":1,"pid":2,"status":"ok"}}"#,
    );
    assert!(!ok && err.contains("duplicate"), "{err}");
    let (ok, _o, err) = run_bin(
        br#"{"op":"heartbeat","\u006fp":"heartbeat","input":{"created_at":"t","cycle":1,"pid":2,"status":"ok"}}"#,
    );
    assert!(!ok && err.contains("duplicate"), "{err}");
    // Nested inside input, and deep inside route passthrough.
    let (ok, _o, err) = run_bin(
        br#"{"op":"heartbeat","input":{"created_at":"t","cycle":1,"cycle":2,"pid":2,"status":"ok"}}"#,
    );
    assert!(!ok && err.contains("duplicate"), "{err}");
    let (ok, _o, err) =
        run_bin(br#"{"op":"route_packet","input":{"packet":{},"route":{"a":{"b":1,"b":2}}}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
