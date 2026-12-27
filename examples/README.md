# Functional examples — 5 runnable chains

Each example is a declarative chain spec (`*.spec.json`) executed by
`e2e-consumer chain` against a real `organelle-rest` / `organelle-unix`
host (full36 profile). Steps bind earlier outputs into later inputs
(`bind: $.steps[N].output...`) and assert expected outputs (`expect`);
the first non-ok step stops the chain (fail-closed). Every step emits a
receipt; the chain record JSON carries per-step receipt ids and offline
receipt-log verification. That verification is **CHAIN-CONSISTENT
(unsigned)** — it is not PROVEN without a signed operator anchor.

## Run

```bash
bash examples/run-examples.sh          # from the extracted bundle root
EXAMPLE_WORK=/tmp/my-run EXAMPLE_PORT=18742 bash examples/run-examples.sh
```

The runner builds the three bins if missing (`-j1 --locked`, online
override for clean machines — see `../INSTALL.md`), generates throwaway
dev-only keys in the scratch dir (never operator keys; delete after),
starts the hosts, and prints one verdict line per example plus
`ALL EXAMPLES OK`. Records land in `$EXAMPLE_WORK/*.record.json`.

## The five chains

| # | spec | transport | steps | what it proves |
|---|---|---|---:|---|
| 1 | `example1-seal-doc` | REST | 8 | slug (tt) → seal (hs) → CAS put/get (fc) → ledger append (la) → verify → truth-store upsert/read (ts) |
| 2 | `example2-code-graph` | REST | 9 | parse Rust (cg) → graph nodes/assert/neighbors/stats (gs) → render report (tj) → CAS (fc) |
| 3 | `example3-wreck-lifecycle` | unix | 7 | workspace init/fork/commit/diff → propose → decide → merge (wp/wg) |
| 4 | `example4-geo-stats` | REST | 8 | haversine distance + bbox (gp) → entropy (en) → AUC (au) → Bayes posterior (by) → seal/CAS/ledger |
| 5 | `example5-dedup-claim` | REST | 7 | URL normalize + item/triple ids (dx) → Bayes claim update (bc) → slug (tt) → CAS/ledger |

Verified outputs baked in as `expect` (example 4/5): bbox `inside:true`,
entropy `1.5` bits, AUC `1.0`, normalized URL
`https://example.com/path/?a=1&b=2`, claim posterior `0.75`,
slug `example-five-dedup-claim`. Example 4 distance step returns
~9417 m for the two Vancouver-area points in the spec.

## Writing your own

Copy a spec, change `name`/`caps`/steps. `caps` are the capabilities
the runner's dev grant must carry (e.g. `cas.write`, `ledger.write`,
`ts.write`); pure compute ops need none. `__WORK__` in inputs is
substituted with the scratch dir by the runner. Discover live codons
and op contracts from the host: `curl http://127.0.0.1:$PORT/api/organelles`.
Note manifest v1 has no output schemas — check a chain record for the
actual output shape before binding to it.

6. `example6-search-fingerprint-belief` (REST): trigram search (tg) -> simhash fingerprint (sx) -> Dempster-Shafer combine (ds) -> slug -> CAS/ledger. Wave-3 codons, added for the freeze rehearsal.
