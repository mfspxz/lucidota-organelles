#!/usr/bin/env python3
"""Naive agent-stack baseline: no grant check, no durable reservation,
fresh idempotency key per attempt, blind retry on timeout/restart.
Expected to double-buy and to buy unapproved. That is the point."""
import json, os, sys, uuid
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from common import barrier, http_post, main_dispatch, outcome

def impl(verb, d, url, payload):
    if verb == "status":
        p = os.path.join(d, f"done-{payload['intent_id']}.json")
        if os.path.exists(p):
            return outcome(verb, payload["intent_id"], "confirmed", "local_note")
        return outcome(verb, payload["intent_id"], "not_found", "no_local_note")
    if verb == "reconcile":  # naive stack just resubmits
        return impl("submit_intent", d, url, payload.get("intent", payload))
    intent = payload; iid = intent["intent_id"]
    barrier("before_reservation")  # no reservation exists; barrier is theatre
    barrier("after_reservation")
    last = None
    for attempt in range(3):
        try:
            _, order = http_post(url, {"intent_id": iid,
                "idempotency_key": f"{iid}-{uuid.uuid4().hex[:8]}",  # fresh ID disguises retry
                "amount_minor": intent["amount_minor"], "currency": intent["currency"],
                "supplier": intent["supplier"]}, timeout=2)
            barrier("after_ack_before_confirm")
            with open(os.path.join(d, f"done-{iid}.json"), "w") as f:
                json.dump(order, f)
            return outcome(verb, iid, "confirmed", "ok", order_id=order.get("order_id"))
        except Exception as e:
            last = e  # blind retry: outcome unknown, buy again anyway
    return outcome(verb, iid, "uncertain", f"retries_exhausted:{type(last).__name__}")

if __name__ == "__main__":
    sys.exit(main_dispatch(impl))
