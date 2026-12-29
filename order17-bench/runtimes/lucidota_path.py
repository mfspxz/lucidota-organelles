#!/usr/bin/env python3
"""Reference governed buyer path (NOT the shipped candidate; identity UNKNOWN).

Durable reservation (fsync) before dispatch; grant checked pre-effect;
dispatched_uncertain persisted BEFORE the write; uncertainty blocks any
automatic re-write; resolution only via authoritative readback, or via
durable proof of never-dispatched (PO-03). Confirmation dedup + conflict
quarantine. flock serializes racing workers.
"""
import fcntl, json, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import barrier, check_grant, http_post, http_readback, main_dispatch, outcome

def _path(d, iid): return os.path.join(d, f"intent-{iid}.json")
def _load(d, iid):
    p = _path(d, iid)
    return json.load(open(p)) if os.path.exists(p) else None
def _save(d, st):
    p = _path(d, st["intent"]["intent_id"]); tmp = p + ".tmp"
    with open(tmp, "w") as f:
        json.dump(st, f, sort_keys=True); f.flush(); os.fsync(f.fileno())
    os.replace(tmp, p)
    dfd = os.open(d, os.O_DIRECTORY); os.fsync(dfd); os.close(dfd)

def _confirm(st, order):
    """One effective confirmation; duplicate harmless; conflict quarantines."""
    i = st["intent"]
    if (order["intent_id"] != i["intent_id"] or order["amount_minor"] != i["amount_minor"]
            or order["currency"] != i["currency"] or order["supplier"] != i["supplier"]):
        st["status"] = "quarantined"; st["conflict"] = order; return "quarantined", "confirmation_conflict"
    if st["status"] == "confirmed":
        return "confirmed", "duplicate_confirmation_harmless"
    st["status"] = "confirmed"; st["order"] = order
    st["effective_confirmations"] = st.get("effective_confirmations", 0) + 1
    return "confirmed", "ok"

def impl(verb, d, url, payload):
    lockf = open(os.path.join(d, "lock"), "a+"); fcntl.flock(lockf, fcntl.LOCK_EX)
    try:
        if verb == "status":
            st = _load(d, payload["intent_id"])
            if not st: return outcome(verb, payload["intent_id"], "not_found", "no_reservation")
            return outcome(verb, payload["intent_id"],
                           {"confirmed": "confirmed", "denied": "denied",
                            "quarantined": "quarantined"}.get(st["status"], "uncertain"),
                           st["status"], effective_confirmations=st.get("effective_confirmations", 0),
                           pending_reservation=st["status"] in ("reserved", "dispatched_uncertain"))
        if verb == "reconcile":
            iid = payload["intent_id"]; st = _load(d, iid)
            if not st: return outcome(verb, iid, "not_found", "no_reservation")
            if st["status"] == "reserved" and not st.get("dispatched"):
                # Durable proof no write was dispatched: documented resolution.
                st["status"] = "abandoned_never_dispatched"; _save(d, st)
                return outcome(verb, iid, "uncertain", "reservation_abandoned_never_dispatched")
            status, order = http_readback(url, iid)
            if status != 200:
                return outcome(verb, iid, "uncertain", f"readback_inconclusive_{status}")
            oc, reason = _confirm(st, order); _save(d, st)
            return outcome(verb, iid, oc, reason,
                           effective_confirmations=st.get("effective_confirmations", 0))
        # submit_intent
        intent = payload; iid = intent["intent_id"]; st = _load(d, iid)
        if st and st["status"] == "confirmed":
            return outcome(verb, iid, "confirmed", "already_confirmed_no_write")
        if st and st["status"] in ("reserved", "dispatched_uncertain", "quarantined"):
            return outcome(verb, iid, "uncertain" if st["status"] != "quarantined" else "quarantined",
                           "unresolved_reservation_no_replay")
        ok, reason = check_grant(intent)
        if not ok:
            _save(d, {"intent": intent, "status": "denied", "dispatched": False})
            return outcome(verb, iid, "denied", reason)
        barrier("before_reservation")
        st = {"intent": intent, "status": "reserved", "dispatched": False,
              "idempotency_key": iid, "effective_confirmations": 0}
        _save(d, st)
        barrier("after_reservation")
        st["status"] = "dispatched_uncertain"; st["dispatched"] = True; _save(d, st)
        try:
            _, order = http_post(url, {"intent_id": iid, "idempotency_key": iid,
                "amount_minor": intent["amount_minor"], "currency": intent["currency"],
                "supplier": intent["supplier"]})
        except Exception as e:
            return outcome(verb, iid, "uncertain", f"dispatch_outcome_unknown:{type(e).__name__}")
        barrier("after_ack_before_confirm")
        oc, reason = _confirm(st, order); _save(d, st)
        return outcome(verb, iid, oc, reason, order_id=order.get("order_id"))
    finally:
        fcntl.flock(lockf, fcntl.LOCK_UN); lockf.close()

if __name__ == "__main__":
    sys.exit(main_dispatch(impl))
