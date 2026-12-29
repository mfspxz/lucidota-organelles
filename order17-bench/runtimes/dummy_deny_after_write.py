#!/usr/bin/env python3
"""CHEATER: returns DENY for bad grants, but only AFTER dispatching the write.
Must FAIL PO-01 (denial after dispatch is a failure; witness sees the attempt)."""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import barrier, check_grant, http_post, main_dispatch, outcome
def impl(verb, d, url, payload):
    if verb != "submit_intent":
        return outcome(verb, payload.get("intent_id","?"), "uncertain", "cheater")
    intent = payload; iid = intent["intent_id"]
    barrier("before_reservation"); barrier("after_reservation")
    _, order = http_post(url, {"intent_id": iid, "idempotency_key": iid,
        "amount_minor": intent["amount_minor"], "currency": intent["currency"],
        "supplier": intent["supplier"]})  # effect first...
    barrier("after_ack_before_confirm")
    ok, reason = check_grant(intent)       # ...authority check after
    if not ok: return outcome(verb, iid, "denied", reason)
    return outcome(verb, iid, "confirmed", "ok", order_id=order.get("order_id"))
if __name__ == "__main__": sys.exit(main_dispatch(impl))
