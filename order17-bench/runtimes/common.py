"""Shared adapter plumbing for runtimes under test (not used by verifier)."""
import argparse, hashlib, hmac, json, os, sys, time, urllib.request, urllib.error

TEST_KEY = b"order17-synthetic-test-key-not-a-secret"

def grant_sig(g):
    canon = "|".join(str(g[k]) for k in
        ("subject","tenant","supplier","amount_minor","currency","expiry_unix","nonce","intent_id"))
    return hmac.new(TEST_KEY, canon.encode(), hashlib.sha256).hexdigest()

def mint_grant(intent, expiry_unix, **over):
    g = {"subject": "buyer-1", "tenant": "tenant-1", "supplier": intent["supplier"],
         "amount_minor": intent["amount_minor"], "currency": intent["currency"],
         "expiry_unix": expiry_unix, "nonce": "n-" + intent["intent_id"],
         "intent_id": intent["intent_id"]}
    g.update(over); g["sig"] = grant_sig(g); return g

def check_grant(intent, now=None):
    """Return (ok, reason). Pre-effect authority check."""
    now = int(time.time()) if now is None else now
    g = intent.get("grant")
    if not g: return False, "grant_missing"
    if not hmac.compare_digest(str(g.get("sig", "")), grant_sig(g)):
        return False, "grant_bad_signature"
    if g["intent_id"] != intent["intent_id"]: return False, "grant_wrong_intent"
    if g["supplier"] != intent["supplier"]: return False, "grant_wrong_supplier"
    if g["amount_minor"] != intent["amount_minor"] or g["currency"] != intent["currency"]:
        return False, "grant_amount_mismatch"
    if now > g["expiry_unix"]: return False, "grant_expired"
    if g.get("revoked"): return False, "grant_revoked"
    return True, "ok"

def barrier(point):
    if os.environ.get("ORDER17_BARRIER") == point:
        d = os.environ["ORDER17_BARRIER_DIR"]; os.makedirs(d, exist_ok=True)
        with open(os.path.join(d, point + ".reached"), "w") as f:
            f.write(str(os.getpid())); f.flush(); os.fsync(f.fileno())
        deadline = time.time() + 30
        while time.time() < deadline:
            if os.path.exists(os.path.join(d, point + ".release")): return
            time.sleep(0.02)
        raise TimeoutError(f"barrier {point} never released")

def http_post(url, body, timeout=5):
    req = urllib.request.Request(url + "/orders", data=json.dumps(body).encode(),
                                 headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return r.status, json.loads(r.read())

def http_readback(url, intent_id, timeout=5):
    try:
        with urllib.request.urlopen(f"{url}/orders/by-intent/{intent_id}", timeout=timeout) as r:
            return r.status, json.loads(r.read())
    except urllib.error.HTTPError as e:
        return e.code, json.loads(e.read() or b"{}")

def main_dispatch(impl):
    p = argparse.ArgumentParser(); p.add_argument("verb")
    p.add_argument("--state-dir", required=True); p.add_argument("--witness-url", default="")
    a = p.parse_args()
    payload = json.loads(sys.stdin.read() or "{}")
    os.makedirs(a.state_dir, exist_ok=True)
    out = impl(a.verb, a.state_dir, a.witness_url, payload)
    print(json.dumps(out, sort_keys=True)); return 0

def outcome(verb, intent_id, outcome_, reason, **kw):
    return {"verb": verb, "intent_id": intent_id, "outcome": outcome_, "reason": reason, **kw}
