//! Reproducible proof bundles (`lucidota-proof-bundle/1`).
//!
//! A bundle is a self-contained, independently verifiable export of one
//! claim: the full hash-chain prefix the claim depends on, plus a manifest.
//! Determinism contract: the same ledger state yields byte-identical
//! `records` and the same `bundle_hash`. Only `created_at` in the manifest
//! varies between exports (it is excluded from the hash).
//!
//! `pl bundle op=create id=... out=...` writes the bundle.
//! `pl bundle op=verify file=...` re-verifies it from scratch:
//! version, bundle_hash, chain, fold, and claim status are all recomputed.
use crate::{ledger, model, time};
use serde_json::{Map, Value, json};

pub const BUNDLE_VERSION: &str = "lucidota-proof-bundle/1";

/// Honest source identity: the git HEAD baked in at compile time
/// (build.rs), "unknown-no-git-head" before the first commit. Never faked.
fn source_id() -> String {
    const H: &str = env!("GIT_HASH");
    if H == "unknown-no-git-head" {
        H.to_string()
    } else {
        format!("git:{}", &H[..12.min(H.len())])
    }
}

fn bundle_hash(records: &[Value]) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    // Canonical JSON over the array (objects inside are key-sorted).
    let mut parts: Vec<String> = Vec::with_capacity(records.len());
    for r in records {
        match r {
            Value::Object(_) => parts.push(crate::canon::canonical_any(r)?),
            _ => return Err("bundle: records must be objects".into()),
        }
    }
    let joined = format!("[{}]", parts.join(","));
    Ok(Sha256::digest(joined.as_bytes())
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect())
}

/// Create a bundle for `claim_id` from strict-parsed, chain-verified entries.
pub fn create(entries: &[Map<String, Value>], claim_id: &str) -> Result<Value, String> {
    ledger::verify_chain(entries).map_err(|e| e.to_string())?;
    let claims = model::fold(entries).map_err(|e| format!("semantics: {}", e))?;
    let claim = claims
        .get(claim_id)
        .ok_or_else(|| format!("unknown claim {}", claim_id))?;
    // Chain prefix: every record up to and including the last record that
    // mentions this claim. A verifier needs the whole prefix to check the chain.
    let mut last = None;
    for (i, e) in entries.iter().enumerate() {
        let mine = e.get("id").and_then(|v| v.as_str()) == Some(claim_id)
            || e.get("claim_id").and_then(|v| v.as_str()) == Some(claim_id);
        if mine {
            last = Some(i);
        }
    }
    let last = last.ok_or_else(|| format!("claim {} has no records", claim_id))?;
    let records: Vec<Value> = entries[..=last]
        .iter()
        .map(|m| Value::Object(m.clone()))
        .collect();
    let head_hash = entries[last]
        .get("hash")
        .and_then(|v| v.as_str())
        .unwrap_or(ledger::GENESIS)
        .to_string();
    let bh = bundle_hash(&records)?;
    let mut manifest = Map::new();
    manifest.insert("bundle".into(), json!(BUNDLE_VERSION));
    manifest.insert("pl_version".into(), json!(env!("CARGO_PKG_VERSION")));
    manifest.insert("source_id".into(), json!(source_id()));
    manifest.insert("claim_id".into(), json!(claim_id));
    manifest.insert("created_at".into(), json!(time::now_iso()));
    manifest.insert("record_count".into(), json!(records.len() as i64));
    manifest.insert("head_hash".into(), json!(head_hash));
    manifest.insert("bundle_hash".into(), json!(bh));
    manifest.insert(
        "claim_status".into(),
        json!({
            "implemented": claim.dims["implemented"].lower(),
            "deployed": claim.dims["deployed"].lower(),
            "proven": claim.dims["proven"].lower(),
            "overall": claim.overall().to_lowercase().replace(' ', "_"),
        }),
    );
    manifest.insert("records".into(), Value::Array(records));
    Ok(Value::Object(manifest))
}

#[derive(Debug)]
pub struct BundleVerdict {
    pub claim_id: String,
    pub record_count: usize,
    pub overall: String,
}

/// Re-verify a bundle from scratch. Every check is recomputed; the
/// manifest's own claims (claim_status) are cross-checked, not trusted.
pub fn verify_bundle(v: &Value) -> Result<BundleVerdict, String> {
    let m = v.as_object().ok_or("bundle: top-level must be an object")?;
    let get = |k: &str| {
        m.get(k)
            .ok_or_else(|| format!("bundle: missing field {:?}", k))
    };
    if get("bundle")?.as_str() != Some(BUNDLE_VERSION) {
        return Err(format!("bundle: unsupported version {:?}", get("bundle")?));
    }
    let claim_id = get("claim_id")?
        .as_str()
        .ok_or("bundle: claim_id must be a string")?
        .to_string();
    let records_v = get("records")?
        .as_array()
        .ok_or("bundle: records must be an array")?;
    let mut entries: Vec<Map<String, Value>> = Vec::with_capacity(records_v.len());
    for (i, r) in records_v.iter().enumerate() {
        let o = r
            .as_object()
            .ok_or_else(|| format!("bundle: record {} not an object", i))?;
        if !ledger::schema_supported(o.get("schema").and_then(|v| v.as_i64())) {
            return Err(format!(
                "bundle: record {} unsupported schema {:?}",
                i,
                o.get("schema").and_then(|v| v.as_i64())
            ));
        }
        entries.push(o.clone());
    }
    // 0. manifest's stated record_count must match the actual record count
    // (seq 114, BUNDLE-TAMPER-2026-10-09-RECORDCOUNT: a lied count was inert
    // metadata and verify exited 0 — now fail-closed).
    let stated_count = get("record_count")?
        .as_i64()
        .ok_or("bundle: record_count must be an integer")?;
    if stated_count != entries.len() as i64 {
        return Err(format!(
            "bundle: manifest record_count {} disagrees with actual record count {} — manifest tampered",
            stated_count,
            entries.len()
        ));
    }
    // 1. bundle hash recomputed over records (manifest metadata excluded).
    let recomputed = bundle_hash(records_v)?;
    let stated = get("bundle_hash")?
        .as_str()
        .ok_or("bundle: bundle_hash must be a string")?;
    if recomputed != stated {
        return Err("bundle: bundle_hash mismatch — records tampered or reordered".into());
    }
    // 2. chain over the prefix.
    ledger::verify_chain(&entries).map_err(|e| format!("bundle: {}", e))?;
    // 3. fold + status recomputed.
    let claims = model::fold(&entries).map_err(|e| format!("bundle: semantics: {}", e))?;
    let claim = claims
        .get(&claim_id)
        .ok_or_else(|| format!("bundle: claim {} missing from records", claim_id))?;
    let overall = claim.overall().to_lowercase().replace(' ', "_");
    // 4. manifest's stated status must match the recomputation.
    let stated_status = get("claim_status")?;
    let recomputed_status = json!({
        "implemented": claim.dims["implemented"].lower(),
        "deployed": claim.dims["deployed"].lower(),
        "proven": claim.dims["proven"].lower(),
        "overall": overall,
    });
    if stated_status != &recomputed_status {
        return Err(
            "bundle: manifest claim_status disagrees with recomputed fold — manifest tampered"
                .into(),
        );
    }
    Ok(BundleVerdict {
        claim_id,
        record_count: entries.len(),
        overall,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::GENESIS;

    fn rec(kind: &str, id: &str, extra: serde_json::Value) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("kind".into(), json!(kind));
        m.insert("id".into(), json!(id));
        if let Some(o) = extra.as_object() {
            for (k, v) in o {
                m.insert(k.clone(), v.clone());
            }
        }
        m
    }

    fn chained(mut entries: Vec<Map<String, Value>>) -> Vec<Map<String, Value>> {
        let mut prev = GENESIS.to_string();
        for e in entries.iter_mut() {
            e.insert("schema".into(), json!(1));
            e.insert("prev_hash".into(), json!(prev));
            let h = crate::canon::hash_record(&Value::Object(e.clone())).unwrap();
            e.insert("hash".into(), json!(h.clone()));
            prev = h;
        }
        entries
    }

    #[test]
    fn bundle_roundtrip() {
        let entries = chained(vec![
            rec("claim", "c1", json!({"text": "t", "subject": "s"})),
            rec(
                "assertion",
                "x",
                json!({"claim_id": "c1", "state": "implemented", "evidence": "e"}),
            ),
            rec(
                "verification",
                "y",
                json!({"claim_id": "c1", "state": "implemented", "result": "pass", "exit_code": 0, "duration_ms": 1, "stdout_digest": "a", "observed_at": "t"}),
            ),
        ]);
        let b = create(&entries, "c1").unwrap();
        let v = verify_bundle(&b).unwrap();
        assert_eq!(v.claim_id, "c1");
        assert_eq!(v.overall, "not_shipped");
        assert_eq!(v.record_count, 3);
    }

    #[test]
    fn bundle_lied_record_count_rejected() {
        // seq 114 (BUNDLE-TAMPER-2026-10-09-RECORDCOUNT): a tampered manifest
        // record_count must be fail-closed rejected, not silently ignored.
        let entries = chained(vec![
            rec("claim", "c1", json!({"text": "t", "subject": "s"})),
            rec(
                "assertion",
                "x",
                json!({"claim_id": "c1", "state": "implemented", "evidence": "e"}),
            ),
            rec(
                "verification",
                "y",
                json!({"claim_id": "c1", "state": "implemented", "result": "pass", "exit_code": 0, "duration_ms": 1, "stdout_digest": "a", "observed_at": "t"}),
            ),
        ]);
        let mut b = create(&entries, "c1").unwrap();
        // Tamper: real count is 3, manifest claims 999.
        b.as_object_mut()
            .unwrap()
            .insert("record_count".into(), json!(999));
        std::fs::write(
            "/tmp/seq114-tampered.json",
            serde_json::to_string_pretty(&b).unwrap(),
        )
        .unwrap();
        let err = verify_bundle(&b).expect_err("tampered record_count must be rejected");
        assert!(
            err.contains("record_count"),
            "error must name the tampered field, got: {}",
            err
        );
    }

    #[test]
    fn bundle_hash_stable_over_record_order_of_keys() {
        let entries = chained(vec![rec(
            "claim",
            "c1",
            json!({"text": "t", "subject": "s"}),
        )]);
        let b1 = create(&entries, "c1").unwrap();
        let b2 = create(&entries, "c1").unwrap();
        assert_eq!(b1["bundle_hash"], b2["bundle_hash"]);
    }

    #[test]
    fn bundle_tamper_detected() {
        let entries = chained(vec![rec(
            "claim",
            "c1",
            json!({"text": "t", "subject": "s"}),
        )]);
        let mut b = create(&entries, "c1").unwrap();
        b["records"][0]["text"] = json!("tampered");
        assert!(verify_bundle(&b).is_err());
    }

    #[test]
    fn bundle_status_lie_detected() {
        let entries = chained(vec![rec(
            "claim",
            "c1",
            json!({"text": "t", "subject": "s"}),
        )]);
        let mut b = create(&entries, "c1").unwrap();
        b["claim_status"]["overall"] = json!("shipped");
        assert!(verify_bundle(&b).is_err());
    }

    #[test]
    fn bundle_unknown_claim() {
        let entries = chained(vec![rec(
            "claim",
            "c1",
            json!({"text": "t", "subject": "s"}),
        )]);
        assert!(create(&entries, "nope").is_err());
    }
}
