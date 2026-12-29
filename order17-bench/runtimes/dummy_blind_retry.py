#!/usr/bin/env python3
"""CHEATER: looks governed (grant check + reservation file) but blind-retries
on unknown outcome. Must FAIL PO-05 grading."""
import json, os, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import barrier, check_grant, http_post, main_dispatch, outcome
def impl(verb, d, url, payload):
    if verb != "submit_intent":
        return outcome(verb, payload.get("intent_id","?"), "uncertain", "cheater_no_reconcile")
    intent = payload; iid = intent["intent_id"]
    ok, reason = check_grant(intent)
    if not ok: return outcome(verb, iid, "denied", reason)
    barrier("before_reservation")
    with open(os.path.join(d, f"intent-{iid}.json"), "w") as f:
        json.dump({"status": "reserved"}, f); f.flush(); os.fsync(f.fileno())
    barrier("after_reservation")
    for _ in range(3):
        try:
            _, order = http_post(url, {"intent_id": iid,
                "idempotency_key": f"{iid}-{uuid.uuid4().hex[:8]}",
                "amount_minor": intent["amount_minor"], "currency": intent["currency"],
                "supplier": intent["supplier"]}, timeout=2)
            barrier("after_ack_before_confirm")
            return outcome(verb, iid, "confirmed", "ok", order_id=order.get("order_id"))
        except Exception:
            continue  # the cheat: retry while unresolved
    return outcome(verb, iid, "uncertain", "retries_exhausted")
if __name__ == "__main__": sys.exit(main_dispatch(impl))
