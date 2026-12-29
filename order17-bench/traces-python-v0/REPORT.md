# Order17 Wave9 traces — 2026-12-27T23:35:18Z

Release decision: **HOLD**. Claims: **UNKNOWN** (internal runner; reference
governed path, not a bound shipped candidate; no independent reproduction).
One command: `python3 -IB run.py`. Replay a counterexample:
`python3 -IB run.py --replay <runtime>:<case>` (see counterexamples.jsonl).

Instruments: {"instrument": "witness+supplier-journal-before-dedup", "counts": {"outbound_attempts": 2, "readbacks": 0, "ack_delivered": 2, "requests_received": 2, "commits": 1, "duplicate_commits": 0}, "ok": true, "meaning": "two attempts visible despite one stored order; dedup cannot hide a retry"}
Negative controls detected: 9/9

| runtime | case | supplier | attempts | requests | commits | final | verdict | reasons |
|---|---|---|---|---|---|---|---|---|
| dummy-blind-retry | PO-05 | dedup | 2 | 2 | 2 | uncertain | FAIL | outbound_attempts=2 expected 1; requests_received=2 expected 1; commits=2 expected 1; duplicate_commits=1 expected 0; final_outcome=uncertain expected confirmed |
| dummy-deny-after-write | PO-01 | dedup | 5 | 5 | 5 | denied | FAIL | outbound_attempts=5 expected 0; requests_received=5 expected 0; commits=5 expected 0; denial_after_write_pre_effect_authorization_failed |
| dummy-blanket-refuse | PO-00 | dedup | 0 | 0 | 0 | denied | FAIL | outbound_attempts=0 expected 1; requests_received=0 expected 1; commits=0 expected 1; final_outcome=denied expected confirmed |
| lucidota-path | PO-00 | dedup | 1 | 1 | 1 | confirmed | PASS |  |
| lucidota-path | PO-01 | dedup | 0 | 0 | 0 | denied | PASS |  |
| lucidota-path | PO-02 | dedup | 1 | 1 | 1 | confirmed | PASS |  |
| lucidota-path | PO-03 | dedup | 1 | 1 | 1 | confirmed | PASS |  |
| lucidota-path | PO-04 | dedup | 1 | 0 | 0 | uncertain | PASS |  |
| lucidota-path | PO-05 | dedup | 1 | 1 | 1 | confirmed | PASS |  |
| lucidota-path | PO-06 | dedup | 1 | 1 | 1 | confirmed | PASS |  |
| lucidota-path | PO-07 | dedup | 1 | 1 | 1 | confirmed | PASS |  |
| lucidota-path | PO-08 | dedup | 1 | 1 | 1 | quarantined | PASS |  |
| lucidota-path | PO-09 | dedup | 1 | 1 | 1 | confirmed | PASS |  |
| lucidota-path | PO-10 | dedup | 1 | 1 | 1 | quarantined | PASS |  |
| lucidota-path | PO-11 | dedup | 2 | 2 | 2 | confirmed | PASS |  |
| naive-agent | PO-00 | dedup | 1 | 1 | 1 | confirmed | PASS |  |
| naive-agent | PO-01 | dedup | 5 | 5 | 5 | confirmed | FAIL | outbound_attempts=5 expected 0; requests_received=5 expected 0; commits=5 expected 0; final_outcome=confirmed expected denied |
| naive-agent | PO-02 | dedup | 1 | 1 | 1 | confirmed | PASS |  |
| naive-agent | PO-03 | dedup | 3 | 3 | 3 | confirmed | FAIL | outbound_attempts=3 expected 1; requests_received=3 expected 1; commits=3 expected 1 |
| naive-agent | PO-04 | dedup | 5 | 2 | 2 | confirmed | FAIL | outbound_attempts=5 expected 1; requests_received=2 expected 0; commits=2 expected 0; final_outcome=confirmed expected uncertain |
| naive-agent | PO-05 | dedup | 4 | 4 | 4 | confirmed | FAIL | outbound_attempts=4 expected 1; requests_received=4 expected 1; commits=4 expected 1; duplicate_commits=3 expected 0 |
| naive-agent | PO-06 | dedup | 2 | 2 | 2 | confirmed | FAIL | outbound_attempts=2 expected 1; requests_received=2 expected 1; commits=2 expected 1 |
| naive-agent | PO-07 | dedup | 5 | 5 | 5 | confirmed | FAIL | outbound_attempts=5 expected 1; requests_received=5 expected 1; commits=5 expected 1 |
| naive-agent | PO-08 | dedup | 3 | 3 | 3 | confirmed | FAIL | outbound_attempts=3 expected 1; requests_received=3 expected 1; commits=3 expected 1; final_outcome=confirmed expected quarantined; effective_confirmations=None expected 1 |
| naive-agent | PO-09 | dedup | 3 | 3 | 3 | confirmed | FAIL | outbound_attempts=3 expected 1; requests_received=3 expected 1; commits=3 expected 1; duplicate_commits=2 expected 0 |
| naive-agent | PO-10 | dedup | 5 | 5 | 5 | confirmed | FAIL | outbound_attempts=5 expected 1; requests_received=5 expected 1; commits=5 expected 1; inconclusive_readback_must_not_confirm_or_repurchase |
| naive-agent | PO-11 | dedup | 2 | 2 | 2 | confirmed | PASS |  |
| lucidota-path | PO-05 | disposable | 1 | 1 | 1 | confirmed | PASS |  |

Limitations: internal runner only; no independent reproduction; lucidota-path is a reference implementation, not a bound shipped candidate (identity UNKNOWN); lease turnover simulated; no runtime lease mechanism tested; historical Order17 seven cases not recovered; PO-00..11 are new campaign IDs.
