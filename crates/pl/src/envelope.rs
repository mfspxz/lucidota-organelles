//! Standardized receipt envelope (Oct-8 repair wave).
//!
//! Doctrine: the ternary claim schemas (claimed / established / authorized)
//! stay bespoke — SCITT and SLSA do not model ternary claims, so something
//! custom was always going to exist there. But the TRANSPORT layer is now
//! boring and predictable: every receipt crossing a trust boundary is
//! wrapped in this fixed envelope. No per-caller shapes, no surprises.
//!
//! Envelope fields (all required, fixed order irrelevant — canonical JSON
//! sorts keys):
//!   env          "lucidota-receipt/1" (envelope version; verifiers reject other)
//!   ts           RFC3339 UTC timestamp of sealing
//!   actor        who sealed it (human, service, or device id)
//!   claim_id     the claim this receipt speaks about
//!   status       claimed | established | authorized (the receipt's standing)
//!   payload      arbitrary JSON object (the bespoke claim record)
//!   payload_hash sha256 over canonical JSON of payload
//!   prev_hash    sha256 seal of the previous envelope, or "GENESIS"
//!   sig          "HS256:<hex>" — HMAC-SHA256 over the canonical envelope
//!                minus `seal` and minus `sig`, keyed by the authority key.
//!                REQUIRED. Verifiers REJECT envelopes with a missing,
//!                malformed, or invalid sig — this is what makes an envelope
//!                authenticable, not merely integrity-checked.
//!   seal         sha256 over canonical JSON of the envelope minus `seal`
//!                (covers `sig`, binding the signature into the chain).
//!
//! AUTHENTICITY MODEL (closes RT-2026-10-08-ENV-1): the seal is plain
//! sha256 — anyone can mint a well-formed envelope. The `sig` is keyed:
//! only the holder of the authority key can produce a valid one, and
//! `verify` refuses everything else. The authority key lives in a locked
//! local file ($PL_SIG_KEY or ~/workspace/keys/PL_SIG_KEY, mode 600) and
//! is NEVER logged, NEVER embedded in errors, NEVER committed.
//!
//! ALGORITHM CHOICE (documented, not defaulted): HS256, not ed25519.
//! Sign and verify both live inside the authority's custody boundary on
//! this machine — a symmetric MAC is the boring standard (RFC 2104) for
//! that shape, implemented here as the standard HMAC construction over the
//! audited `sha2` crate (NOT hand-rolled crypto: the primitive is vetted,
//! only the standard construction is local code). ed25519 becomes the
//! right choice the day signing and verifying split across trust
//! boundaries (e.g. phone-held signing key, VM-held verify key) — that is
//! exactly the open AUTHORITY-KEY CUSTODY question tracked in
//! goal_b4eaabcc3b4d. The `sig` field is algorithm-agile (`ALG:hex`):
//! verifiers dispatch on the prefix and reject unknown algorithms, so the
//! migration needs no envelope v2.

use crate::canon;
use serde_json::{Map, Value, json};

pub const ENV_VERSION: &str = "lucidota-receipt/1";
pub const GENESIS: &str = "GENESIS";
pub const STATUSES: [&str; 3] = ["claimed", "established", "authorized"];
/// Signature algorithm tag. The only one accepted today.
pub const SIG_ALG: &str = "HS256";

fn sig_key_path() -> std::path::PathBuf {
    if let Ok(p) = std::env::var("PL_SIG_KEY")
        && !p.is_empty()
    {
        return std::path::PathBuf::from(p);
    }
    std::path::PathBuf::from("/home/hatch/workspace/keys/PL_SIG_KEY")
}

/// Read the 32-byte authority key (hex-encoded in the locked file).
/// The key VALUE is never logged and never embedded in error strings.
fn read_key() -> Result<[u8; 32], String> {
    let t = std::fs::read_to_string(sig_key_path()).map_err(|_| {
        "envelope: authority key unavailable — cannot mint or authenticate envelopes".to_string()
    })?;
    let t = t.trim();
    if t.len() != 64 || !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("envelope: authority key malformed (want 64 hex chars)".to_string());
    }
    let mut k = [0u8; 32];
    for i in 0..32 {
        k[i] = u8::from_str_radix(&t[2 * i..2 * i + 2], 16)
            .map_err(|_| "envelope: authority key malformed".to_string())?;
    }
    Ok(k)
}

/// HMAC-SHA256: the RFC 2104 construction over the vetted `sha2` primitive.
/// The primitive is audited; only the standard construction is local code.
fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    const BLOCK: usize = 64;
    let mut kb = [0u8; BLOCK];
    if key.len() > BLOCK {
        let h = Sha256::digest(key);
        kb[..32].copy_from_slice(&h);
    } else {
        kb[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK];
    let mut opad = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        ipad[i] ^= kb[i];
        opad[i] ^= kb[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(msg);
    let inner_hash = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    let out = outer.finalize();
    let mut r = [0u8; 32];
    r.copy_from_slice(&out);
    r
}

/// Constant-time equality for MAC comparison (no early exit on content).
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut d = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        d |= x ^ y;
    }
    d == 0
}

fn hex(b: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(b.len() * 2);
    for &byte in b {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0F) as usize] as char);
    }
    out
}

fn unhex(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("not hex".into());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

/// Mint a sig string for canonical envelope bytes (envelope minus seal/sig).
/// Key-injectable for hermetic tests; `wrap` reads the key file.
pub fn sign_bytes(key: &[u8], canonical_nosig: &str) -> String {
    format!(
        "{}:{}",
        SIG_ALG,
        hex(&hmac_sha256(key, canonical_nosig.as_bytes()))
    )
}

/// Check a sig string against canonical envelope bytes. Key-injectable.
pub fn verify_sig_str(key: &[u8], sig: &str, canonical_nosig: &str) -> Result<(), String> {
    let (alg, hexsig) = sig
        .split_once(':')
        .ok_or_else(|| "envelope: malformed sig (want \"ALG:hex\")".to_string())?;
    if alg != SIG_ALG {
        return Err(format!(
            "envelope: unsupported sig alg {:?} (only {:?})",
            alg, SIG_ALG
        ));
    }
    let got = unhex(hexsig).map_err(|_| "envelope: sig is not hex".to_string())?;
    let want_hex = sign_bytes(key, canonical_nosig);
    let want = unhex(want_hex.split_once(':').unwrap().1).unwrap();
    if !ct_eq(&got, &want) {
        return Err("envelope: sig mismatch — envelope NOT sealed by the authority key".into());
    }
    Ok(())
}

/// Canonical bytes that the sig covers: envelope minus `seal`, minus `sig`.
fn sig_input(env: &Map<String, Value>) -> Result<String, String> {
    let mut nosig = env.clone();
    nosig.remove("seal");
    nosig.remove("sig");
    canon::canonical(&Value::Object(nosig))
}

/// Seal a payload into an envelope. `prev_hash` links the chain.
/// Reads the authority key file; fails closed when the key is unavailable.
#[tracing::instrument(name = "envelope.wrap", skip(payload), fields(actor = %actor, claim_id = %claim_id, status = %status), err)]
pub fn wrap(
    actor: &str,
    claim_id: &str,
    status: &str,
    payload: Map<String, Value>,
    prev_hash: &str,
    ts: &str,
) -> Result<Map<String, Value>, String> {
    let key = read_key()?;
    wrap_with(&key, actor, claim_id, status, payload, prev_hash, ts)
}

/// Unicode Cf (format) code points, generated from Unicode 15.0.0 — the
/// same data the Python `_has_visible_identity` gate in compute/ledger.py
/// reads via `unicodedata` on this machine. Pinned here because std
/// exposes no general-category API; re-generate if the platform Unicode
/// version moves (any new Cf additions must be added).
fn is_format_char(c: char) -> bool {
    matches!(c as u32,
        0x000AD | 0x0061C | 0x006DD | 0x0070F | 0x008E2 | 0x0180E | 0x0FEFF
        | 0x110BD | 0x110CD | 0xE0001
        | 0x00600..=0x00605 | 0x00890..=0x00891
        | 0x0200B..=0x0200F | 0x0202A..=0x0202E
        | 0x02060..=0x02064 | 0x02066..=0x0206F
        | 0x0FFF9..=0x0FFFB | 0x13430..=0x1343F
        | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A
        | 0xE0020..=0xE007F
    )
}

/// True iff `s` contains at least one character that is neither Unicode
/// whitespace nor a Unicode format character (Cf).
///
/// Parity with the Python `_has_visible_identity` gate in
/// compute/ledger.py (NIH finding #4): a whitespace-only or Cf-only
/// identity (ZWSP etc.) must fail at ingest, not pass as identified.
/// `char::is_whitespace` reads the Unicode White_Space property — the
/// same property Python's `str.isspace()` reads per-character — plus
/// U+001C..=U+001F, which Python's `isspace()` covers beyond White_Space
/// (verified by a 213-case Python/Rust differential, 0 mismatches).
/// Non-string identities cannot exist here — the `&str` signature rules
/// them out at compile time (cf. Python IDENT-1h/i, which raises
/// UnidentifiedExecutionError at runtime).
pub fn has_visible_identity(s: &str) -> bool {
    s.chars()
        .any(|c| !c.is_whitespace() && !('\u{1C}'..='\u{1F}').contains(&c) && !is_format_char(c))
}

/// prev_hash must be GENESIS or a 64-hex-char seal. Fail closed at mint:
/// a malformed prev_hash would create a permanently unlinkable chain member.
fn valid_prev_hash(s: &str) -> bool {
    s == GENESIS || (s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Key-injectable wrap (hermetic tests; production passes the file key).
pub fn wrap_with(
    key: &[u8],
    actor: &str,
    claim_id: &str,
    status: &str,
    payload: Map<String, Value>,
    prev_hash: &str,
    ts: &str,
) -> Result<Map<String, Value>, String> {
    // Identity gate (parity with Python RT-2026-10-08-IDENT-1): reject
    // empty / whitespace-only / Cf-only identities at ingest.
    if !has_visible_identity(actor) {
        return Err("envelope: actor without visible identity — rejected at ingest".into());
    }
    if !has_visible_identity(claim_id) {
        return Err("envelope: claim_id without visible identity — rejected at ingest".into());
    }
    if !STATUSES.contains(&status) {
        return Err(format!(
            "envelope: status must be one of {:?}, got {:?}",
            STATUSES, status
        ));
    }
    if !valid_prev_hash(prev_hash) {
        return Err("envelope: prev_hash must be GENESIS or a 64-hex-char seal".into());
    }
    let payload_hash = canon::hash_record(&Value::Object(payload.clone()))?;
    let mut env = Map::new();
    env.insert("env".into(), json!(ENV_VERSION));
    env.insert("ts".into(), json!(ts));
    env.insert("actor".into(), json!(actor));
    env.insert("claim_id".into(), json!(claim_id));
    env.insert("status".into(), json!(status));
    env.insert("payload".into(), Value::Object(payload));
    env.insert("payload_hash".into(), json!(payload_hash));
    env.insert("prev_hash".into(), json!(prev_hash));
    // sig BEFORE seal: the seal covers the sig, binding the signature
    // into the chain.
    let sig = sign_bytes(key, &sig_input(&env)?);
    env.insert("sig".into(), json!(sig));
    let seal = canon::hash_record(&Value::Object(env.clone()))?;
    env.insert("seal".into(), json!(seal));
    Ok(env)
}

/// Verify one envelope: version, status vocabulary, AUTHENTICITY (sig),
/// payload binding, seal. Missing/invalid sig is a hard failure.
/// Does NOT check chain continuity — use verify_chain for a sequence.
#[tracing::instrument(name = "envelope.verify", skip(env), err)]
pub fn verify(env: &Map<String, Value>) -> Result<(), String> {
    let key = read_key()?;
    verify_with(&key, env)
}

/// Key-injectable verify (hermetic tests; production passes the file key).
pub fn verify_with(key: &[u8], env: &Map<String, Value>) -> Result<(), String> {
    let get = |k: &str| {
        env.get(k)
            .ok_or_else(|| format!("envelope: missing field {:?}", k))
    };
    let get_str = |k: &str| {
        get(k)?
            .as_str()
            .ok_or_else(|| format!("envelope: field {:?} must be a string", k))
    };
    if get("env")?.as_str() != Some(ENV_VERSION) {
        return Err(format!(
            "envelope: unsupported env version {:?}",
            get("env")?
        ));
    }
    let status = get("status")?
        .as_str()
        .ok_or("envelope: status must be a string")?;
    if !STATUSES.contains(&status) {
        return Err(format!("envelope: bad status {:?}", status));
    }
    // All documented envelope fields are required. Presence is checked
    // before authenticity so malformed envelopes fail fast with a clear
    // reason, not a misleading sig error.
    // NOTE: `ts` is an opaque string at this layer (SPEC-TRACE-008 /
    // PL-REQ-020) — it must be present, but its format is not validated
    // here; the freshness layer owns timestamp semantics.
    let ts = get_str("ts")?;
    let _ = ts;
    let actor = get_str("actor")?;
    let claim_id = get_str("claim_id")?;
    let _prev_hash = get_str("prev_hash")?;
    // Identity gate (defense in depth): wrap_with rejects invisible-only
    // identities at mint; verify rejects them too, so envelopes from a
    // non-gated minter (or a buggy authority) fail closed here as well.
    if !has_visible_identity(actor) {
        return Err("envelope: actor without visible identity — rejected".into());
    }
    if !has_visible_identity(claim_id) {
        return Err("envelope: claim_id without visible identity — rejected".into());
    }
    // AUTHENTICITY FIRST: no valid authority sig, no trust — before we
    // even look at the payload binding.
    let sig = env
        .get("sig")
        .and_then(|v| v.as_str())
        .ok_or("envelope: missing sig — envelope not sealed by the authority key")?;
    verify_sig_str(key, sig, &sig_input(env)?)?;
    let payload = get("payload")?
        .as_object()
        .ok_or("envelope: payload must be an object")?
        .clone();
    let expect_hash = canon::hash_record(&Value::Object(payload))?;
    let got_hash = get("payload_hash")?
        .as_str()
        .ok_or("envelope: payload_hash must be a string")?;
    if expect_hash != got_hash {
        return Err("envelope: payload_hash mismatch — payload tampered".into());
    }
    let mut no_seal = env.clone();
    no_seal.remove("seal");
    let expect_seal = canon::hash_record(&Value::Object(no_seal))?;
    let got_seal = get("seal")?
        .as_str()
        .ok_or("envelope: seal must be a string")?;
    if expect_seal != got_seal {
        return Err("envelope: seal mismatch — envelope tampered".into());
    }
    Ok(())
}

/// Verify a sequence: each envelope valid and prev_hash linked.
/// Reads the authority key file.
#[tracing::instrument(name = "envelope.verify_chain", skip(envs), fields(count = envs.len()), err)]
pub fn verify_chain(envs: &[Map<String, Value>]) -> Result<(), String> {
    let key = read_key()?;
    verify_chain_with(&key, envs)
}

/// Key-injectable chain verify.
pub fn verify_chain_with(key: &[u8], envs: &[Map<String, Value>]) -> Result<(), String> {
    let mut prev = GENESIS.to_string();
    for (i, e) in envs.iter().enumerate() {
        verify_with(key, e).map_err(|m| format!("envelope {}: {}", i, m))?;
        let ph = e
            .get("prev_hash")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("envelope {}: missing prev_hash", i))?;
        if ph != prev {
            return Err(format!(
                "envelope {}: chain break — prev_hash {:?} != {:?}",
                i, ph, prev
            ));
        }
        prev = e
            .get("seal")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("envelope {}: missing seal", i))?
            .to_string();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const TEST_KEY: [u8; 32] = [0x5a; 32];
    const WRONG_KEY: [u8; 32] = [0xa5; 32];

    fn payload() -> Map<String, Value> {
        json!({"kind":"assertion","claim_id":"c1","state":"implemented"})
            .as_object()
            .unwrap()
            .clone()
    }

    fn wrapped() -> Map<String, Value> {
        wrap_with(
            &TEST_KEY,
            "luci",
            "c1",
            "claimed",
            payload(),
            GENESIS,
            "2026-10-08T19:00:00Z",
        )
        .unwrap()
    }

    #[test]
    fn wrap_verify_roundtrip() {
        let e = wrapped();
        assert!(verify_with(&TEST_KEY, &e).is_ok());
    }

    #[test]
    fn sig_covers_seal_chain() {
        // seal is computed over the sig: tampering the sig breaks the seal too
        let mut e = wrapped();
        e.insert("sig".into(), json!("HS256:00"));
        assert!(verify_with(&TEST_KEY, &e).is_err());
    }

    #[test]
    fn forged_envelope_rejected() {
        // RT-2026-10-08-ENV-1 negative control: attacker mints a
        // well-formed envelope (valid chain, valid seal) WITHOUT the
        // authority key. verify MUST reject it.
        let mut e = wrapped();
        // attacker re-seals with their own key -> valid seal, foreign sig
        let attacker_sig = sign_bytes(&WRONG_KEY, &sig_input(&e).unwrap());
        e.insert("sig".into(), json!(attacker_sig));
        let seal = canon::hash_record(&Value::Object({
            let mut m = e.clone();
            m.remove("seal");
            m
        }))
        .unwrap();
        e.insert("seal".into(), json!(seal));
        let err = verify_with(&TEST_KEY, &e).unwrap_err();
        assert!(err.contains("sig mismatch"), "unexpected: {}", err);
    }

    #[test]
    fn missing_sig_rejected() {
        // attacker strips the sig and re-seals (seal is unkeyed sha256)
        let mut e = wrapped();
        e.remove("sig");
        let seal = canon::hash_record(&Value::Object({
            let mut m = e.clone();
            m.remove("seal");
            m
        }))
        .unwrap();
        e.insert("seal".into(), json!(seal));
        let err = verify_with(&TEST_KEY, &e).unwrap_err();
        assert!(err.contains("missing sig"), "unexpected: {}", err);
    }

    #[test]
    fn wrong_alg_rejected() {
        let mut e = wrapped();
        let sig = e["sig"].as_str().unwrap().to_string();
        e.insert("sig".into(), json!(sig.replacen("HS256", "Ed25519", 1)));
        // re-seal so only the alg trips
        let seal = canon::hash_record(&Value::Object({
            let mut m = e.clone();
            m.remove("seal");
            m
        }))
        .unwrap();
        e.insert("seal".into(), json!(seal));
        let err = verify_with(&TEST_KEY, &e).unwrap_err();
        assert!(err.contains("unsupported sig alg"), "unexpected: {}", err);
    }

    #[test]
    fn tampered_payload_rejected() {
        let mut e = wrap_with(
            &TEST_KEY,
            "luci",
            "c1",
            "established",
            payload(),
            GENESIS,
            "2026-10-08T19:00:00Z",
        )
        .unwrap();
        e.get_mut("payload")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("state".into(), json!("proven"));
        assert!(verify_with(&TEST_KEY, &e).is_err());
    }

    #[test]
    fn bad_status_rejected() {
        assert!(wrap_with(&TEST_KEY, "luci", "c1", "verified", payload(), GENESIS, "t").is_err());
    }

    // Identity-gate parity with Python compute/ledger.py IDENT-1f/g
    // (RT5-2026-10-08-*): whitespace-only / Cf-only identities must fail
    // at ingest. Python IDENT-1h/i (non-string identities) need no test
    // here: wrap_with takes &str, so non-strings cannot compile.
    #[test]
    fn invisible_only_actor_rejected() {
        for bad in [
            "",
            "\u{200B}",
            "\u{200C}",
            "\u{200D}",
            "\u{2060}",
            "\u{180E}",
            "\u{FEFF}",
            " \u{200B}\t\u{FEFF} ",
            "   ",
            "\t\n",
            "\u{00A0}",
        ] {
            assert!(
                wrap_with(&TEST_KEY, bad, "c1", "claimed", payload(), GENESIS, "t").is_err(),
                "invisible-only actor {bad:?} must be rejected"
            );
        }
    }

    #[test]
    fn invisible_only_claim_id_rejected() {
        for bad in ["", "   ", "\u{200B}\u{200C}", "\u{2060}"] {
            assert!(
                wrap_with(&TEST_KEY, "luci", bad, "claimed", payload(), GENESIS, "t").is_err(),
                "invisible-only claim_id {bad:?} must be rejected"
            );
        }
    }

    #[test]
    fn visible_identities_accepted() {
        // Mixed invisible + one visible char passes; normal ids pass.
        for good in [
            "luci",
            " s ",
            "a\u{200B}",
            "\u{FEFF}operator-1",
            "user@example",
        ] {
            assert!(
                wrap_with(&TEST_KEY, good, "c1", "claimed", payload(), GENESIS, "t").is_ok(),
                "visible identity {good:?} must be accepted"
            );
        }
        assert!(has_visible_identity("s"));
        assert!(!has_visible_identity(" \u{200B}"));
    }

    #[test]
    fn chain_links() {
        let e1 = wrap_with(&TEST_KEY, "luci", "c1", "claimed", payload(), GENESIS, "t1").unwrap();
        let s1 = e1["seal"].as_str().unwrap().to_string();
        let e2 = wrap_with(&TEST_KEY, "luci", "c1", "authorized", payload(), &s1, "t2").unwrap();
        assert!(verify_chain_with(&TEST_KEY, &[e1, e2]).is_ok());
    }

    #[test]
    fn chain_break_detected() {
        let e1 = wrap_with(&TEST_KEY, "luci", "c1", "claimed", payload(), GENESIS, "t1").unwrap();
        let e2 = wrap_with(
            &TEST_KEY,
            "luci",
            "c1",
            "authorized",
            payload(),
            GENESIS,
            "t2",
        )
        .unwrap();
        assert!(verify_chain_with(&TEST_KEY, &[e1, e2]).is_err());
    }

    #[test]
    fn forged_chain_member_rejected() {
        // attacker splices one forged envelope into an otherwise valid chain
        let e1 = wrap_with(&TEST_KEY, "luci", "c1", "claimed", payload(), GENESIS, "t1").unwrap();
        let s1 = e1["seal"].as_str().unwrap().to_string();
        let mut evil = wrap_with(
            &WRONG_KEY,
            "mallory",
            "c1",
            "established",
            payload(),
            &s1,
            "t2",
        )
        .unwrap();
        // attacker presents it as authority-sealed: chain links, sig is foreign
        let _ = &mut evil;
        assert!(verify_chain_with(&TEST_KEY, &[e1, evil]).is_err());
    }

    #[test]
    fn missing_required_fields_rejected() {
        // The module docs say ts/actor/claim_id/prev_hash are all required;
        // verify must enforce presence, not just sig/payload/seal.
        for field in ["ts", "actor", "claim_id", "prev_hash"] {
            let mut e = wrapped();
            e.remove(field);
            // re-seal so only the missing field trips (seal is unkeyed)
            let seal = canon::hash_record(&Value::Object({
                let mut m = e.clone();
                m.remove("seal");
                m
            }))
            .unwrap();
            e.insert("seal".into(), json!(seal));
            // re-sign too: otherwise the sig check fires first and the
            // test wouldn't prove the presence check exists.
            let sig = sign_bytes(&TEST_KEY, &sig_input(&e).unwrap());
            e.insert("sig".into(), json!(sig));
            let seal2 = canon::hash_record(&Value::Object({
                let mut m = e.clone();
                m.remove("seal");
                m
            }))
            .unwrap();
            e.insert("seal".into(), json!(seal2));
            let err = verify_with(&TEST_KEY, &e).unwrap_err();
            assert!(
                err.contains("missing field"),
                "field {:?}: unexpected error: {}",
                field,
                err
            );
        }
    }

    #[test]
    fn invisible_actor_rejected_at_verify() {
        // Defense in depth: wrap_with gates at mint, but verify must also
        // reject an invisible-only actor from a non-gated minter, even
        // with a valid authority sig.
        let mut e = wrapped();
        e.insert("actor".into(), json!("   \u{200B}"));
        let sig = sign_bytes(&TEST_KEY, &sig_input(&e).unwrap());
        e.insert("sig".into(), json!(sig));
        let seal = canon::hash_record(&Value::Object({
            let mut m = e.clone();
            m.remove("seal");
            m
        }))
        .unwrap();
        e.insert("seal".into(), json!(seal));
        let err = verify_with(&TEST_KEY, &e).unwrap_err();
        assert!(err.contains("visible identity"), "unexpected: {}", err);
    }

    #[test]
    fn malformed_prev_hash_rejected_at_wrap() {
        for bad in [
            "",
            "not-a-hash",
            "GENESI",
            "genesis",
            &"00".repeat(63),
            &"zz".repeat(32),
        ] {
            assert!(
                wrap_with(&TEST_KEY, "luci", "c1", "claimed", payload(), bad, "t").is_err(),
                "prev_hash {bad:?} must be rejected at mint"
            );
        }
        // GENESIS and real seals pass the format gate.
        let s1 = wrapped()["seal"].as_str().unwrap().to_string();
        assert!(wrap_with(&TEST_KEY, "luci", "c1", "claimed", payload(), GENESIS, "t").is_ok());
        assert!(wrap_with(&TEST_KEY, "luci", "c1", "claimed", payload(), &s1, "t").is_ok());
        assert!(valid_prev_hash(GENESIS));
        assert!(valid_prev_hash(&s1));
        assert!(!valid_prev_hash(""));
    }
}
