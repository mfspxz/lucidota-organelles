//! Canon S0 FREEZE + S1 differential proof, S2 unification (2026-12-24).
//!
//! Golden canonical bytes + SHA-256 for every canonicalizer in the
//! workspace (organelle-manifest, pl, ref-guards, ref-device-discovery),
//! computed independently (Python hashlib over the byte strings below)
//! BEFORE the S1 shim consolidation, then asserted against all four
//! implementations. S2 (one canonical_json) landed with this
//! explicit break list — golden bytes below are UPDATED, not silent:
//! - D1 (escaping): serde/pl `\b`/`\f` wins. Manifest formerly
//!   emitted `\u0008`/`\u000c`; manifest preimages/digests for
//!   values containing U+0008/U+000C CHANGE (receipt ids, grant
//!   payloads, ledger/claim lines, hash_value). pl/guards/device
//!   bytes unchanged. All other S0 shared bytes unchanged.
//! - D2 (number domain): pl refusal wins everywhere. Floats and
//!   u64>i64 are REFUSED by every hashing/signing canonicalizer
//!   (guards, snapshot_patch, records seal/verify, device
//!   advertisement sign/verify, manifest checked, pl, hash-seal,
//!   ledger/claim/notify append, typed-commit/hash, graph
//!   thing_id). Wave6 closed the legacy-preimage residue the
//!   wave5 audit proved (host receipt input/output hashes,
//!   manifest tool identity, typed provenance): arbitrary-JSON
//!   commitments now use `hash_value_total` (tagged encoding,
//!   in-domain digests unchanged), never legacy float bytes.
//!   Manifest infallible `canonical_json`/`hash_value` remain
//!   rendering/comparison + old-digest verification only; legacy
//!   float bytes frozen below are never a new hash preimage.
//!
//! Also frozen: receipt-choke chain lines, ORL1 receipt id + frame
//! bytes, GO-50 lock pin + term-set digest. No ontology label is
//! asserted or changed here beyond the existing pin (S3 gate).

use serde_json::Value;
use sha2::{Digest, Sha256};

fn parse(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

/// (name, input JSON, canonical bytes, sha256 hex of canonical bytes)
/// Shared-accept corpus: all four canonicalizers must produce exactly
/// these bytes (pl via canonical_any; pl::canonical additionally
/// requires a top-level object).
const SHARED: &[(&str, &str, &str, &str)] = &[
    (
        "empty_obj",
        "{}",
        "{}",
        "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a",
    ),
    (
        "nested_sorted",
        r#"{"z":1,"a":{"y":2,"b":3}}"#,
        r#"{"a":{"b":3,"y":2},"z":1}"#,
        "10d6b907e50339871355376854e16e87112120f63b9ce9bca2913907cd2a124d",
    ),
    (
        "unicode_escape",
        "{\"x\":null,\"s\":\"héllo\\n\\t\\\"\\\\\",\"n\":-42,\"b\":true}",
        "{\"b\":true,\"n\":-42,\"s\":\"héllo\\n\\t\\\"\\\\\",\"x\":null}",
        "635ad6baa1aca2005c7fa4c470cf39e1dca9b26b6d4f6579f44a878c99c8f280",
    ),
    (
        "i64_edges",
        r#"{"zero":0,"min":-9223372036854775808,"max":9223372036854775807}"#,
        r#"{"max":9223372036854775807,"min":-9223372036854775808,"zero":0}"#,
        "f0312149245bc3a9766e8fe6e878016c359b5b8ea0bb65cf054f49ed68900f99",
    ),
    (
        "empty_nested",
        r#"{"s":"","empty":{},"arr":[]}"#,
        r#"{"arr":[],"empty":{},"s":""}"#,
        "90c6b776182d1ff405d92e03a9eea249d43340ba1966d4ff31aff121ebeee41c",
    ),
    (
        "top_array",
        r#"[3,{"b":1,"a":2},"x"]"#,
        r#"[3,{"a":2,"b":1},"x"]"#,
        "d355965e27d2b1b8caebfd6b5ead13f99811d386c6ed390266f594abc55b4bf3",
    ),
    (
        "unicode_keys",
        "{\"unicode_key_é\":1,\"a\":2,\"Z\":3}",
        "{\"Z\":3,\"a\":2,\"unicode_key_é\":1}",
        "569e796fdccc65063096c7bb5b8534a8a3ef92810f9ebf50646b13fe1b50b321",
    ),
    (
        // Duplicate keys: serde_json parse is last-wins in every
        // consumer; frozen so a parser change cannot silently fork.
        "dup_last_wins",
        r#"{"dup":1,"dup":2}"#,
        r#"{"dup":2}"#,
        "65c9cbc507398dd4e40d498eefbe8622b42a923d68561315cd9d56bc2eda02b5",
    ),
    (
        "del_char_raw",
        "{\"s\":\"\u{7f}\"}",
        "{\"s\":\"\u{7f}\"}",
        "487ec760fe5ebe05d21893f0f63b6271963dc1ba0a133585a0fb03b663f7cfe1",
    ),
];

#[test]
fn s0_shared_corpus_all_canonicalizers_byte_identical() {
    for (name, input, bytes, sha) in SHARED {
        let v = parse(input);
        assert_eq!(
            organelle_manifest::canonical_json(&v),
            *bytes,
            "{name} manifest"
        );
        assert_eq!(
            organelle_manifest::canonical_json_checked(&v).unwrap(),
            *bytes,
            "{name} manifest checked"
        );
        assert_eq!(
            ref_guards::replay::canonical_json(&v).unwrap(),
            *bytes,
            "{name} guards"
        );
        assert_eq!(
            ref_device_discovery::canonical_json(&v).unwrap(),
            *bytes,
            "{name} device-discovery"
        );
        assert_eq!(pl::canon::canonical_any(&v).unwrap(), *bytes, "{name} pl");
        // Golden hash + every named hash helper agrees.
        assert_eq!(
            ontology_core::sha256_hex(bytes.as_bytes()),
            *sha,
            "{name} golden"
        );
        assert_eq!(
            organelle_manifest::hash_value_total(&v),
            *sha,
            "{name} hash_value_total"
        );
        assert_eq!(
            organelle_manifest::hash_value_checked(&v).unwrap(),
            *sha,
            "{name} hash_value_checked"
        );
        assert_eq!(
            ref_guards::replay::canonical_hash(&v).unwrap(),
            *sha,
            "{name} guards hash"
        );
        if v.is_object() {
            assert_eq!(
                pl::canon::canonical(&v).unwrap(),
                *bytes,
                "{name} pl object"
            );
            assert_eq!(pl::canon::hash_record(&v).unwrap(), *sha, "{name} pl hash");
        } else {
            // Enumerated divergence: pl::canonical is object-only.
            assert!(pl::canon::canonical(&v).is_err(), "{name} pl object-only");
            assert!(
                pl::canon::hash_record(&v).is_err(),
                "{name} pl hash object-only"
            );
        }
    }
}

#[test]
fn s2_d1_d2_breaks_explicit() {
    // D1 GOLDEN UPDATE: all four now emit serde/pl \\b/\\f bytes.
    // Former manifest bytes {"s":"\\u0008\\u000c\\u0001\\u001f"}
    // (sha 97c6a70f…) are RETIRED; unified sha is d619571d… (the
    // former pl/guards/device digest, unchanged for those three).
    let v = parse("{\"s\":\"\\b\\f\\u0001\\u001f\"}");
    for bytes in [
        organelle_manifest::canonical_json(&v),
        organelle_manifest::canonical_json_checked(&v).unwrap(),
        pl::canon::canonical_any(&v).unwrap(),
        ref_guards::replay::canonical_json(&v).unwrap(),
        ref_device_discovery::canonical_json(&v).unwrap(),
    ] {
        assert_eq!(bytes, "{\"s\":\"\\b\\f\\u0001\\u001f\"}");
        assert_eq!(
            ontology_core::sha256_hex(bytes.as_bytes()),
            "d619571d20e8e825cdea3c71ad41caed0f7f359459c44b2b7176040413a79577"
        );
    }

    // D2 GOLDEN UPDATE: float / u64>i64 prior-accepts now refused by
    // EVERY hashing/signing canonicalizer. Legacy manifest rendering
    // bytes frozen as legacy-only (comparison, never hashed).
    for (input, legacy_bytes, legacy_sha) in [
        (
            r#"{"x":1.5}"#,
            r#"{"x":1.5}"#,
            "461b06088af6528a5584517dd01a204856b291c4eead2bf678c9a6cc0e615623",
        ),
        (
            r#"{"x":1.0}"#,
            r#"{"x":1.0}"#,
            "bf32f56236899e13ef54db875d136c6cbcc65244464829c54911aa9069b0ae25",
        ),
        (
            r#"{"x":18446744073709551615}"#,
            r#"{"x":18446744073709551615}"#,
            "207895f66f4aae21568d39806dcd943674f5b149ed9db27e45a633e640ffd897",
        ),
        // Nested refusals, not just top-level.
        (r#"{"x":[1,{"y":2.0}]}"#, r#"{"x":[1,{"y":2.0}]}"#, ""),
        (r#"[9223372036854775808]"#, r#"[9223372036854775808]"#, ""),
    ] {
        let v = parse(input);
        assert!(pl::canon::canonical_any(&v).is_err(), "{input} pl");
        assert!(
            organelle_manifest::canonical_json_checked(&v).is_err(),
            "{input} manifest-checked"
        );
        assert!(
            organelle_manifest::hash_value_checked(&v).is_err(),
            "{input} manifest hash checked"
        );
        assert!(
            ref_guards::replay::canonical_json(&v).is_err(),
            "{input} guards"
        );
        assert!(
            ref_guards::replay::canonical_hash(&v).is_err(),
            "{input} guards hash"
        );
        assert!(
            ref_device_discovery::canonical_json(&v).is_err(),
            "{input} device"
        );
        assert_eq!(
            organelle_manifest::canonical_json(&v),
            legacy_bytes,
            "{input} manifest legacy rendering only"
        );
        if !legacy_sha.is_empty() {
            assert_eq!(
                ontology_core::sha256_hex(legacy_bytes.as_bytes()),
                legacy_sha,
                "{input} retired legacy golden"
            );
        }
    }
}

#[test]
fn s2_differential_generated_corpus() {
    // Deterministic generated corpus (fixed LCG, no RNG dep):
    // nested values, control/unicode strings, i64 edges. All four
    // canonicalizers byte-identical; injecting a float anywhere
    // makes every checked canonicalizer refuse (negative control).
    let mut state: u64 = 0x5eed_cafe;
    let mut next = move || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) as u32
    };
    fn gen(next: &mut impl FnMut() -> u32, depth: u32) -> Value {
        match next() % if depth == 0 { 5 } else { 7 } {
            0 => Value::Null,
            1 => Value::Bool(next().is_multiple_of(2)),
            2 => serde_json::json!((next() as i64) - (1i64 << 31)),
            3 => {
                let pool = [
                    "",
                    "x",
                    "héllo",
                    "\u{8}\u{c}\n\t\"\\",
                    "\u{1}\u{1f}\u{7f}",
                    "é\u{1f600}",
                ];
                Value::String(pool[(next() as usize) % pool.len()].into())
            }
            4 => serde_json::json!([i64::MIN, 0, i64::MAX][(next() as usize) % 3]),
            5 => Value::Array((0..next() % 4).map(|_| gen(next, depth - 1)).collect()),
            _ => {
                let mut m = serde_json::Map::new();
                for i in 0..next() % 4 {
                    m.insert(format!("k{}_{}", next() % 7, i), gen(next, depth - 1));
                }
                Value::Object(m)
            }
        }
    }
    for case in 0..256 {
        let v = gen(&mut next, 3);
        let want = organelle_manifest::canonical_json_checked(&v).unwrap();
        assert_eq!(organelle_manifest::canonical_json(&v), want, "{case}");
        assert_eq!(pl::canon::canonical_any(&v).unwrap(), want, "{case} pl");
        assert_eq!(
            ref_guards::replay::canonical_json(&v).unwrap(),
            want,
            "{case} guards"
        );
        assert_eq!(
            ref_device_discovery::canonical_json(&v).unwrap(),
            want,
            "{case} device"
        );
        assert_eq!(
            ref_guards::replay::canonical_hash(&v).unwrap(),
            organelle_manifest::hash_value_checked(&v).unwrap(),
            "{case} hash"
        );
        // Negative control: same value wrapped with a float refuses.
        let bad = serde_json::json!({"v": v, "f": 1.5});
        assert!(pl::canon::canonical_any(&bad).is_err(), "{case}");
        assert!(ref_guards::replay::canonical_hash(&bad).is_err(), "{case}");
        assert!(
            ref_device_discovery::canonical_json(&bad).is_err(),
            "{case}"
        );
    }
}

#[test]
fn s1_sha256_hex_shims_differential() {
    // Padding-boundary lengths + NIST vectors, every named helper.
    let cases: Vec<(Vec<u8>, &str)> = vec![
        (
            vec![],
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            b"abc".to_vec(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            vec![b'a'; 55],
            "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318",
        ),
        (
            vec![b'a'; 56],
            "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a",
        ),
        (
            vec![b'a'; 64],
            "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb",
        ),
        (
            vec![b'a'; 119],
            "31eba51c313a5c08226adf18d4a359cfdfd8d2e816b13f4af952f7ea6584dcfb",
        ),
        (
            vec![b'a'; 120],
            "2f3d335432c70b580af0e8e1b3674a7c020d683aa5f73aaaedfdc55af904c21c",
        ),
    ];
    for (data, sha) in &cases {
        assert_eq!(ontology_core::sha256_hex(data), *sha);
        assert_eq!(organelle_manifest::sha256_hex(data), *sha);
        assert_eq!(ref_guards::replay::sha256_hex(data), *sha);
        // Audited sha2 crate replaces Zone B wreck_protocol::sha256_hex
        // (wave11 client boundary); golden vectors unchanged.
        assert_eq!(hex::encode(Sha256::digest(data)), *sha);
        assert_eq!(ontology_core::hex(&graphapp::sha256::sha256(data)), *sha);
        assert_eq!(graphapp::util::hex32(&ontology_core::sha256(data)), *sha);
    }
    // Negative control: mutated byte flips every shim's digest.
    assert_ne!(
        ontology_core::sha256_hex(b"abc"),
        organelle_manifest::sha256_hex(b"abd")
    );
    // Hex codec: round-trip, uppercase accepted, junk refused (no panic).
    assert_eq!(ontology_core::hex_encode(&[0x00, 0xab, 0xff]), "00abff");
    assert_eq!(
        ontology_core::hex_decode("00ABff"),
        Some(vec![0x00, 0xab, 0xff])
    );
    assert_eq!(ontology_core::hex_decode(""), Some(vec![]));
    for bad in ["0", "zz", "0g", "éé", "ab cd"] {
        assert_eq!(ontology_core::hex_decode(bad), None, "{bad:?}");
    }
    assert_eq!(ontology_core::unhex(&"00".repeat(32)), Some([0u8; 32]));
    assert_eq!(ontology_core::unhex(&"00".repeat(31)), None);
}

#[test]
fn s0_choke_chain_golden() {
    // Historical-format fixture: exact canonical strings, hashes, and
    // redacted lines. Any preimage change breaks witness_verify here.
    let line0 = "seq=0|epoch=1|profile=7|evidence=exhibit_anchor|state=proven|payload=239f59ed55e737c77147cf55ad0c1b030b6d7ee748a7426952f9b852d5a935e5|prev=0000000000000000000000000000000000000000000000000000000000000000|hash=617edb28be8ca85023e520d3d11e66cfa7ccadda55d8b57faeb824a548d07930";
    let line1 = "seq=1|epoch=1|profile=7|evidence=exhibit_anchor|state=claimed|payload=16367aacb67a4a017c8da8ab95682ccb390863780f7114dda0a0e0c55644c7c4|prev=617edb28be8ca85023e520d3d11e66cfa7ccadda55d8b57faeb824a548d07930|hash=c0061ada23b633b1b56757a7240ef4966085475890ca042edd3ff4eba0f1e9b9";
    let registry = format!("7|0|{}\n", "00".repeat(32));
    let chain = format!("{line0}\n{line1}\n");
    assert_eq!(receipt_choke::witness_verify(&chain, &registry), Ok(2));
    // Round-trip: parsed entry re-serializes to the frozen line.
    let e = receipt_choke::Entry::parse_line(line0).unwrap();
    assert_eq!(e.to_line(), line0);
    assert_eq!(
        ontology_core::hex(&e.compute_hash()),
        "617edb28be8ca85023e520d3d11e66cfa7ccadda55d8b57faeb824a548d07930"
    );
    // Negative control: one flipped payload nibble fails the witness.
    let tampered = chain.replacen("payload=239f", "payload=239e", 1);
    assert!(receipt_choke::witness_verify(&tampered, &registry).is_err());
}

#[test]
fn s0_orl1_receipt_golden() {
    // Frozen receipt: compute_id preimage (canonical body) and the
    // ORL1 frame (magic | u64-LE body_len | serde JSON body) bytes.
    let receipt = organelle_host::Receipt {
        id: "dad9ca46234aae5c30aa1a58d51d9c0556e9de3636849c0d44efbc9c4c6b689a".into(),
        ts: "2026-12-24T00:00:00.000000Z".into(),
        seq: 0,
        kind: organelle_host::ReceiptKind::Invocation,
        codon: "th".into(),
        op: "hash".into(),
        manifest_version: "1.0.0".into(),
        caller: "golden".into(),
        granted_capabilities: vec!["hash".into()],
        transport: Some(organelle_manifest::Transport::Native),
        input_hash: "582967534d0f909d196b97f9e6921342777aea87b46fa52df165389db1fb8ccf".into(),
        output_hash: "762069bc07a6e1b5df123a5ae7bd91c10daa04694fbaa17fba0cd6a8dcce8f22".into(),
        verdict: organelle_host::CallVerdict::Ok,
        valence: organelle_manifest::Valence::Proven,
        chat: None,
        typed_outcome: None,
        prev: "GENESIS".into(),
        note: None,
    };
    assert_eq!(receipt.compute_id(), receipt.id);
    let body = serde_json::to_vec(&receipt).unwrap();
    let mut frame = Vec::new();
    frame.extend_from_slice(b"ORL1");
    frame.extend_from_slice(&(body.len() as u64).to_le_bytes());
    frame.extend_from_slice(&body);
    assert_eq!(frame.len(), 516);
    assert_eq!(
        ontology_core::sha256_hex(&frame),
        "37ecf8dc5a2905212729349c2316aae7bc40bf55214662266a1f195100e97751"
    );
    // Negative control: any field change moves the id.
    let mut mutated = receipt.clone();
    mutated.note = Some("tamper".into());
    assert_ne!(mutated.compute_id(), receipt.id);
}

#[test]
fn s0_go50_lock_pin_frozen() {
    // Pin + term set frozen; labels untouched (S3 / Zack gate).
    assert_eq!(
        organelle_typed::GO50_LOCK_SHA256,
        "d8210a4c569a069be2daf383ff6fcd88bcbf95d447199b2882660f79f07f84c1"
    );
    assert_eq!(organelle_typed::GO50_TERMS.len(), 50);
    assert_eq!(organelle_typed::GO50_TERMS[0], "ENTITY");
    assert_eq!(organelle_typed::GO50_TERMS[49], "ATTUNEMENT");
    assert_eq!(
        ontology_core::sha256_hex(organelle_typed::GO50_TERMS.join("\n").as_bytes()),
        "44cf9af5a13d3873ba5a4eccd48f05715a1bdee19381031d9e4861c58de1d1e8"
    );
}
