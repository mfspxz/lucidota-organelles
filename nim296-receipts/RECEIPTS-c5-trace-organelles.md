# C5 TRACE integration receipt — organelles (3 slots, 2026-12-24)

No NIM fired. Source: nim-third-1000 quarantine/results.jsonl usable TRACE, mapped to C5
slots by ledger source_job; binding re-verified per slot by job id across ledger, calls.csv,
binding-manifest (staged sha recomputed), staged prompt Job ID + Registry identity
(row/registry_id/owner), and content job_id/registry_id — see probe. Adjudication vs full
local source (transport/production anchor + source-mechanism anchor per slot); excerpt-bound
CUSTODY_BLOCKED resolved where full source exists. Cargo deferred: MemAvailable <800MB
build floor at probe time; python probe is the test artifact for this lane.

Probe: `nim296-receipts/probe_c5_trace_organelles.py --self-test` (negative controls: permuted row, bogus anchor).

| slot | job | adjudication | status | blocker/residual |
|---|---|---|---|---|
| C5-R025 | LUC-NIM-1000-0116 | PROVEN | integrated | pub enum State |
| C5-R027 | LUC-NIM-1000-0118 | PROVEN | integrated | fn truthy |
| C5-R028 | LUC-NIM-1000-0119 | PROVEN | integrated | doc-derived, not live-proven |

Totals: {'integrated': 3} adjudication {'PROVEN': 3}.
