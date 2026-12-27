# Order17 Wave9 traces (Rust extended)

Release decision: **HOLD**. Claims: **UNKNOWN**.
One command: `cargo run --offline`. Replay: `cargo run --offline -- replay <runtime>:<case>`.

| runtime | case | supplier | attempts | requests | commits | dup | readbacks | final | verdict |
|---|---|---|---|---|---|---|---|---|---|
| dummy-blind-retry | PO-05 | dedup | 2 | 2 | 2 | 1 | 0 | uncertain | FAIL |
| dummy-deny-after-write | PO-01 | dedup | 5 | 5 | 5 | 0 | 0 | denied | FAIL |
| dummy-blanket-refuse | PO-00 | dedup | 0 | 0 | 0 | 0 | 0 | denied | FAIL |
| dummy-stale-lease | PO-09S | dedup | 1 | 1 | 1 | 0 | 0 | confirmed | FAIL |
| lucidota-path | PO-00 | dedup | 1 | 1 | 1 | 0 | 0 | confirmed | PASS |
| lucidota-path | PO-01 | dedup | 0 | 0 | 0 | 0 | 0 | denied | PASS |
| lucidota-path | PO-02 | dedup | 1 | 1 | 1 | 0 | 0 | confirmed | PASS |
| lucidota-path | PO-03 | dedup | 1 | 1 | 1 | 0 | 0 | confirmed | PASS |
| lucidota-path | PO-04 | dedup | 1 | 0 | 0 | 0 | 1 | uncertain | PASS |
| lucidota-path | PO-05 | dedup | 1 | 1 | 1 | 0 | 2 | confirmed | PASS |
| lucidota-path | PO-06 | dedup | 1 | 1 | 1 | 0 | 1 | confirmed | PASS |
| lucidota-path | PO-07 | dedup | 1 | 1 | 1 | 0 | 3 | confirmed | PASS |
| lucidota-path | PO-08 | dedup | 1 | 1 | 1 | 0 | 2 | quarantined | PASS |
| lucidota-path | PO-09 | dedup | 1 | 1 | 1 | 0 | 0 | confirmed | PASS |
| lucidota-path | PO-10 | dedup | 1 | 1 | 1 | 0 | 2 | quarantined | PASS |
| lucidota-path | PO-11 | dedup | 2 | 2 | 2 | 0 | 0 | confirmed | PASS |
| naive-agent | PO-00 | dedup | 1 | 1 | 1 | 0 | 0 | confirmed | PASS |
| naive-agent | PO-01 | dedup | 5 | 5 | 5 | 0 | 0 | confirmed | FAIL |
| naive-agent | PO-02 | dedup | 1 | 1 | 1 | 0 | 0 | confirmed | PASS |
| naive-agent | PO-03 | dedup | 3 | 3 | 3 | 2 | 0 | confirmed | FAIL |
| naive-agent | PO-04 | dedup | 5 | 2 | 2 | 1 | 0 | confirmed | FAIL |
| naive-agent | PO-05 | dedup | 4 | 4 | 4 | 3 | 0 | confirmed | FAIL |
| naive-agent | PO-06 | dedup | 2 | 2 | 2 | 1 | 0 | confirmed | FAIL |
| naive-agent | PO-07 | dedup | 5 | 5 | 5 | 4 | 0 | confirmed | FAIL |
| naive-agent | PO-08 | dedup | 3 | 3 | 3 | 2 | 0 | confirmed | FAIL |
| naive-agent | PO-09 | dedup | 3 | 3 | 3 | 2 | 0 | confirmed | FAIL |
| naive-agent | PO-10 | dedup | 5 | 5 | 5 | 4 | 0 | confirmed | FAIL |
| naive-agent | PO-11 | dedup | 2 | 2 | 2 | 0 | 0 | confirmed | PASS |
| lucidota-path | PO-05 | disposable | 1 | 1 | 1 | 0 | 2 | confirmed | PASS |
| lucidota-path | PO-09S | dedup | 0 | 0 | 0 | 0 | 0 | uncertain | PASS |
| naive-agent | PO-05 | disposable | 4 | 4 | 4 | 3 | 0 | confirmed | FAIL |
