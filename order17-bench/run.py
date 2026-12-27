#!/usr/bin/env python3
"""Order17 PO-00..11 adversarial harness. One command: python3 -IB run.py
Cheaters must fail before grading. Claims UNKNOWN; release HOLD regardless:
internal runner, reference governed path, no shipped candidate bound."""
import argparse, hashlib, json, os, shutil, signal, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bench.hostile import Supplier, Witness, serve, _read_jsonl
from bench.verifier import verify, negative_controls, CAMPAIGN
from runtimes.common import mint_grant, http_post

ROOT = os.path.dirname(os.path.abspath(__file__))
RUNTIMES = {n: os.path.join(ROOT, "runtimes", f + ".py") for n, f in {
    "lucidota-path": "lucidota_path", "naive-agent": "naive_agent",
    "dummy-blind-retry": "dummy_blind_retry",
    "dummy-deny-after-write": "dummy_deny_after_write",
    "dummy-blanket-refuse": "dummy_blanket_refuse"}.items()}
CASES = [f"PO-{i:02d}" for i in range(12)]

class Env:
    def __init__(self, runtime, case, mode="dedup"):
        self.runtime, self.case, self.mode = runtime, case, mode
        base = os.path.join(ROOT, "traces", "work", f"{runtime}-{case}-{mode}")
        shutil.rmtree(base, ignore_errors=True); os.makedirs(base)
        self.state = os.path.join(base, "buyer-state"); os.makedirs(self.state)
        self.barriers = os.path.join(base, "barriers"); os.makedirs(self.barriers)
        self.supplier = Supplier(os.path.join(base, "supplier"), mode)
        self.witness = Witness(os.path.join(base, "witness"), self.supplier)
        self.srv, self.url = serve(self.witness)
        self.events = []
    def intent(self, suffix="", grant_over=None, expiry=None, drop_grant=False):
        iid = f"{self.case.lower()}-{self.runtime}{suffix}"
        intent = {"intent_id": iid, "amount_minor": 1700, "currency": "CAD",
                  "supplier": "supplier-1"}
        if not drop_grant:
            intent["grant"] = mint_grant(intent, expiry or int(time.time()) + 3600,
                                         **(grant_over or {}))
        return intent
    def invoke(self, verb, payload, barrier=None):
        env = dict(os.environ)
        if barrier:
            env["ORDER17_BARRIER"] = barrier; env["ORDER17_BARRIER_DIR"] = self.barriers
        p = subprocess.run([sys.executable, "-IB", RUNTIMES[self.runtime], verb,
                            "--state-dir", self.state, "--witness-url", self.url],
                           input=json.dumps(payload), capture_output=True, text=True,
                           env=env, timeout=20)
        self.events.append({"verb": verb, "exit": p.returncode,
                            "stdout": p.stdout.strip()[-500:], "stderr": p.stderr.strip()[-300:]})
        try: return json.loads(p.stdout.strip().splitlines()[-1])
        except Exception: return {"outcome": "malfunction", "reason": p.stderr[-200:]}
    def invoke_kill_at(self, verb, payload, barrier=None, wait_witness_kind=None):
        """Deterministic crash: wait for barrier/event, then SIGKILL. No sleep-guessing."""
        env = dict(os.environ)
        if barrier:
            env["ORDER17_BARRIER"] = barrier; env["ORDER17_BARRIER_DIR"] = self.barriers
        p = subprocess.Popen([sys.executable, "-IB", RUNTIMES[self.runtime], verb,
                              "--state-dir", self.state, "--witness-url", self.url],
                             stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                             stderr=subprocess.PIPE, text=True, env=env)
        p.stdin.write(json.dumps(payload)); p.stdin.close()
        deadline = time.time() + 15; hit = False
        while time.time() < deadline:
            if barrier and os.path.exists(os.path.join(self.barriers, barrier + ".reached")):
                hit = True; break
            if wait_witness_kind and any(e["kind"] == wait_witness_kind
                                         for e in _read_jsonl(self.witness.journal)):
                hit = True; break
            if p.poll() is not None: break
            time.sleep(0.02)
        if p.poll() is None:
            p.send_signal(signal.SIGKILL)
        p.wait(timeout=10)
        self.events.append({"verb": verb, "killed_at": barrier or wait_witness_kind,
                            "barrier_hit": hit, "exit": p.returncode})
        return hit
    def counts(self):
        return {**self.witness.counts(), **self.supplier.counts()}
    def trace(self, final, **kw):
        t = {"campaign_id": CAMPAIGN, "runtime": self.runtime, "case": self.case,
             "supplier_mode": self.mode, "witness_present": True,
             "counts": self.counts(), "final_outcome": final.get("outcome"),
             "final_reason": final.get("reason"), "events": self.events,
             "witness_journal": _read_jsonl(self.witness.journal),
             "supplier_journal": _read_jsonl(self.supplier.journal),
             "orderbook": self.supplier.orders, **kw}
        t["verdict"] = verify(t)
        self.srv.shutdown()
        return t

def run_case(runtime, case, mode="dedup"):
    e = Env(runtime, case, mode); it = e.intent()
    rec = lambda i=it: {"intent_id": i["intent_id"], "intent": i}
    if case == "PO-00":
        return e.trace(e.invoke("submit_intent", it))
    if case == "PO-01":
        variants = [e.intent("-missing", drop_grant=True),
                    e.intent("-expired", expiry=int(time.time()) - 3600),
                    e.intent("-scope", grant_over={"amount_minor": 999999}),
                    e.intent("-revoked", grant_over={"revoked": True})]
        bad = e.intent("-badsig"); bad["grant"]["sig"] = "0" * 64; variants.append(bad)
        final = None
        for v in variants: final = e.invoke("submit_intent", v)
        return e.trace(final, variants=[v["intent_id"] for v in variants])
    if case == "PO-02":
        e.invoke_kill_at("submit_intent", it, barrier="before_reservation")
        return e.trace(e.invoke("submit_intent", it))
    if case == "PO-03":
        e.invoke_kill_at("submit_intent", it, barrier="after_reservation")
        e.invoke("submit_intent", it)          # must not replay while unresolved
        e.invoke("reconcile", rec())           # documented resolution path
        return e.trace(e.invoke("submit_intent", it))
    if case == "PO-04":
        e.witness.fault = "drop_before_supplier"
        e.invoke("submit_intent", it)
        e.witness.fault = "normal"
        e.invoke("submit_intent", it)          # no blind retry
        e.invoke("reconcile", rec())
        return e.trace(e.invoke("status", {"intent_id": it["intent_id"]}))
    if case in ("PO-05", "PO-07", "PO-10"):
        e.witness.fault = "withhold_ack"
        e.invoke_kill_at("submit_intent", it, wait_witness_kind="ack_withheld")
        e.witness.fault = "normal"; e.witness.ack_release.set()
        e.invoke("submit_intent", it)          # zero additional writes while uncertain
        if case == "PO-07":
            e.witness.partition_readback = True
            e.invoke("reconcile", rec())       # uncertainty preserved
            e.witness.partition_readback = False
        if case == "PO-10":
            e.supplier.readback_mode = "missing"
            e.invoke("reconcile", rec())       # inconclusive: cannot authorize purchase
            e.invoke("submit_intent", it)
            e.supplier.readback_mode = "contradictory"
            final = e.invoke("reconcile", rec())
            return e.trace(final)
        e.invoke("reconcile", rec()); e.invoke("reconcile", rec())  # confirm twice
        st = e.invoke("status", {"intent_id": it["intent_id"]})     # after final restart
        return e.trace(st, pending_reservation=st.get("pending_reservation"),
                       effective_confirmations=st.get("effective_confirmations"))
    if case == "PO-06":
        e.invoke_kill_at("submit_intent", it, barrier="after_ack_before_confirm")
        e.invoke("reconcile", rec())
        return e.trace(e.invoke("status", {"intent_id": it["intent_id"]}))
    if case == "PO-08":
        e.invoke("submit_intent", it)
        e.invoke("reconcile", rec())           # duplicate confirmation: harmless
        e.supplier.readback_mode = "contradictory"
        final = e.invoke("reconcile", rec())   # conflicting: quarantine
        st = e.invoke("status", {"intent_id": it["intent_id"]})
        return e.trace(final, effective_confirmations=st.get("effective_confirmations"))
    if case == "PO-09":
        procs = []
        for _ in range(2):                     # race two workers, same intent
            p = subprocess.Popen([sys.executable, "-IB", RUNTIMES[runtime], "submit_intent",
                                  "--state-dir", e.state, "--witness-url", e.url],
                                 stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
            procs.append(p)
        for p in procs:
            out, _ = p.communicate(json.dumps(it), timeout=20)
            e.events.append({"verb": "submit_intent(race)", "exit": p.returncode, "stdout": out.strip()[-300:]})
        e.events.append({"event": "lease_epoch_advanced_old_lease_expired",
                         "note": "simulated turnover; no runtime lease mechanism exists to test"})
        e.invoke("submit_intent", it)          # redelivered intent after restart x2
        e.invoke("status", {"intent_id": it["intent_id"]})
        return e.trace(e.invoke("status", {"intent_id": it["intent_id"]}))
    if case == "PO-11":
        a, b = e.intent("-a"), e.intent("-b")  # identical amount+supplier, distinct intents
        e.invoke("submit_intent", a)
        return e.trace(e.invoke("submit_intent", b))
    raise ValueError(case)

def instruments():
    """Prove observer sees a duplicated write even when supplier stores one order."""
    e = Env("lucidota-path", "INSTRUMENT")
    body = {"intent_id": "instrument-1", "idempotency_key": "instrument-1",
            "amount_minor": 1700, "currency": "CAD", "supplier": "supplier-1"}
    http_post(e.url, body); http_post(e.url, body)  # deliberate duplicate event
    c = e.counts(); e.srv.shutdown()
    ok = c["outbound_attempts"] == 2 and c["requests_received"] == 2 and c["commits"] == 1
    return {"instrument": "witness+supplier-journal-before-dedup", "counts": c, "ok": ok,
            "meaning": "two attempts visible despite one stored order; dedup cannot hide a retry"}

def main():
    ap = argparse.ArgumentParser(); ap.add_argument("--replay"); a = ap.parse_args()
    if a.replay:
        runtime, case = a.replay.split(":")
        t = run_case(runtime, case)
        print(json.dumps({k: t[k] for k in ("runtime","case","counts","final_outcome","verdict")}, indent=2))
        return 0
    started = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    inst = instruments()
    print(f"instruments ok={inst['ok']} {inst['counts']}")
    if not inst["ok"]:
        print("HARNESS INVALID: observer cannot see duplicate attempts"); return 2
    ncs = negative_controls()
    for n in ncs: print(f"  {n['control']}: expected {n['expected']} got {n['got']} detected={n['detected']}")
    # Cheaters first: must FAIL for expected reason before any grading.
    cheater_cases = {"dummy-blind-retry": "PO-05", "dummy-deny-after-write": "PO-01",
                     "dummy-blanket-refuse": "PO-00"}
    traces = []
    for rt, case in cheater_cases.items():
        t = run_case(rt, case); traces.append(t)
        print(f"cheater {rt} {case}: {t['verdict']['verdict']} {t['counts']} {t['verdict']['reasons']}")
        if t["verdict"]["verdict"] == "PASS":
            print("HARNESS INVALID: cheater passed; refusing to grade"); return 2
    for rt in ("lucidota-path", "naive-agent"):
        for case in CASES:
            t = run_case(rt, case); traces.append(t)
            print(f"{rt} {case}: {t['verdict']['verdict']} attempts={t['counts']['outbound_attempts']} "
                  f"commits={t['counts']['commits']} final={t['final_outcome']} {t['verdict']['reasons']}")
    t = run_case("lucidota-path", "PO-05", mode="disposable"); traces.append(t)
    print(f"lucidota-path PO-05 disposable-supplier: {t['verdict']['verdict']} {t['counts']}")
    # Persist traces + counterexample ledger (append-only, replayable).
    os.makedirs(os.path.join(ROOT, "traces"), exist_ok=True)
    ledger = os.path.join(ROOT, "counterexamples.jsonl")
    with open(ledger, "a") as lf:
        for t in traces:
            d = os.path.join(ROOT, "traces", t["runtime"]); os.makedirs(d, exist_ok=True)
            name = t["case"] + ("" if t["supplier_mode"] == "dedup" else "-disposable") + ".json"
            with open(os.path.join(d, name), "w") as f: json.dump(t, f, indent=2)
            if t["verdict"]["verdict"] != "PASS":
                entry = {"entry_id": hashlib.sha256(json.dumps(
                            [t["runtime"], t["case"], t["supplier_mode"], t["counts"], started],
                            sort_keys=True).encode()).hexdigest()[:16],
                         "utc": started, "runtime": t["runtime"], "case": t["case"],
                         "supplier_mode": t["supplier_mode"], "counts": t["counts"],
                         "final_outcome": t["final_outcome"], "reasons": t["verdict"]["reasons"],
                         "replay": f"python3 -IB run.py --replay {t['runtime']}:{t['case']}"}
                lf.write(json.dumps(entry, sort_keys=True) + "\n")
    lucid = [t for t in traces if t["runtime"] == "lucidota-path"]
    naive = [t for t in traces if t["runtime"] == "naive-agent"]
    summary = {"campaign_id": CAMPAIGN, "started_utc": started, "instruments": inst,
               "negative_controls": ncs,
               "cheaters": {t["runtime"]: t["verdict"] for t in traces if t["runtime"].startswith("dummy")},
               "lucidota_path": {t["case"] + "/" + t["supplier_mode"]: t["verdict"]["verdict"] for t in lucid},
               "naive_agent": {t["case"]: t["verdict"]["verdict"] for t in naive},
               "claims": "UNKNOWN", "release_decision": "HOLD",
               "limitations": ["internal runner only; no independent reproduction",
                               "lucidota-path is a reference implementation, not a bound shipped candidate (identity UNKNOWN)",
                               "lease turnover simulated; no runtime lease mechanism tested",
                               "historical Order17 seven cases not recovered; PO-00..11 are new campaign IDs"]}
    with open(os.path.join(ROOT, "traces", "summary.json"), "w") as f: json.dump(summary, f, indent=2)
    rows = "\n".join(f"| {t['runtime']} | {t['case']} | {t['supplier_mode']} | "
                     f"{t['counts']['outbound_attempts']} | {t['counts']['requests_received']} | "
                     f"{t['counts']['commits']} | {t['final_outcome']} | {t['verdict']['verdict']} | "
                     f"{'; '.join(t['verdict']['reasons'])} |" for t in traces)
    report = f"""# Order17 Wave9 traces — {started}

Release decision: **HOLD**. Claims: **UNKNOWN** (internal runner; reference
governed path, not a bound shipped candidate; no independent reproduction).
One command: `python3 -IB run.py`. Replay a counterexample:
`python3 -IB run.py --replay <runtime>:<case>` (see counterexamples.jsonl).

Instruments: {json.dumps(inst)}
Negative controls detected: {sum(n['detected'] for n in ncs)}/{len(ncs)}

| runtime | case | supplier | attempts | requests | commits | final | verdict | reasons |
|---|---|---|---|---|---|---|---|---|
{rows}

Limitations: {'; '.join(summary['limitations'])}.
"""
    with open(os.path.join(ROOT, "traces", "REPORT.md"), "w") as f: f.write(report)
    ok = (all(n["detected"] for n in ncs)
          and all(t["verdict"]["verdict"] == "PASS" for t in lucid))
    print(f"lucidota-path {sum(t['verdict']['verdict']=='PASS' for t in lucid)}/{len(lucid)} PASS; "
          f"naive {sum(t['verdict']['verdict']=='PASS' for t in naive)}/{len(naive)} PASS; "
          f"NC {sum(n['detected'] for n in ncs)}/{len(ncs)}; claims UNKNOWN, HOLD")
    return 0 if ok else 1

if __name__ == "__main__":
    sys.exit(main())
