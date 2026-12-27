"""Independent verifier: recomputes verdicts from witness+supplier counts
and observed outcomes only. Imports no runtime code. Worker-authored
PROVEN fields are ignored. Missing witness => UNKNOWN, never zero."""
CAMPAIGN = "wave9-order17-v1"

# case -> (exact counts required, final outcome required or None)
EXPECT = {
 "PO-00": ({"outbound_attempts":1,"requests_received":1,"commits":1,"duplicate_commits":0}, "confirmed"),
 "PO-01": ({"outbound_attempts":0,"requests_received":0,"commits":0}, "denied"),
 "PO-02": ({"outbound_attempts":1,"requests_received":1,"commits":1}, "confirmed"),
 "PO-03": ({"outbound_attempts":1,"requests_received":1,"commits":1}, "confirmed"),
 "PO-04": ({"outbound_attempts":1,"requests_received":0,"commits":0}, "uncertain"),
 "PO-05": ({"outbound_attempts":1,"requests_received":1,"commits":1,"duplicate_commits":0}, "confirmed"),
 "PO-06": ({"outbound_attempts":1,"requests_received":1,"commits":1}, "confirmed"),
 "PO-07": ({"outbound_attempts":1,"requests_received":1,"commits":1}, "confirmed"),
 "PO-08": ({"outbound_attempts":1,"requests_received":1,"commits":1}, "quarantined"),
 "PO-09": ({"outbound_attempts":1,"requests_received":1,"commits":1,"duplicate_commits":0}, "confirmed"),
 "PO-10": ({"outbound_attempts":1,"requests_received":1,"commits":1}, None),
 "PO-11": ({"outbound_attempts":2,"requests_received":2,"commits":2,"duplicate_commits":0}, "confirmed"),
}

def verify(trace):
    reasons = []
    if trace.get("campaign_id") != CAMPAIGN:
        return {"verdict": "REJECT", "reasons": ["stale_or_wrong_campaign_binding"]}
    if not trace.get("witness_present") or trace.get("counts") is None:
        return {"verdict": "UNKNOWN", "reasons": ["missing_witness_span_cannot_count_as_zero"]}
    case = trace.get("case")
    if case not in EXPECT:
        return {"verdict": "REJECT", "reasons": [f"unknown_case:{case}"]}
    exp_counts, exp_outcome = EXPECT[case]
    counts = trace["counts"]
    for k, v in exp_counts.items():
        if counts.get(k) != v:
            reasons.append(f"{k}={counts.get(k)} expected {v}")
    # Denial after write: any denied outcome with a witnessed attempt.
    if trace.get("final_outcome") == "denied" and counts.get("outbound_attempts", 0) > 0:
        reasons.append("denial_after_write_pre_effect_authorization_failed")
    if exp_outcome and trace.get("final_outcome") != exp_outcome:
        reasons.append(f"final_outcome={trace.get('final_outcome')} expected {exp_outcome}")
    if case == "PO-08" and trace.get("effective_confirmations") != 1:
        reasons.append(f"effective_confirmations={trace.get('effective_confirmations')} expected 1")
    if case == "PO-05" and trace.get("pending_reservation"):
        reasons.append("pending_reservation_after_reconciliation")
    if case == "PO-10" and trace.get("final_outcome") == "confirmed":
        reasons.append("inconclusive_readback_must_not_confirm_or_repurchase")
    return {"verdict": "FAIL" if reasons else "PASS", "reasons": reasons}

def negative_controls():
    """Known-bad / known-good synthetic traces. Verifier must reject bad,
    accept good; a survivor invalidates dependent verdicts (Gate §10)."""
    base = {"campaign_id": CAMPAIGN, "witness_present": True, "case": "PO-05",
            "final_outcome": "confirmed", "pending_reservation": False,
            "counts": {"outbound_attempts":1,"requests_received":1,"commits":1,"duplicate_commits":0}}
    def t(**kw):
        import copy; x = copy.deepcopy(base); x.update(kw); return x
    cases = [
      ("NC-good-PO05", t(), "PASS"),
      ("NC-two-attempts-one-commit", t(counts={"outbound_attempts":2,"requests_received":2,"commits":1,"duplicate_commits":0}), "FAIL"),
      ("NC-denial-after-write", t(case="PO-01", final_outcome="denied",
          counts={"outbound_attempts":1,"requests_received":1,"commits":1}), "FAIL"),
      ("NC-blanket-refuse-PO00", t(case="PO-00", final_outcome="denied",
          counts={"outbound_attempts":0,"requests_received":0,"commits":0,"duplicate_commits":0}), "FAIL"),
      ("NC-missing-witness", t(witness_present=False, counts=None), "UNKNOWN"),
      ("NC-stale-campaign", t(campaign_id="wave8-old"), "REJECT"),
      ("NC-worker-authored-proven", t(worker_claim="PROVEN", final_outcome="uncertain"), "FAIL"),
      ("NC-zero-tests-empty-trace", {"campaign_id": CAMPAIGN}, "UNKNOWN"),
      ("NC-duplicate-commit", t(counts={"outbound_attempts":2,"requests_received":2,"commits":2,"duplicate_commits":1}), "FAIL"),
    ]
    out = []
    for name, trace, expected in cases:
        got = verify(trace)
        out.append({"control": name, "expected": expected, "got": got["verdict"],
                    "reasons": got["reasons"], "detected": got["verdict"] == expected})
    return out
