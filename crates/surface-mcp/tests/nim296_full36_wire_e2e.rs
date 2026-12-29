//! nim296 Full36 ref-row wire/production-E2E (night lane N part 2):
//! the production `organelle-mcp-stdio` binary in the Full36 profile
//! (explicit env config, durable ORL1 receipt log) driven as a real
//! child process over MCP stdio. Rows 14/15/16/17/18/20/22/23/24/25/
//! 27/28/30/31/37 + 281/282 (publication-fence seam): each case runs
//! its real op sequence, asserts the stable output, a comparator
//! mutation that moves the output, and a receipted denial. The REST
//! twin (`surface-rest/tests/nim296_full36_wire_e2e.rs`) asserts the
//! same case table over HTTP — equal stable outputs across >=2
//! transports. Full36 gates are proven around, not touched: the
//! WRECK seal key is the named throwaway all-zero test key and the
//! pl ledger is a temp file under the test write root; no operator
//! key is generated, stored, or defaulted. Fail-closed shells
//! (cs/m0/vc/ht egress) assert their designed refusal, receipted —
//! provisioned/live behaviour stays residual in the ledger. SIGKILL
//! restart: receipt chain prefix preserved and growing.
//! Boundary (wave11/12): row 37 (`ts`) is estate-only. Client Full36
//! (215 labelled codons, proprietary-wreck off) must report wg/wp/ts
//! unavailable/DENY — asserted below, ts call denied as unknown tool,
//! row-37 case skipped with that label; estate Full36 (218) runs it.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};

const TEST_KEY_HEX: &str = "0000000000000000000000000000000000000000000000000000000000000000";

fn grant(caller: &str, caps: &[&str]) -> String {
    organelle_host::Host::with_grant_key([0u8; 32]).issue_grant(
        caller,
        caps.iter().map(|s| s.to_string()).collect(),
        300,
    )
}

struct Mcp {
    child: Child,
    stdin: ChildStdin,
    reader: BufReader<ChildStdout>,
    next_id: u64,
    stderr: Arc<Mutex<String>>,
}

fn spawn(root: &PathBuf) -> Mcp {
    let mut child = Command::new(env!("CARGO_BIN_EXE_organelle-mcp-stdio"))
        .env_clear()
        .env("ORGANELLE_GRANT_KEY", TEST_KEY_HEX)
        .env("ORGANELLE_PROFILE", "full36")
        .env("ORGANELLE_WRITE_ROOTS", root)
        .env("ORGANELLE_RECEIPT_LOG", root.join("receipts.log"))
        .env("ORGANELLE_EFFECT_LOG", root.join("effects.log"))
        .env("ORGANELLE_REPLAY_LOG", root.join("replay.log"))
        .env("ORGANELLE_PL_LEDGER", root.join("pl-ledger.jsonl"))
        .env("WRECK_SEAL_KEY", TEST_KEY_HEX)
        .env("ORGANELLE_EGRESS_ALLOWLIST", "none")
        .env("NOTIFY_OUTBOX", root.join("outbox"))
        .env("FILE_CAS_DIR", root.join("cas"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn organelle-mcp-stdio full36");
    let stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut child_stderr = child.stderr.take().unwrap();
    let stderr = Arc::new(Mutex::new(String::new()));
    {
        let sink = Arc::clone(&stderr);
        std::thread::spawn(move || {
            let mut buf = String::new();
            let _ = child_stderr.read_to_string(&mut buf);
            if let Ok(mut s) = sink.lock() {
                *s = buf;
            }
        });
    }
    Mcp {
        child,
        stdin,
        reader: BufReader::new(stdout),
        next_id: 1,
        stderr,
    }
}

struct Outcome {
    is_err: bool,
    text: String,
    receipt: String,
}

impl Mcp {
    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        writeln!(self.stdin, "{}", msg).expect("write request");
        self.stdin.flush().expect("flush request");
        let mut line = String::new();
        let n = self.reader.read_line(&mut line).expect("read response");
        assert!(
            n > 0,
            "EOF from child on {method}; stderr: {}",
            self.stderr.lock().unwrap()
        );
        serde_json::from_str(line.trim()).expect("response is JSON")
    }
    fn call(&mut self, c: &Call) -> Outcome {
        let mut args = c.input.clone();
        args["caller"] = json!("lane-n");
        args["grant"] = json!(grant("lane-n", c.caps));
        let resp = self.request("tools/call", json!({"name": c.tool, "arguments": args}));
        let result = &resp["result"];
        assert!(result.is_object(), "row tool {} resp {resp}", c.tool);
        Outcome {
            is_err: result["isError"] == json!(true),
            text: result["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_string(),
            receipt: result["receipt"].as_str().unwrap_or("").to_string(),
        }
    }
    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn orl1_receipts(path: &PathBuf) -> Vec<Value> {
    let bytes = std::fs::read(path).expect("receipt log exists");
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < bytes.len() {
        assert_eq!(&bytes[pos..pos + 4], b"ORL1", "frame magic at {pos}");
        let len = u64::from_le_bytes(bytes[pos + 4..pos + 12].try_into().unwrap()) as usize;
        out.push(
            serde_json::from_slice::<Value>(&bytes[pos + 12..pos + 12 + len])
                .expect("receipt JSON"),
        );
        pos += 12 + len;
    }
    for pair in out.windows(2) {
        assert!(pair[1]["seq"].as_u64().unwrap() > pair[0]["seq"].as_u64().unwrap());
        assert_eq!(pair[1]["prev"], pair[0]["id"], "prev links previous id");
    }
    out
}

fn contains(hay: &str, needle: &str) -> bool {
    needle.is_empty() || hay.to_lowercase().contains(&needle.to_lowercase())
}

// Shared case table (duplicated verbatim in the MCP and REST wire
// files so both transports assert the same stable outputs).
#[allow(dead_code)]
struct Call {
    tool: &'static str,
    codon: &'static str,
    op: &'static str,
    caps: &'static [&'static str],
    input: Value,
}
struct Case {
    row: u32,
    steps: Vec<Call>,
    expect: &'static str,
    mutation: Call,
    mutation_expect: &'static str,
    denial: Call,
    denial_expect: &'static str,
}
fn call(
    tool: &'static str,
    codon: &'static str,
    op: &'static str,
    caps: &'static [&'static str],
    input: Value,
) -> Call {
    Call {
        tool,
        codon,
        op,
        caps,
        input,
    }
}
const NONE: &[&str] = &[];
fn cases(root: &std::path::Path) -> Vec<Case> {
    let templates = root.join("templates").to_string_lossy().to_string();
    let policy = json!({"on_empty":"deny","on_missing_input":"fail","gates":[
        {"name":"QUOTA","predicates":[
            {"input":"used","op":"lt","threshold":100},
            {"input":"enabled","op":"is_true"}]}]});
    vec![
        Case {
            row: 14,
            steps: vec![call(
                "policy-gate.evaluate",
                "pg",
                "evaluate",
                NONE,
                json!({"policy":policy,"inputs":{"used":5,"enabled":true}}),
            )],
            expect: "\"verdict\":\"allow\"",
            mutation: call(
                "policy-gate.evaluate",
                "pg",
                "evaluate",
                NONE,
                json!({"policy":policy,"inputs":{"used":500,"enabled":true}}),
            ),
            mutation_expect: "\"verdict\":\"deny\"",
            denial: call(
                "policy-gate.evaluate",
                "pg",
                "evaluate",
                NONE,
                json!({"policy":{"on_empty":"deny"},"inputs":{}}),
            ),
            denial_expect: "",
        },
        Case {
            row: 15,
            steps: vec![call(
                "payout-split.split",
                "ps",
                "split",
                NONE,
                json!({"gross_cents":101,"table":[{"party":"a","weight":1},{"party":"b","weight":1},{"party":"z","weight":0}],
                   "rule":{"kind":"largest_remainder","tie_break":"earliest_in_table"}}),
            )],
            expect: "\"parts_sum\":101",
            mutation: call(
                "payout-split.split",
                "ps",
                "split",
                NONE,
                json!({"gross_cents":100,"table":[{"party":"a","weight":1},{"party":"b","weight":1}],
                   "rule":{"kind":"largest_remainder","tie_break":"earliest_in_table"}}),
            ),
            mutation_expect: "\"parts_sum\":100",
            denial: call(
                "payout-split.split",
                "ps",
                "split",
                NONE,
                json!({"gross_cents":10,"table":[{"party":"a","weight":1},{"party":"a","weight":1}],
                   "rule":{"kind":"largest_remainder","tie_break":"earliest_in_table"}}),
            ),
            denial_expect: "",
        },
        Case {
            row: 16,
            steps: vec![call(
                "device-discovery.request_device",
                "dd",
                "request_device",
                NONE,
                json!({"kind":"cpu"}),
            )],
            expect: "cpu",
            mutation: call(
                "device-discovery.request_device",
                "dd",
                "request_device",
                NONE,
                json!({"kind":"bogus"}),
            ),
            mutation_expect: "not in declared enum",
            denial: call(
                "device-discovery.advertise",
                "dd",
                "advertise",
                NONE,
                json!({"path":"/tmp/lane-n-adv.json"}),
            ),
            denial_expect: "Denied",
        },
        Case {
            row: 17,
            steps: vec![call(
                "gtfs-rt-decode.decode_vehicles",
                "gd",
                "decode_vehicles",
                NONE,
                json!({"bytes_hex":""}),
            )],
            expect: "\"vehicles\":[]",
            mutation: call(
                "gtfs-rt-decode.decode_vehicles",
                "gd",
                "decode_vehicles",
                NONE,
                json!({"bytes_hex":"ffffff"}),
            ),
            mutation_expect: "",
            denial: call(
                "gtfs-rt-decode.decode_vehicles",
                "gd",
                "decode_vehicles",
                NONE,
                json!({"bytes_hex":"zz"}),
            ),
            denial_expect: "bytes_hex",
        },
        Case {
            row: 18,
            steps: vec![
                call(
                    "replay-registry.present",
                    "rr",
                    "present",
                    &["replay.registry"],
                    json!({"seal":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","now_ms":100,"domain":"dom","scope_caller":"alice","purpose":"sign","artifact_digest":"d1"}),
                ),
                call(
                    "replay-registry.present",
                    "rr",
                    "present",
                    &["replay.registry"],
                    json!({"seal":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA","now_ms":200,"domain":"dom","scope_caller":"alice","purpose":"sign","artifact_digest":"d1"}),
                ),
            ],
            expect: "replay",
            mutation: call(
                "replay-registry.present",
                "rr",
                "present",
                &["replay.registry"],
                json!({"seal":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","now_ms":300}),
            ),
            mutation_expect: "first",
            denial: call(
                "replay-registry.present",
                "rr",
                "present",
                NONE,
                json!({"seal":"cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc","now_ms":400}),
            ),
            denial_expect: "Denied",
        },
        Case {
            row: 20,
            steps: vec![
                call(
                    "breaker-quota.configure_breaker",
                    "bq",
                    "configure_breaker",
                    &["breaker.quota"],
                    json!({"name":"svc","now_ms":0,"config":{"failure_threshold":2,"window_ms":10000,
                    "cooldown":{"fixed":{"cooldown_ms":1000}},"half_open_max_probes":1,
                    "half_open_successes_to_close":1}}),
                ),
                call(
                    "breaker-quota.admit",
                    "bq",
                    "admit",
                    &["breaker.quota"],
                    json!({"name":"svc","now_ms":0}),
                ),
            ],
            expect: "allowed",
            mutation: call(
                "breaker-quota.admit",
                "bq",
                "admit",
                &["breaker.quota"],
                json!({"name":"nope","now_ms":0}),
            ),
            mutation_expect: "no breaker named nope",
            denial: call(
                "breaker-quota.configure_breaker",
                "bq",
                "configure_breaker",
                NONE,
                json!({"name":"bad","now_ms":0,"config":{"failure_threshold":0,"window_ms":10000,
                "cooldown":{"fixed":{"cooldown_ms":1000}},"half_open_max_probes":1,
                "half_open_successes_to_close":1}}),
            ),
            denial_expect: "Denied",
        },
        Case {
            row: 22,
            steps: vec![call(
                "cf-storage.kv_get",
                "cs",
                "kv_get",
                &["cf.kv.read"],
                json!({"binding":"KV","key":"k"}),
            )],
            expect: "not configured",
            mutation: call(
                "cf-storage.kv_get",
                "cs",
                "kv_get",
                &["cf.kv.read"],
                json!({"binding":123,"key":"k"}),
            ),
            mutation_expect: "",
            denial: call(
                "cf-storage.kv_get",
                "cs",
                "kv_get",
                NONE,
                json!({"binding":"KV","key":"k"}),
            ),
            denial_expect: "Denied",
        },
        Case {
            row: 23,
            steps: vec![call(
                "edge-worker-shell.match_route",
                "ew",
                "match_route",
                NONE,
                json!({"routes":[{"method":"GET","pattern":"/v1/items/:id"}],
                   "method":"GET","path":"/v1/items/42"}),
            )],
            expect: "42",
            mutation: call(
                "edge-worker-shell.match_route",
                "ew",
                "match_route",
                NONE,
                json!({"routes":[{"method":"GET","pattern":"/v1/items/:id"}],
                   "method":"DELETE","path":"/v1/items/42"}),
            ),
            mutation_expect: "GET",
            denial: call(
                "edge-worker-shell.secret_eq",
                "ew",
                "secret_eq",
                NONE,
                json!({"a":"x","b":"x"}),
            ),
            denial_expect: "Denied",
        },
        Case {
            row: 24,
            steps: vec![call(
                "https-transport.request",
                "ht",
                "request",
                &["net.fetch"],
                json!({"url":"https://api.example.com/v1"}),
            )],
            expect: "egress",
            mutation: call(
                "https-transport.request",
                "ht",
                "request",
                &["net.fetch"],
                json!({"url":"https://169.254.169.254/latest/meta-data/"}),
            ),
            mutation_expect: "169.254.169.254",
            denial: call(
                "https-transport.request",
                "ht",
                "request",
                NONE,
                json!({"url":"https://api.example.com/v1"}),
            ),
            denial_expect: "Denied",
        },
        Case {
            row: 25,
            steps: vec![
                call(
                    "graph-store.declare_node",
                    "gs",
                    "declare_node",
                    &["graph.store"],
                    json!({"id":"alice","class":"person","traits":[]}),
                ),
                call(
                    "graph-store.declare_node",
                    "gs",
                    "declare_node",
                    &["graph.store"],
                    json!({"id":"bob","class":"person","traits":[]}),
                ),
                call(
                    "graph-store.assert",
                    "gs",
                    "assert",
                    &["graph.store"],
                    json!({"subject":"alice","predicate":"knows",
                       "object":{"kind":"node","id":"bob"},
                       "state":"proven","provenance":"lane-n"}),
                ),
                call(
                    "graph-store.neighbors",
                    "gs",
                    "neighbors",
                    NONE,
                    json!({"node":"alice"}),
                ),
            ],
            expect: "bob",
            mutation: call(
                "graph-store.neighbors",
                "gs",
                "neighbors",
                NONE,
                json!({"node":"carol"}),
            ),
            mutation_expect: "",
            denial: call(
                "graph-store.declare_node",
                "gs",
                "declare_node",
                NONE,
                json!({"id":"mallory","class":"person","traits":[]}),
            ),
            denial_expect: "Denied",
        },
        Case {
            row: 27,
            steps: vec![call(
                "template-engine.render",
                "tj",
                "render",
                NONE,
                json!({"templates_dir":templates,"template":"hello.txt",
                   "context":{"name":"lane-n"}}),
            )],
            expect: "hello lane-n",
            mutation: call(
                "template-engine.render",
                "tj",
                "render",
                NONE,
                json!({"templates_dir":templates,"template":"hello.txt",
                   "context":{"name":"mutated"}}),
            ),
            mutation_expect: "hello mutated",
            denial: call(
                "template-engine.render",
                "tj",
                "render",
                NONE,
                json!({"templates_dir":templates,"template":"missing.txt","context":{}}),
            ),
            denial_expect: "",
        },
        Case {
            row: 28,
            steps: vec![call(
                "mem0-client.search",
                "m0",
                "search",
                NONE,
                json!({"query":"lane-n"}),
            )],
            expect: "not configured",
            mutation: call(
                "mem0-client.search",
                "m0",
                "search",
                NONE,
                json!({"query":123}),
            ),
            mutation_expect: "",
            denial: call(
                "mem0-client.add",
                "m0",
                "add",
                NONE,
                json!({"messages":[{"role":"user","content":"x"}]}),
            ),
            denial_expect: "Denied",
        },
        Case {
            row: 30,
            steps: vec![call(
                "verified-context.verify_signed_verdict_bound",
                "vc",
                "verify_signed_verdict_bound",
                NONE,
                json!({"signed_verdict":{}}),
            )],
            expect: "no host trust store enrolled",
            mutation: call(
                "verified-context.verify_signed_verdict_bound",
                "vc",
                "verify_signed_verdict_bound",
                NONE,
                json!({"signed_verdict":{},"pinned_pubkey":"aa"}),
            ),
            mutation_expect: "host trust config, not caller input",
            denial: call(
                "verified-context.verify_signed_verdict_bound",
                "vc",
                "verify_signed_verdict_bound",
                NONE,
                json!({}),
            ),
            denial_expect: "",
        },
        Case {
            row: 31,
            steps: vec![call(
                "evidence-gate.gate",
                "ev",
                "gate",
                NONE,
                json!({"claim_id":"claim-1","scope":"golden path","schema_revision":"schema/3",
                   "claim":"golden path regression gate passes","status":"VERIFIED",
                   "schema_recognized":true}),
            )],
            expect: "\"admitted\":true",
            mutation: call(
                "evidence-gate.gate",
                "ev",
                "gate",
                NONE,
                json!({"claim_id":"claim-1","scope":"golden path","schema_revision":"schema/3",
                   "claim":"golden path regression gate passes","status":"Verified",
                   "schema_recognized":true}),
            ),
            mutation_expect: "\"admitted\":false",
            denial: call(
                "evidence-gate.gate",
                "ev",
                "gate",
                NONE,
                json!({"claim_id":"","scope":"","schema_revision":"",
                   "claim":"golden path regression gate passes","status":"VERIFIED",
                   "schema_recognized":true}),
            ),
            denial_expect: "missing_claim_id",
        },
        Case {
            row: 37,
            steps: vec![
                call(
                    "truth-store.upsert",
                    "ts",
                    "upsert",
                    &["ts.write"],
                    json!({"entity":"lane-n","payload":{"n":37}}),
                ),
                call(
                    "truth-store.upsert",
                    "ts",
                    "upsert",
                    &["ts.write"],
                    json!({"entity":"lane-n","payload":{"n":37}}),
                ),
            ],
            expect: "\"len\":1",
            mutation: call(
                "truth-store.upsert",
                "ts",
                "upsert",
                &["ts.write"],
                json!({"entity":"lane-n","payload":{"n":38}}),
            ),
            mutation_expect: "\"len\":2",
            denial: call(
                "truth-store.upsert",
                "ts",
                "upsert",
                NONE,
                json!({"entity":"lane-n","payload":{"n":39}}),
            ),
            denial_expect: "Denied",
        },
        Case {
            row: 281,
            steps: vec![call(
                "publication-fence.seen",
                "pf",
                "seen",
                NONE,
                json!({"digest":"lane-n-digest"}),
            )],
            expect: "\"seen\":false",
            mutation: call(
                "publication-fence.seen_many",
                "pf",
                "seen_many",
                NONE,
                json!({"digests":["lane-n-digest","other"]}),
            ),
            mutation_expect: "seen",
            denial: call("publication-fence.seen", "pf", "seen", NONE, json!({})),
            denial_expect: "",
        },
        Case {
            row: 282,
            steps: vec![call(
                "publication-fence.seen_many",
                "pf",
                "seen_many",
                NONE,
                json!({"digests":["lane-n-digest"]}),
            )],
            expect: "bound_count",
            mutation: call(
                "publication-fence.seen",
                "pf",
                "seen",
                NONE,
                json!({"digest":"different-digest"}),
            ),
            mutation_expect: "different-digest",
            denial: call(
                "publication-fence.seen_many",
                "pf",
                "seen_many",
                NONE,
                json!({"digests":"not-an-array"}),
            ),
            denial_expect: "",
        },
    ]
}
#[allow(dead_code)]
const ALL_CAPS: &[&str] = &[
    "breaker.quota",
    "replay.registry",
    "cf.kv.read",
    "cf.kv.write",
    "edge.shell",
    "net.fetch",
    "graph.store",
    "mem0.write",
    "ts.write",
    "device.advertise",
];
const REF_CODONS: &[&str] = &[
    "pg", "ps", "dd", "gd", "rr", "bq", "cs", "ew", "ht", "gs", "tj", "m0", "vc", "ev", "ts", "pf",
];

#[test]
fn full36_ref_rows_mcp_wire_mutation_denial_sigkill_restart() {
    let root = std::env::temp_dir().join(format!("mcp-full36-n-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("templates")).unwrap();
    std::fs::write(root.join("templates/hello.txt"), "hello {{ name }}").unwrap();

    let mut m = spawn(&root);
    let _ = m.request("initialize", json!({}));
    // Row 37 composition: Full36 registers every ref codon in the table.
    let list = m.request("tools/list", json!({"grant": grant("lane-n", ALL_CAPS)}));
    let tools = list["result"]["tools"].as_array().unwrap().clone();
    let codons: Vec<&str> = tools
        .iter()
        .filter_map(|t| t["_meta"]["identity"]["codon"].as_str())
        .collect();
    // Client vs estate labelling from the wire itself: ts absent =>
    // client Full36 (215), wg/wp must also be absent and a ts call
    // denied; ts present => estate Full36 (218), row 37 runs in full.
    let client_build = !codons.contains(&"ts");
    for codon in REF_CODONS {
        if client_build && *codon == "ts" {
            continue;
        }
        assert!(codons.contains(codon), "codon {codon} registered in Full36");
    }
    if client_build {
        for codon in ["wg", "wp", "ts"] {
            assert!(
                !codons.contains(&codon),
                "client Full36 (215 labelled codons): {codon} unavailable/DENY, not registered"
            );
        }
        eprintln!(
            "client Full36 (215 labelled codons): wg/wp/ts unavailable/DENY; \
             row 37 (ts) is estate-only (218), skipped here"
        );
        let denied = m.request(
            "tools/call",
            json!({"name": "truth-store.upsert",
                   "arguments": {"entity": "lane-n", "payload": {"n": 37},
                                 "caller": "lane-n",
                                 "grant": grant("lane-n", &["ts.write"])}}),
        );
        assert_eq!(
            denied["error"]["code"],
            json!(-32602),
            "client ts call denied as unknown tool: {denied}"
        );
    }

    for case in cases(&root) {
        if client_build && case.row == 37 {
            continue; // estate-only ts case, labelled above
        }
        let mut last = None;
        for step in &case.steps {
            let out = m.call(step);
            assert!(
                !out.receipt.is_empty(),
                "row {} {} receipted: {}",
                case.row,
                step.tool,
                out.text
            );
            last = Some(out);
        }
        let last = last.unwrap();
        assert!(
            contains(&last.text, case.expect),
            "row {} expect {:?} in {}",
            case.row,
            case.expect,
            last.text
        );
        let mutated = m.call(&case.mutation);
        assert!(
            !mutated.receipt.is_empty(),
            "row {} mutation receipted",
            case.row
        );
        assert!(
            contains(&mutated.text, case.mutation_expect),
            "row {} mutation expect {:?} in {}",
            case.row,
            case.mutation_expect,
            mutated.text
        );
        assert_ne!(
            mutated.text, last.text,
            "row {} comparator mutation must move output",
            case.row
        );
        let denied = m.call(&case.denial);
        assert!(
            !denied.receipt.is_empty(),
            "row {} denial receipted",
            case.row
        );
        assert!(
            denied.is_err || case.row == 31,
            "row {} denial is an error: {}",
            case.row,
            denied.text
        );
        assert!(
            contains(&denied.text, case.denial_expect),
            "row {} denial expect {:?} in {}",
            case.row,
            case.denial_expect,
            denied.text
        );
    }

    let before = orl1_receipts(&root.join("receipts.log"));
    assert!(
        before
            .iter()
            .any(|r| r["verdict"] == "denied" || r["verdict"] == "Denied"),
        "denials durable in ORL1 chain"
    );
    for codon in REF_CODONS {
        if client_build && *codon == "ts" {
            continue; // estate-only; client asserts absence below
        }
        assert!(
            before.iter().any(|r| r["codon"] == *codon),
            "receipt chain carries codon {codon}"
        );
    }
    if client_build {
        for codon in ["wg", "wp", "ts"] {
            assert!(
                !before.iter().any(|r| r["codon"] == codon),
                "client Full36 (215): no {codon} receipts, unavailable/DENY"
            );
        }
    }

    // SIGKILL restart on the same durable state.
    m.kill();
    let mut m2 = spawn(&root);
    let _ = m2.request("initialize", json!({}));
    let pg = &cases(&root)[0].steps[0];
    let after_call = m2.call(pg);
    assert!(
        !after_call.is_err && contains(&after_call.text, "\"verdict\":\"allow\""),
        "post-restart pg: {}",
        after_call.text
    );
    m2.kill();
    let after = orl1_receipts(&root.join("receipts.log"));
    assert!(after.len() > before.len(), "chain grew across restart");
    assert_eq!(&after[..before.len()], &before[..], "prefix preserved");

    let _ = std::fs::remove_dir_all(&root);
}
