//! Cross-implementation envelope vectors: the Rust reference implementation
//! must reproduce every vector in
//! `tests/fixtures/envelope-vectors.json` (vendored 2026-12-23 from
//! `proof-ledger/fixtures/envelope-vectors.json`; generated from
//! `compute/envelope.py`, the Python port) byte-identical.
//!
//! Doctrine: any divergence is a DEFECT against the responsible impl, never
//! averaged away. Known divergences are pinned here with their defect IDs —
//! a vector may diverge ONLY in the documented way, and a vector leaving the
//! known-divergent set (because the defect was fixed) must be promoted back
//! to byte-identical.
//!
//! Sealed with the PUBLIC test key 0x5a*32 — NOT the authority key.

use pl::{canon, envelope};
use serde_json::Value;
use std::collections::HashSet;

const TEST_KEY: [u8; 32] = [0x5a; 32];

/// Defect-pinned divergences: (vector id, defect id, exact nature).
/// A vector NOT in this set must be byte-identical.
const KNOWN_DIVERGENT: &[(&str, &str, &str)] = &[
    // XIMPL-1 ("unicode") PROMOTED 2026-10-08: compute/envelope.py now uses
    // ensure_ascii=False (raw UTF-8) — the unicode vector is byte-identical.
    // The pin mechanism forced this promotion when the divergence stopped.
    (
        "bigint",
        "XIMPL-2",
        "Python accepts arbitrary-precision integers (2**70 hashed as exact \
         decimal digits); Rust's serde_json parses >u64 as f64 and the \
         canonicalizer rejects floats, so wrap_with REFUSES the vector. \
         Behavioral accept/reject divergence on the numeric contract.",
    ),
];

fn fixture() -> Value {
    let dir = env!("CARGO_MANIFEST_DIR");
    let p = format!("{}/tests/fixtures/envelope-vectors.json", dir);
    let t = std::fs::read_to_string(&p).expect("read fixtures/envelope-vectors.json");
    serde_json::from_str(&t).expect("parse vectors")
}

fn as_map(v: &Value) -> serde_json::Map<String, Value> {
    v.as_object().expect("object").clone()
}

/// The byte difference between two canonical strings must be EXACTLY the
/// ASCII-escaping of non-ASCII codepoints. `py_canon` is Python's canonical
/// form, `rust_canon` the reference impl's, of the same payload value:
/// parse-equal values, python has \u escapes, rust has raw non-ASCII.
/// The full-envelope comparison is done separately with the
/// recomputed hash fields (payload_hash/sig/seal) stripped, since those
/// MUST differ while the defect is open (they hash the escaped bytes).
fn assert_only_ascii_escaping_differs(
    py_canon: &str,
    rust_canon: &str,
    vid: &str,
    fixture_canon: &str,
    rust_env_canon: &str,
) {
    let pv: Value = serde_json::from_str(py_canon).expect("parse python canon");
    let rv: Value = serde_json::from_str(rust_canon).expect("parse rust canon");
    assert_eq!(
        pv, rv,
        "{}: payload values differ semantically, not just escaping",
        vid
    );
    assert!(
        py_canon.contains("\\u"),
        "{}: python canonical has no \\u escapes — divergence is not the pinned escaping issue",
        vid
    );
    assert!(
        rust_canon.chars().any(|c| !c.is_ascii()),
        "{}: rust canonical has no raw non-ASCII — divergence is not the pinned escaping issue",
        vid
    );
    // Full envelopes: everything except the recomputed hashes must be
    // semantically identical.
    let mut fe: Value = serde_json::from_str(fixture_canon).expect("parse fixture canon");
    let mut re: Value = serde_json::from_str(rust_env_canon).expect("parse rust env canon");
    for k in ["payload_hash", "sig", "seal"] {
        fe.as_object_mut().unwrap().remove(k);
        re.as_object_mut().unwrap().remove(k);
    }
    assert_eq!(
        fe, re,
        "{}: non-hash envelope fields differ semantically",
        vid
    );
}

#[test]
fn vectors_byte_identical_or_pinned_divergent() {
    let f = fixture();
    assert_eq!(f["format"], "lucidota-envelope-vectors/1");
    let vectors = f["vectors"].as_array().expect("vectors array");
    assert!(!vectors.is_empty(), "no vectors in fixture");
    let known: HashSet<&str> = KNOWN_DIVERGENT.iter().map(|(id, _, _)| *id).collect();
    let mut saw: HashSet<String> = HashSet::new();

    for v in vectors {
        let vid = v["id"].as_str().expect("id");
        let inp = &v["inputs"];
        let actor = inp["actor"].as_str().expect("actor");
        let claim_id = inp["claim_id"].as_str().expect("claim_id");
        let status = inp["status"].as_str().expect("status");
        let payload = as_map(&inp["payload"]);
        let prev_hash = inp["prev_hash"].as_str().expect("prev_hash");
        let ts = inp["ts"].as_str().expect("ts");
        let fixture_canon = v["canonical_json"].as_str().expect("canonical_json");

        match envelope::wrap_with(&TEST_KEY, actor, claim_id, status, payload, prev_hash, ts) {
            Ok(env) => {
                let rust_canon =
                    canon::canonical(&Value::Object(env.clone())).expect("canonical rust env");
                // The Rust-sealed envelope must always verify under the test key.
                envelope::verify_with(&TEST_KEY, &env).unwrap_or_else(|e| {
                    panic!("{}: rust-sealed envelope fails verify: {}", vid, e)
                });
                if rust_canon == fixture_canon {
                    // Byte-identical: the Python-sealed bytes must ALSO verify
                    // under Rust (true cross-impl verification).
                    let fixture_env = as_map(&v["envelope"]);
                    envelope::verify_with(&TEST_KEY, &fixture_env).unwrap_or_else(|e| {
                        panic!("{}: fixture envelope fails rust verify: {}", vid, e)
                    });
                    assert!(
                        !known.contains(vid),
                        "{}: vector left the known-divergent set — promote it (remove from KNOWN_DIVERGENT)",
                        vid
                    );
                } else {
                    // Divergent: allowed ONLY if pinned, and ONLY in the pinned way.
                    let (_id, defect, _nature) = KNOWN_DIVERGENT
                        .iter()
                        .find(|(id, _, _)| *id == vid)
                        .unwrap_or_else(|| {
                            panic!(
                                "{}: UNPINNED DIVERGENCE — file as defect, never average away.\n\
                             fixture: {}\n rust:    {}",
                                vid, fixture_canon, rust_canon
                            )
                        });
                    assert_only_ascii_escaping_differs(
                        v["payload_canonical_json"]
                            .as_str()
                            .expect("payload_canonical_json"),
                        &canon::canonical(&Value::Object(as_map(&v["envelope"]["payload"])))
                            .expect("canonical fixture payload"),
                        vid,
                        fixture_canon,
                        &rust_canon,
                    );
                    // The interoperability break itself is pinned: the
                    // Python-sealed unicode envelope MUST fail Rust verify
                    // until XIMPL-1 is fixed (documents the defect's impact).
                    let fixture_env = as_map(&v["envelope"]);
                    assert!(
                        envelope::verify_with(&TEST_KEY, &fixture_env).is_err(),
                        "{} ({}): fixture envelope unexpectedly verifies — defect may be fixed, promote the vector",
                        vid,
                        defect
                    );
                }
            }
            Err(e) => {
                // wrap refused: allowed ONLY as a pinned behavioral divergence.
                let (_id, defect, _nature) = KNOWN_DIVERGENT
                    .iter()
                    .find(|(id, _, _)| *id == vid)
                    .unwrap_or_else(|| panic!(
                        "{}: rust wrap REFUSED a vector the python port sealed: {} — file as defect",
                        vid, e
                    ));
                assert!(
                    e.contains("float"),
                    "{} ({}): refusal reason changed ({}), re-pin the defect",
                    vid,
                    defect,
                    e
                );
            }
        }
        saw.insert(vid.to_string());
    }
    // Every pinned divergence must still be exercised by the fixture.
    for (id, _, _) in KNOWN_DIVERGENT {
        assert!(
            saw.contains(*id),
            "pinned divergent vector {} missing from fixture",
            id
        );
    }
}

#[test]
fn negative_vectors_rejected_by_both() {
    let f = fixture();
    let negative = f["negative"].as_array().expect("negative array");
    assert!(!negative.is_empty(), "no negative vectors");
    for n in negative {
        let nid = n["id"].as_str().expect("id");
        let inp = &n["inputs"];
        let actor = inp["actor"].as_str().unwrap_or("");
        let claim_id = inp["claim_id"].as_str().unwrap_or("");
        let status = inp["status"].as_str().unwrap_or("claimed");
        let payload = match &inp["payload"] {
            Value::Object(m) => m.clone(),
            _ => {
                // non-object payload: python rejects; rust's wrap takes a Map
                // so rejection is structural — record and continue.
                continue;
            }
        };
        let r = envelope::wrap_with(
            &TEST_KEY,
            actor,
            claim_id,
            status,
            payload,
            envelope::GENESIS,
            "2026-10-08T19:12:00Z",
        );
        assert!(r.is_err(), "{}: rust ACCEPTED what python rejected", nid);
    }
}

#[test]
fn chain_vectors_link_under_rust() {
    // The three chain vectors, re-sealed by Rust, must form a valid chain
    // with prev_hash linkage matching the fixture's seal sequence.
    let f = fixture();
    let vectors = f["vectors"].as_array().expect("vectors");
    let mut rust_envs: Vec<serde_json::Map<String, Value>> = Vec::new();
    for cid in ["chain-1", "chain-2", "chain-3"] {
        let v = vectors
            .iter()
            .find(|x| x["id"] == cid)
            .expect("chain vector");
        let inp = &v["inputs"];
        let env = envelope::wrap_with(
            &TEST_KEY,
            inp["actor"].as_str().unwrap(),
            inp["claim_id"].as_str().unwrap(),
            inp["status"].as_str().unwrap(),
            as_map(&inp["payload"]),
            inp["prev_hash"].as_str().unwrap(),
            inp["ts"].as_str().unwrap(),
        )
        .expect("wrap chain vector");
        // prev_hash must equal the previous envelope's seal (chain ordering).
        if let Some(prev) = rust_envs.last() {
            let prev_seal = prev.get("seal").and_then(|s| s.as_str()).unwrap();
            assert_eq!(
                env.get("prev_hash").and_then(|s| s.as_str()).unwrap(),
                prev_seal
            );
        }
        rust_envs.push(env);
    }
    envelope::verify_chain_with(&TEST_KEY, &rust_envs).expect("rust chain verifies");
}

#[test]
fn timestamp_offset_hashes_as_written() {
    // SPEC-TRACE-008 / PL-REQ-020: timestamps are opaque strings to the
    // envelope layer. A "+00:00" offset must hash AS WRITTEN — the layer
    // must not normalize it to "Z" or any other form.
    let mut payload = serde_json::Map::new();
    payload.insert("note".into(), serde_json::json!("ts opacity pin"));
    let ts = "2026-10-09T12:00:00+00:00";
    let env = envelope::wrap_with(
        &TEST_KEY,
        "lucidota",
        "ts-pin",
        "claimed",
        payload,
        envelope::GENESIS,
        ts,
    )
    .expect("wrap with offset timestamp");
    assert_eq!(
        env.get("ts").and_then(|t| t.as_str()),
        Some(ts),
        "envelope must carry the timestamp verbatim"
    );
    let canon = canon::canonical(&serde_json::Value::Object(env.clone())).expect("canonical");
    assert!(
        canon.contains(ts),
        "canonical bytes must contain the timestamp as written, not normalized"
    );
    envelope::verify_with(&TEST_KEY, &env).expect("verify with offset timestamp");
}
