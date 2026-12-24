//! Audit levels. Deterministic: same ledger + same mode = same result.
//! --integrity: JSON validity, schema, hash chain, canonical form
//! --semantics: claims exist, no orphans, no mutated claims, valid dims/actors/timestamps
//! --evidence:  every ASSERTED-or-better dimension should have a probe contract
//!              where the protocol requires one (proven)
//! --freshness: observed_at freshness window + replay/duplicate detection
//!              (closes RT-2026-10-08-STALE-EXEC on the raw-append path)
//! --reprobe:   everything + re-execute verification probes and bind
//!              stdout_digest to an actual probe run
//! --full:      integrity + semantics + evidence + freshness
use crate::checkpoint;
use crate::ledger;
use crate::model;
use crate::time;
use serde_json::{Map, Value};

/// Freshness window: a verification's observed_at must be within 24h before
/// its recorded_at. An observation appended long after it happened is stale —
/// re-probe instead of replaying. (Closes the "refresh the timestamps"
/// half of RT-2026-10-08-STALE-EXEC.)
pub const FRESHNESS_WINDOW_SECS: u64 = 86_400;
/// Clock-skew tolerance: observed_at may not be in the future beyond this.
pub const CLOCK_SKEW_SECS: u64 = 300;

#[derive(Debug, Default)]
pub struct Report {
    pub failures: Vec<String>,
    pub warnings: Vec<String>,
    pub checked: usize,
}

impl Report {
    pub fn fail(&mut self, m: String) {
        self.failures.push(m);
    }
    pub fn warn(&mut self, m: String) {
        self.warnings.push(m);
    }
    pub fn ok(&self) -> bool {
        self.failures.is_empty()
    }
}

fn strf(e: &Map<String, Value>, k: &str) -> Option<String> {
    e.get(k).and_then(|v| v.as_str()).map(|s| s.to_string())
}

/// --integrity
pub fn integrity(entries: &[Map<String, Value>], rep: &mut Report) {
    rep.checked += entries.len();
    // chain (I1, I2); read_strict already enforced I3 (parse) + schema
    if let Err(e) = ledger::verify_chain(entries) {
        rep.fail(format!("integrity: {}", e));
    }
    // Authenticated checkpoints (Sun Eater P4): when a checkpoint key
    // is configured ($PL_CKPT_KEY), every checkpoint in the chain must
    // authenticate — the unkeyed chain alone cannot detect a rewrite
    // (RT-SWEEP-001). Unconfigured: not engaged (status quo).
    if checkpoint::key_path().is_some() {
        match checkpoint::read_key() {
            Ok(key) => {
                if let Err(e) = checkpoint::verify_checkpoints(entries, &key) {
                    rep.fail(format!("integrity: {}", e));
                }
            }
            Err(e) => rep.fail(format!("integrity: {}", e)),
        }
    }
    // Ed25519 checkpoints (v2): authenticated from public material
    // alone ($PL_CHECKPOINT_PUBKEY — hex or a path to a file holding
    // it), so an independent verifier who does not trust the ledger
    // writer can authenticate them in a fresh process. A signed
    // checkpoint that cannot be authenticated — no key provided, or
    // an invalid signature — fails the audit, naming the checkpoint.
    // Unsigned checkpoints are reported as UNSIGNED warnings: never
    // a failure of the whole chain, never counted as authenticated
    // (back-compat with pre-phase-8 ledgers).
    if checkpoint::ed_pubkey_configured() {
        match checkpoint::read_ed_pubkey() {
            Ok(vk) => match checkpoint::verify_checkpoints_v2(entries, Some(&vk)) {
                Ok(arep) => {
                    for ln in &arep.unsigned {
                        rep.warn(format!(
                            "integrity: checkpoint line {} UNSIGNED — not authenticated",
                            ln
                        ));
                    }
                }
                Err(e) => rep.fail(format!("integrity: {}", e)),
            },
            Err(e) => rep.fail(format!("integrity: {}", e)),
        }
    } else if checkpoint::has_ed25519_checkpoints(entries) {
        rep.fail(
            "integrity: Ed25519-signed checkpoint present but PL_CHECKPOINT_PUBKEY \
             is not set — checkpoint cannot be authenticated"
                .into(),
        );
    } else {
        for ln in checkpoint::unsigned_checkpoint_lines(entries) {
            rep.warn(format!(
                "integrity: checkpoint line {} UNSIGNED — not authenticated",
                ln
            ));
        }
    }
    for (i, e) in entries.iter().enumerate() {
        let ln = i + 1;
        for k in ["kind", "schema", "prev_hash", "hash", "recorded_at"] {
            if !e.contains_key(k) {
                rep.fail(format!("integrity: line {} missing {}", ln, k));
            }
        }
        // canonical form check: re-canonicalize and compare bytes is implied
        // by hash verification above; nothing further needed.
    }
}

/// --semantics
pub fn semantics(entries: &[Map<String, Value>], rep: &mut Report) {
    // fold enforces I4 (orphans), I7 (immutability), valid dims
    match model::fold(entries) {
        Ok(claims) => {
            rep.checked += claims.len();
            // Lifecycle + staleness tracking per (claim, dim).
            use std::collections::HashMap;
            let mut asserted_at: HashMap<(String, String), usize> = HashMap::new();
            let mut last_result: HashMap<(String, String), (usize, String)> = HashMap::new();
            for (i, e) in entries.iter().enumerate() {
                let ln = i + 1;
                if strf(e, "actor").map(|s| s.is_empty()).unwrap_or(true) {
                    rep.fail(format!("semantics: line {} empty actor", ln));
                }
                let kind = strf(e, "kind").unwrap_or_default();
                if kind == "assertion" || kind == "verification" {
                    let dim = strf(e, "state").unwrap_or_default();
                    if !model::DIMS.contains(&dim.as_str()) {
                        rep.fail(format!(
                            "semantics: line {} invalid dimension {:?}",
                            ln, dim
                        ));
                    }
                    let cid = strf(e, "claim_id").unwrap_or_default();
                    let key = (cid.clone(), dim.clone());
                    if kind == "assertion" {
                        if let Some((vln, _)) = last_result.get(&key) {
                            // B6 stale verification: a verification that predates the
                            // newest assertion no longer speaks for this dimension.
                            rep.fail(format!(
                                "semantics: line {} STALE verification — assertion at line {} supersedes verification at line {} for {}:{}",
                                vln, ln, vln, cid, dim
                            ));
                        }
                        asserted_at.insert(key, ln);
                    } else {
                        if !asserted_at.contains_key(&key) {
                            // B2 lifecycle: ASSERTED must precede PROBED/VERIFIED.
                            rep.fail(format!(
                                "semantics: line {} verification without prior assertion for {}:{} (lifecycle violation)",
                                ln, cid, dim
                            ));
                        }
                        let r = strf(e, "result").unwrap_or_default();
                        if !["pass", "fail", "error", "timeout"].contains(&r.as_str()) {
                            rep.fail(format!("semantics: line {} invalid result {:?}", ln, r));
                        }
                        if let Some((pln, pr)) = last_result.get(&key)
                            && pr == "pass"
                            && r != "pass"
                        {
                            rep.warn(format!(
                                "semantics: line {} REGRESSION — {}:{} was pass at line {}, now {}",
                                ln, cid, dim, pln, r
                            ));
                        }
                        last_result.insert(key, (ln, r));
                    }
                    // I5: VERIFIED must come from a verification event — structural,
                    // enforced by fold (only verification events set VERIFIED).
                }
            }
        }
        Err(m) => rep.fail(format!("semantics: {}", m)),
    }
}

/// --evidence: proven assertions should carry a probe contract.
pub fn evidence(entries: &[Map<String, Value>], rep: &mut Report) {
    for (i, e) in entries.iter().enumerate() {
        let ln = i + 1;
        let kind = strf(e, "kind").unwrap_or_default();
        if kind == "assertion" && strf(e, "state").as_deref() == Some("proven") {
            match e.get("probe") {
                Some(Value::Object(_)) => {}
                Some(Value::String(s)) if !s.is_empty() => {
                    rep.warn(format!(
                        "evidence: line {} proven probe is a raw string, prefer typed probe",
                        ln
                    ));
                }
                _ => rep.warn(format!(
                    "evidence: line {} proven assertion has no probe contract",
                    ln
                )),
            }
            if strf(e, "target").is_none() {
                rep.warn(format!(
                    "evidence: line {} proven assertion has no target",
                    ln
                ));
            }
        }
        if kind == "verification" {
            for k in [
                "result",
                "exit_code",
                "duration_ms",
                "stdout_digest",
                "observed_at",
            ] {
                if !e.contains_key(k) {
                    rep.fail(format!("evidence: line {} verification missing {}", ln, k));
                }
            }
        }
    }
}

/// --freshness: temporal integrity of verification records.
///
/// 1. FRESHNESS WINDOW. observed_at must parse as strict RFC3339, must not
///    be in the future (beyond 5min clock skew), and recorded_at must be
///    within 24h after observed_at. A verification appended long after the
///    observation is stale evidence — the honest move is re-probing.
///
/// 2. REPLAY / DUPLICATE DETECTION. Two verification records with
///    byte-identical evidence content — (claim_id, dim, canonical probe,
///    stdout_digest, duration_ms, exit_code) — are the same observation
///    recorded twice. The second one is a REPLAY unless the CLI witnessed
///    two genuinely separate probe runs: every `pl verify` stamps a fresh
///    `run_id` per execution, so distinct run_ids mean a legitimate
///    re-verification (allowed, noted), while same-or-missing run_ids mean
///    the record was copied, not re-observed (hard failure).
///    This is what kills RT-2026-10-08-STALE-EXEC: the mallory replay
///    copied duration_ms=1377 and the digest verbatim with fresh
///    timestamps — the content key collides with the genuine record.
///
/// Runs on every entry regardless of append path: raw-appended records
/// face exactly the same checks as CLI-appended ones.
pub fn freshness(entries: &[Map<String, Value>], rep: &mut Report) {
    use std::collections::HashMap;
    // evidence-content key -> (first line, run_id)
    let mut seen: HashMap<String, (usize, String)> = HashMap::new();
    for (i, e) in entries.iter().enumerate() {
        let ln = i + 1;
        if e.get("kind").and_then(|v| v.as_str()) != Some("verification") {
            continue;
        }
        rep.checked += 1;
        // --- 1. freshness window ---
        let obs = strf(e, "observed_at").unwrap_or_default();
        let rec = strf(e, "recorded_at").unwrap_or_default();
        match (time::parse_iso8601(&obs), time::parse_iso8601(&rec)) {
            (Ok(o), Ok(r)) => {
                if o > r + CLOCK_SKEW_SECS {
                    rep.fail(format!(
                        "freshness: line {} observed_at is more than 5min in the future vs recorded_at",
                        ln
                    ));
                }
                if r > o + FRESHNESS_WINDOW_SECS {
                    rep.fail(format!(
                        "freshness: line {} STALE — observed_at is more than 24h before recorded_at; re-probe instead of replaying",
                        ln
                    ));
                }
            }
            _ => rep.fail(format!(
                "freshness: line {} unparsable observed_at/recorded_at ({:?}/{:?})",
                ln, obs, rec
            )),
        }
        // --- 2. replay / duplicate detection ---
        let cid = strf(e, "claim_id").unwrap_or_default();
        let dim = strf(e, "state").unwrap_or_default();
        let probe_canon = e
            .get("probe")
            .map(|p| crate::canon::canonical_any(p).unwrap_or_default())
            .unwrap_or_default();
        let digest = strf(e, "stdout_digest").unwrap_or_default();
        let dur = e
            .get("duration_ms")
            .map(|v| v.to_string())
            .unwrap_or_default();
        let xc = e
            .get("exit_code")
            .map(|v| v.to_string())
            .unwrap_or_default();
        let key = format!(
            "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
            cid, dim, probe_canon, digest, dur, xc
        );
        let run_id = strf(e, "run_id").unwrap_or_default();
        if let Some((prev_ln, prev_run)) = seen.get(&key) {
            if !run_id.is_empty() && !prev_run.is_empty() && run_id != *prev_run {
                rep.warn(format!(
                    "freshness: line {} re-verifies {}:{} (distinct run_id {} vs line {}) — legitimate re-observation",
                    ln, cid, dim, &run_id[..8.min(run_id.len())], prev_ln
                ));
            } else {
                rep.fail(format!(
                    "freshness: line {} REPLAY — identical evidence content already recorded at line {} ({}:{}); a copied record is not a new observation",
                    ln, prev_ln, cid, dim
                ));
            }
        } else {
            seen.insert(key, (ln, run_id));
        }
    }
}

/// --reprobe: bind every verification's stdout_digest to an ACTUAL probe
/// run. Each verification record's probe is re-executed (60s timeout, same
/// machinery as `pl verify`) and the fresh stdout_digest must equal the
/// recorded one. A digest that no probe run produces is fabricated
/// evidence — hard failure. (Closes the "stdout_digest not bound" half of
/// RT-2026-10-08-STALE-EXEC.)
///
/// Explicit opt-in: only deterministic probes belong here. A probe whose
/// output legitimately varies run-to-run will fail reprobe — that is the
/// check working as designed, not a false positive.
pub fn reprobe(entries: &[Map<String, Value>], rep: &mut Report) {
    for (i, e) in entries.iter().enumerate() {
        let ln = i + 1;
        if e.get("kind").and_then(|v| v.as_str()) != Some("verification") {
            continue;
        }
        rep.checked += 1;
        let cid = strf(e, "claim_id").unwrap_or_default();
        let dim = strf(e, "state").unwrap_or_default();
        let def = match e.get("probe") {
            Some(p) => match crate::probe::parse(p) {
                Ok(d) => d,
                Err(m) => {
                    rep.fail(format!(
                        "reprobe: line {} probe contract invalid: {}",
                        ln, m
                    ));
                    continue;
                }
            },
            None => {
                rep.fail(format!(
                    "reprobe: line {} verification has no probe to re-execute",
                    ln
                ));
                continue;
            }
        };
        let outcome = crate::probe::execute(&def);
        let recorded_digest = strf(e, "stdout_digest").unwrap_or_default();
        if outcome.stdout_digest != recorded_digest {
            rep.fail(format!(
                "reprobe: line {} ({}:{}) stdout_digest NOT BOUND — recorded {}... != fresh probe run {}...",
                ln,
                cid,
                dim,
                &recorded_digest[..16.min(recorded_digest.len())],
                &outcome.stdout_digest[..16.min(outcome.stdout_digest.len())]
            ));
            continue;
        }
        let recorded_result = strf(e, "result").unwrap_or_default();
        if outcome.result != recorded_result {
            rep.fail(format!(
                "reprobe: line {} ({}:{}) result drift — recorded {:?} but fresh probe run gives {:?}",
                ln, cid, dim, recorded_result, outcome.result
            ));
        }
    }
}
