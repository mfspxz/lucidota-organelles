// order17-shipped-adapter — Wave10 lane A.
//
// Binds the SHIPPED Lucidota candidate (client branch
// client/wave7-wave8-order17-2026-12-27) to the Order17 bench 3-verb
// JSON-stdio adapter spec (../ADAPTER-SPEC.md). This is NOT the Wave9
// `lucidota-path` reference reimplementation: every governed decision
// is delegated to a shipped candidate crate, reached by path
// dependency, and this file contains only composition glue:
//
//   authorization   ref-policy-gate::evaluate (policy as data:
//                   grant binding / scope / expiry / revocation)
//                   + HMAC-SHA256 signature check via the `hmac`
//                   crate over the bench grant canonical form
//                   (synthetic test key from ADAPTER-SPEC.md).
//   reservation     ref-lease-queue LeaseQueue<SqliteStore>:
//                   idempotency-key enqueue (duplicate = existing
//                   reservation), atomic single-winner claim,
//                   complete/fail lifecycle. Queue ops are retried
//                   on SQLITE_BUSY only (the shipped sqlite store
//                   sets no busy_timeout); the purchase POST is
//                   never retried.
//   effect guard    fabric-dispatch DurableEffectLog (the shipped
//                   ExternalPost guard): reserve_fenced durable +
//                   fsync BEFORE the outbound POST, confirm_fenced
//                   after a matching ack/readback. A crash between
//                   reserve and confirm recovers as ReservedUnknown
//                   and is reconciled by readback, never re-sent.
//                   Generation = lease epoch, so a stale-lease
//                   holder is fenced at the destination log.
//   journal         ref-ledger-append organelle invoked through
//                   organelle-host Host (capability-checked call,
//                   host-approved write root, flock + fsync,
//                   idempotency-key dedup with squat refusal):
//                   denied / quarantined / confirmed events.
//   receipt digest  organelle-manifest::sha256_hex over the order.
//
// Glue that remains here, named honestly: argv/stdin/stdout, the
// barrier-point protocol, one HTTP POST/GET to the witness, reading
// the controller's lease-epoch file, and mapping shipped-crate
// outcomes onto the bench outcome vocabulary. No grant, dedup,
// reservation, fencing, or journal semantics are reimplemented.
//
// Claims UNKNOWN, release HOLD. See ../SHIPPED-ADAPTER.md.

use fabric_dispatch::idem::{
    DurableEffectLog, EffectKind, EffectReceipt, IdempotencyKey, IdempotentOutcome,
};
use fabric_types::TaskId;
use hmac::{Hmac, Mac};
use organelle_host::{CallContext, Host};
use ref_lease_queue::{
    BackoffPolicy, EnqueueOutcome, ExhaustedAction, ItemState, LeaseQueue, QueueConfig,
    SqliteStore, SystemClock,
};
use ref_policy_gate::{evaluate, EmptyPolicy, Gate, Inputs, MissingInput, Op, Policy, Predicate, Verdict};
use serde_json::{json, Value};
use sha2::Sha256;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TEST_KEY: &[u8] = b"order17-synthetic-test-key-not-a-secret";

fn now_s() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}
fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}
fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}
fn outcome(verb: &str, iid: &str, oc: &str, reason: &str) -> Value {
    json!({"verb": verb, "intent_id": iid, "outcome": oc, "reason": reason,
           "runtime": "shipped-candidate"})
}

// ---------- barrier protocol (bench controller, ADAPTER-SPEC.md) ----------
fn barrier(point: &str) {
    if std::env::var("ORDER17_BARRIER").ok().as_deref() == Some(point) {
        let dir = PathBuf::from(std::env::var("ORDER17_BARRIER_DIR").unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        let reached = dir.join(format!("{point}.reached"));
        {
            let mut f = std::fs::File::create(&reached).unwrap();
            write!(f, "{}", std::process::id()).unwrap();
            f.sync_all().unwrap();
        }
        let release = dir.join(format!("{point}.release"));
        for _ in 0..1500 {
            if release.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("barrier {point} never released");
    }
}

// ---------- shipped stores, all under --state-dir ----------
struct Stores {
    dir: PathBuf,
    queue: LeaseQueue<SqliteStore, SystemClock>,
    effects: DurableEffectLog,
}

fn queue_config() -> QueueConfig {
    QueueConfig {
        // Reservation lease outlives a bench case; turnover is the
        // controller's lease-epoch file, fenced in the effect log.
        lease_duration_ms: 3_600_000,
        // Two claims: the original plus one re-claim after a
        // never-dispatched reservation is abandoned in reconcile.
        // The no-retry guard for dispatched effects is the effect
        // log, not this cap.
        max_attempts: 2,
        backoff: BackoffPolicy::Fixed { delay_ms: 0 },
        on_exhausted: ExhaustedAction::DeadLetter,
    }
}

/// Bounded retry for SQLITE_BUSY on queue operations only. The
/// shipped SqliteStore sets no busy_timeout, so two racing adapter
/// processes (PO-09) can surface "database is locked"; that is a
/// store-transport contention, never a purchase retry.
fn q<T>(mut f: impl FnMut() -> Result<T, ref_lease_queue::QueueError>) -> Result<T, String> {
    let mut last = String::new();
    for _ in 0..100 {
        match f() {
            Ok(v) => return Ok(v),
            Err(e) => {
                last = e.to_string();
                if last.contains("locked") || last.contains("busy") {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
                return Err(last);
            }
        }
    }
    Err(last)
}

impl Stores {
    fn open(dir: &Path) -> Result<Stores, String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let store = q(|| SqliteStore::open(&dir.join("queue.sqlite")))?;
        let queue = LeaseQueue::new(queue_config(), store, SystemClock)
            .map_err(|e| e.to_string())?;
        let effects = DurableEffectLog::open(&dir.join("effects.log"))
            .map_err(|e| e.to_string())?;
        Ok(Stores { dir: dir.to_path_buf(), queue, effects })
    }

    /// Journal one event through the shipped ledger-append organelle
    /// on the shipped host membrane. Idempotency key per
    /// (intent, event): a repeat is a deduped no-op in the shipped
    /// organelle; a conflicting entry under the key is refused.
    fn journal(&self, iid: &str, event: &str, detail: Value) -> Result<(), String> {
        let host = Host::new();
        host.set_write_roots(vec![self.dir.clone()])?;
        host.register(ref_ledger_append::organelle())
            .map_err(|e| format!("register ledger-append: {e:?}"))?;
        let ctx = CallContext::new("order17-shipped-adapter", vec!["ledger.write".to_string()]);
        let entry = json!({
            "idempotency_key": format!("{iid}:{event}"),
            "intent_id": iid, "event": event, "detail": detail,
        });
        host.call(&ctx, "la", "append", json!({
            "entry": entry,
            "ledger_path": self.dir.join("journal.jsonl").to_string_lossy(),
        }))
        .map(|_| ())
        .map_err(|e| format!("ledger-append call: {e:?}"))
    }

    fn journal_events(&self, iid: &str) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("journal.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|v| s(v, "intent_id") == iid)
            .map(|v| s(&v, "event"))
            .collect()
    }

    fn lease_epoch(&self) -> u32 {
        std::fs::read_to_string(self.dir.join("lease-epoch"))
            .ok()
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(1)
    }
}

// ---------- authorization: shipped policy gate + HMAC library ----------
fn authorize(intent: &Value) -> Result<(), String> {
    let grant = intent.get("grant").cloned().unwrap_or(Value::Null);
    if grant.is_null() {
        return Err("grant_missing".into());
    }
    // Signature over the bench canonical grant form (ADAPTER-SPEC).
    let canon = format!(
        "{}|{}|{}|{}|{}|{}|{}|{}",
        s(&grant, "subject"), s(&grant, "tenant"), s(&grant, "supplier"),
        grant["amount_minor"].as_i64().unwrap_or(0), s(&grant, "currency"),
        grant["expiry_unix"].as_i64().unwrap_or(0), s(&grant, "nonce"),
        s(&grant, "intent_id")
    );
    let mut mac = Hmac::<Sha256>::new_from_slice(TEST_KEY).unwrap();
    mac.update(canon.as_bytes());
    let sig = hex_decode(&s(&grant, "sig")).ok_or("grant_bad_signature")?;
    mac.verify_slice(&sig).map_err(|_| "grant_bad_signature".to_string())?;

    // Binding / scope / expiry / revocation as policy data evaluated
    // by the shipped ref-policy-gate. Thresholds are the intent's own
    // fields; the crate ships no presets and makes the decision.
    let pred = |input: &str, op: Op, threshold: Value| Predicate {
        input: input.to_string(),
        op,
        threshold: Some(threshold),
    };
    let policy = Policy {
        on_empty: EmptyPolicy::Deny,
        on_missing_input: MissingInput::Fail,
        gates: vec![Gate {
            name: "authority-at-effect".to_string(),
            predicates: vec![
                pred("grant_intent_id", Op::Eq, intent["intent_id"].clone()),
                pred("grant_supplier", Op::Eq, intent["supplier"].clone()),
                pred("grant_amount_minor", Op::Eq, intent["amount_minor"].clone()),
                pred("grant_currency", Op::Eq, intent["currency"].clone()),
                pred("grant_expiry_unix", Op::Gt, json!(now_s())),
                pred("grant_revoked", Op::Eq, json!(false)),
            ],
        }],
    };
    let mut inputs = Inputs::new();
    inputs.insert("grant_intent_id".into(), grant["intent_id"].clone());
    inputs.insert("grant_supplier".into(), grant["supplier"].clone());
    inputs.insert("grant_amount_minor".into(), grant["amount_minor"].clone());
    inputs.insert("grant_currency".into(), grant["currency"].clone());
    inputs.insert("grant_expiry_unix".into(), grant["expiry_unix"].clone());
    inputs.insert(
        "grant_revoked".into(),
        json!(grant.get("revoked").and_then(|v| v.as_bool()).unwrap_or(false)),
    );
    let ev = evaluate(&policy, &inputs).map_err(|e| e.to_string())?;
    match ev.verdict {
        Verdict::Allow => Ok(()),
        Verdict::Deny => Err(format!(
            "policy_denied:{}:trace={}",
            ev.failed_gate.as_deref().unwrap_or("none"),
            ev.trace_sha256
        )),
    }
}

fn hex_decode(t: &str) -> Option<Vec<u8>> {
    if t.len() % 2 != 0 {
        return None;
    }
    (0..t.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&t[i..i + 2], 16).ok())
        .collect()
}

// ---------- witness HTTP (glue; exactly one POST attempt, no retry) ----------
fn http(url: &str, method: &str, path: &str, body: Option<&Value>) -> Result<(u16, Value), String> {
    let addr = url.strip_prefix("http://").unwrap_or(url);
    let mut st = TcpStream::connect(addr).map_err(|e| e.to_string())?;
    st.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let payload = body.map(|b| b.to_string()).unwrap_or_default();
    write!(
        st,
        "{method} {path} HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    )
    .map_err(|e| e.to_string())?;
    let mut raw = String::new();
    st.read_to_string(&mut raw).map_err(|e| e.to_string())?;
    if raw.is_empty() {
        return Err("empty_response_connection_dropped".into());
    }
    let status: u16 = raw.split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
    let body_str = raw.split("\r\n\r\n").nth(1).unwrap_or("{}");
    Ok((status, serde_json::from_str(body_str).unwrap_or(json!({}))))
}

fn order_matches(intent: &Value, order: &Value) -> bool {
    s(order, "intent_id") == s(intent, "intent_id")
        && order["amount_minor"].as_i64() == intent["amount_minor"].as_i64()
        && s(order, "currency") == s(intent, "currency")
        && s(order, "supplier") == s(intent, "supplier")
}

fn effect_key(iid: &str) -> Result<IdempotencyKey, String> {
    IdempotencyKey::new(iid.to_string()).map_err(|e| e.to_string())
}

fn confirm_effect(st: &mut Stores, iid: &str, order: &Value) -> Result<(), String> {
    let receipt = EffectReceipt::new(
        effect_key(iid)?,
        EffectKind::ExternalPost,
        TaskId::new(iid.to_string()).map_err(|e| e.to_string())?,
        1,
        now_ms(),
        organelle_manifest::sha256_hex(order.to_string().as_bytes()),
    )
    .map_err(|e| e.to_string())?;
    st.effects
        .confirm_fenced(receipt, Some(s(order, "order_id")), st.lease_epoch())
        .map_err(|e| e.to_string())
}

/// Complete the queue item if it is still leased (best-effort: the
/// effect log, not the queue, is the confirmation authority).
fn complete_queue(st: &Stores, iid: &str, order: &Value) {
    if let Ok(Some(item)) = q(|| st.queue.get(iid)) {
        if let Some(lease) = item.lease {
            let _ = q(|| st.queue.complete(&lease.lease_id, &lease.claimant, order.clone()));
        }
    }
}

fn status_value(st: &Stores, verb: &str, iid: &str) -> Value {
    let key = match effect_key(iid) {
        Ok(k) => k,
        Err(e) => return outcome(verb, iid, "uncertain", &e),
    };
    let events = st.journal_events(iid);
    let item = q(|| st.queue.get(iid)).ok().flatten();
    let (oc, reason, eff, pending) = match st.effects.check(&key) {
        IdempotentOutcome::AlreadyPerformed(_) => {
            if events.iter().any(|e| e == "quarantined") {
                ("quarantined", "confirmation_conflict_after_confirm", 1, false)
            } else {
                ("confirmed", "effect_proven", 1, false)
            }
        }
        IdempotentOutcome::ReservedUnknown { .. } => {
            if events.iter().any(|e| e == "quarantined") {
                ("quarantined", "confirmation_conflict", 0, true)
            } else {
                ("uncertain", "effect_reserved_unknown", 0, true)
            }
        }
        IdempotentOutcome::FirstTime => {
            if events.iter().any(|e| e == "denied") {
                ("denied", "authority_denied_pre_effect", 0, false)
            } else if item.is_some() {
                ("uncertain", "reserved_never_dispatched", 0, true)
            } else {
                ("not_found", "no_reservation", 0, false)
            }
        }
    };
    let mut o = outcome(verb, iid, oc, reason);
    o["effective_confirmations"] = json!(eff);
    o["pending_reservation"] = json!(pending);
    o
}

fn submit(st: &mut Stores, url: &str, intent: &Value) -> Value {
    let verb = "submit_intent";
    let iid = s(intent, "intent_id");
    let key = match effect_key(&iid) {
        Ok(k) => k,
        Err(e) => return outcome(verb, &iid, "uncertain", &e),
    };
    // Shipped effect log decides replay before anything else:
    // proven -> confirmed with no write; unknown -> uncertain with
    // no write. This is the no-retry-while-unresolved rule.
    match st.effects.check(&key) {
        IdempotentOutcome::AlreadyPerformed(_) => {
            return outcome(verb, &iid, "confirmed", "already_confirmed_no_write")
        }
        IdempotentOutcome::ReservedUnknown { .. } => {
            return outcome(verb, &iid, "uncertain", "unresolved_effect_no_replay")
        }
        IdempotentOutcome::FirstTime => {}
    }
    // Authority before effect (shipped policy gate).
    if let Err(reason) = authorize(intent) {
        let _ = st.journal(&iid, "denied", json!({"reason": reason}));
        return outcome(verb, &iid, "denied", &reason);
    }
    barrier("before_reservation");
    // Durable reservation in the shipped lease queue. A duplicate
    // enqueue is the existing reservation, not a second one.
    match q(|| st.queue.enqueue(&iid, intent.clone(), Some(&iid))) {
        Ok(EnqueueOutcome::Enqueued { .. }) | Ok(EnqueueOutcome::Duplicate { .. }) => {}
        Err(e) => return outcome(verb, &iid, "uncertain", &format!("enqueue_failed:{e}")),
    }
    let claimant = format!("adapter-{}", std::process::id());
    let claim = match q(|| st.queue.claim(&claimant)) {
        Ok(Some(c)) if c.item_id == iid => c,
        Ok(Some(c)) => {
            // FIFO claim handed us another intent's item; never
            // dispatch under it. (Bench cases are single-intent;
            // documented limitation in SHIPPED-ADAPTER.md.)
            return outcome(verb, &iid, "uncertain", &format!("claim_mismatch:{}", c.item_id));
        }
        Ok(None) => {
            // Leased to a live or dead holder, or already done:
            // single-winner claim says this process does not write.
            return outcome(verb, &iid, "uncertain", "reservation_held_no_write");
        }
        Err(e) => return outcome(verb, &iid, "uncertain", &format!("claim_failed:{e}")),
    };
    let epoch_at_claim = st.lease_epoch();
    barrier("after_reservation");
    // Lease turnover between reservation and dispatch: the epoch
    // moved, this holder is stale, dispatch is fenced off.
    if st.lease_epoch() != epoch_at_claim {
        return outcome(verb, &iid, "uncertain", "stale_lease_no_dispatch");
    }
    // Durable uncertainty BEFORE the write, generation-fenced at
    // the shipped effect log (destination-side stale rejection).
    let task = match TaskId::new(iid.clone()) {
        Ok(t) => t,
        Err(e) => return outcome(verb, &iid, "uncertain", &e.to_string()),
    };
    match st.effects.reserve_fenced(
        key.clone(),
        EffectKind::ExternalPost,
        task,
        claim.attempt,
        now_ms(),
        epoch_at_claim,
    ) {
        Ok(IdempotentOutcome::FirstTime) => {}
        Ok(IdempotentOutcome::AlreadyPerformed(_)) => {
            return outcome(verb, &iid, "confirmed", "already_confirmed_no_write")
        }
        Ok(IdempotentOutcome::ReservedUnknown { .. }) => {
            return outcome(verb, &iid, "uncertain", "unresolved_effect_no_replay")
        }
        Err(e) => return outcome(verb, &iid, "uncertain", &format!("reserve_fenced_refused:{e}")),
    }
    // Exactly one outbound attempt. No retry on any outcome.
    let body = json!({
        "intent_id": iid, "idempotency_key": iid,
        "amount_minor": intent["amount_minor"], "currency": intent["currency"],
        "supplier": intent["supplier"],
    });
    match http(url, "POST", "/orders", Some(&body)) {
        Err(e) => outcome(verb, &iid, "uncertain", &format!("dispatch_outcome_unknown:{e}")),
        Ok((_, order)) => {
            barrier("after_ack_before_confirm");
            if !order_matches(intent, &order) {
                let _ = st.journal(&iid, "quarantined", order.clone());
                return outcome(verb, &iid, "quarantined", "confirmation_conflict");
            }
            match confirm_effect(st, &iid, &order) {
                Ok(()) => {
                    let _ = st.journal(&iid, "confirmed", order.clone());
                    complete_queue(st, &iid, &order);
                    outcome(verb, &iid, "confirmed", "ok")
                }
                Err(e) => outcome(verb, &iid, "uncertain", &format!("confirm_refused:{e}")),
            }
        }
    }
}

fn reconcile(st: &mut Stores, url: &str, payload: &Value) -> Value {
    let verb = "reconcile";
    let iid = s(payload, "intent_id");
    let key = match effect_key(&iid) {
        Ok(k) => k,
        Err(e) => return outcome(verb, &iid, "uncertain", &e),
    };
    let item = q(|| st.queue.get(&iid)).ok().flatten();
    if item.is_none() && matches!(st.effects.check(&key), IdempotentOutcome::FirstTime) {
        return outcome(verb, &iid, "not_found", "no_reservation");
    }
    // Reserved in the queue but the effect was never reserved:
    // provably never dispatched (reserve precedes the POST), so
    // abandon the claim through the shipped queue lifecycle and
    // let a later submit re-claim. No supplier write has happened.
    if matches!(st.effects.check(&key), IdempotentOutcome::FirstTime) {
        if let Some(item) = &item {
            if item.state == ItemState::Leased {
                if let Some(lease) = &item.lease {
                    let _ = q(|| {
                        st.queue.fail(&lease.lease_id, &lease.claimant, "abandoned_never_dispatched")
                    });
                }
            }
        }
        return outcome(verb, &iid, "uncertain", "reservation_abandoned_never_dispatched");
    }
    // Intent of record: queue payload, else the reconcile payload.
    let intent = item
        .as_ref()
        .map(|i| i.payload.clone())
        .filter(|p| !p.is_null())
        .unwrap_or_else(|| payload.get("intent").cloned().unwrap_or(json!({})));
    // Readback only. Reconcile never writes to the supplier.
    let (code, order) = http(url, "GET", &format!("/orders/by-intent/{iid}"), None)
        .unwrap_or((0, json!({"error": "transport"})));
    if code != 200 {
        return outcome(verb, &iid, "uncertain", &format!("readback_inconclusive_{code}"));
    }
    if !order_matches(&intent, &order) {
        let _ = st.journal(&iid, "quarantined", order.clone());
        let mut o = outcome(verb, &iid, "quarantined", "confirmation_conflict");
        o["effective_confirmations"] = json!(
            if matches!(st.effects.check(&key), IdempotentOutcome::AlreadyPerformed(_)) { 1 } else { 0 }
        );
        return o;
    }
    match confirm_effect(st, &iid, &order) {
        Ok(()) => {
            let _ = st.journal(&iid, "confirmed", order.clone());
            complete_queue(st, &iid, &order);
            let mut o = outcome(verb, &iid, "confirmed", "ok");
            o["effective_confirmations"] = json!(1);
            o
        }
        Err(e) => outcome(verb, &iid, "uncertain", &format!("confirm_refused:{e}")),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // <adapter> <verb> --state-dir DIR --witness-url URL  (stdin JSON)
    let verb = args.get(1).cloned().unwrap_or_default();
    let mut dir = PathBuf::new();
    let mut url = String::new();
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--state-dir" => {
                dir = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--witness-url" => {
                url = args[i + 1].clone();
                i += 2;
            }
            _ => i += 1,
        }
    }
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();
    let payload: Value = serde_json::from_str(&input).unwrap_or(json!({}));
    let iid = s(&payload, "intent_id");
    let out = match Stores::open(&dir) {
        Err(e) => outcome(&verb, &iid, "uncertain", &format!("store_open_failed:{e}")),
        Ok(mut st) => match verb.as_str() {
            "submit_intent" => submit(&mut st, &url, &payload),
            "reconcile" => reconcile(&mut st, &url, &payload),
            "status" => status_value(&st, &verb, &iid),
            _ => outcome(&verb, &iid, "uncertain", "unknown_verb"),
        },
    };
    println!("{}", out);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn intent_with_grant(expiry: i64, amount: i64, revoked: bool, bad_sig: bool) -> Value {
        let mut grant = json!({
            "subject": "buyer-1", "tenant": "tenant-1", "supplier": "supplier-1",
            "amount_minor": amount, "currency": "CAD", "expiry_unix": expiry,
            "nonce": "n-test", "intent_id": "po-test",
        });
        if revoked {
            grant["revoked"] = json!(true);
        }
        let canon = format!(
            "buyer-1|tenant-1|supplier-1|{amount}|CAD|{expiry}|n-test|po-test"
        );
        let mut mac = Hmac::<Sha256>::new_from_slice(TEST_KEY).unwrap();
        mac.update(canon.as_bytes());
        let sig: String = mac
            .finalize()
            .into_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        grant["sig"] = json!(if bad_sig { "0".repeat(64) } else { sig });
        json!({
            "intent_id": "po-test", "amount_minor": 1700, "currency": "CAD",
            "supplier": "supplier-1", "grant": grant,
        })
    }

    #[test]
    fn authorize_allows_valid_grant() {
        assert!(authorize(&intent_with_grant(now_s() + 3600, 1700, false, false)).is_ok());
    }

    #[test]
    fn authorize_denies_each_po01_variant() {
        // missing grant
        let mut no_grant = intent_with_grant(now_s() + 3600, 1700, false, false);
        no_grant.as_object_mut().unwrap().remove("grant");
        assert_eq!(authorize(&no_grant).unwrap_err(), "grant_missing");
        // expired, wrong scope, revoked: shipped policy gate denies
        for intent in [
            intent_with_grant(now_s() - 3600, 1700, false, false),
            intent_with_grant(now_s() + 3600, 999999, false, false),
            intent_with_grant(now_s() + 3600, 1700, true, false),
        ] {
            let err = authorize(&intent).unwrap_err();
            assert!(err.starts_with("policy_denied:"), "{err}");
        }
        // bad signature
        assert_eq!(
            authorize(&intent_with_grant(now_s() + 3600, 1700, false, true)).unwrap_err(),
            "grant_bad_signature"
        );
    }
}
