//! ref-leader-election (codon `le`) — exact port of
//! remote-migrations/diogenes/ALGOS/distributed_leader_election.py
//! (batch5 lane R). ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

#[allow(dead_code)]
fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}
/// Wave140: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is now marked with U+2026.
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || is_invisible(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave140: name the actual JSON shape; missing vs null vs mistyped
/// were masked behind a generic "required".
fn shape(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}

#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| {
            x.as_f64()
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    {
        let v = field(input, key)?;
        v.as_f64()
            .filter(|f| f.is_finite())
            .ok_or_else(|| err(format!("{key}: expected finite number, got {}", shape(v))))
    }
}
#[allow(dead_code)]
fn num_or(input: &Value, key: &str, default: f64) -> Result<f64, OrganelleError> {
    if input.get(key).is_none() {
        Ok(default)
    } else {
        num(input, key)
    }
}
#[allow(dead_code)]
fn point(v: &Value) -> Result<(f64, f64), OrganelleError> {
    let a = f64_list(v)?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

// CPython random.Random (int seed) exact port, minimal subset: MT19937
// init_by_array + random() (same code as batch3 ref-bandit/ref-hdc).
pub struct PyRandom {
    mt: [u32; 624],
    idx: usize,
}
impl PyRandom {
    pub fn new(seed: i128) -> Self {
        let mut r = PyRandom {
            mt: [0; 624],
            idx: 624,
        };
        let mut key: Vec<u32> = Vec::new();
        let mut s = seed.unsigned_abs();
        if s == 0 {
            key.push(0);
        }
        while s > 0 {
            key.push((s & 0xffff_ffff) as u32);
            s >>= 32;
        }
        r.init_by_array(&key);
        r
    }
    fn init_genrand(&mut self, s: u32) {
        self.mt[0] = s;
        for i in 1..624 {
            self.mt[i] = 1812433253u32
                .wrapping_mul(self.mt[i - 1] ^ (self.mt[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        self.idx = 624;
    }
    fn init_by_array(&mut self, key: &[u32]) {
        self.init_genrand(19650218);
        let (mut i, mut j) = (1usize, 0usize);
        for _ in 0..624.max(key.len()) {
            self.mt[i] = (self.mt[i]
                ^ ((self.mt[i - 1] ^ (self.mt[i - 1] >> 30)).wrapping_mul(1664525)))
            .wrapping_add(key[j])
            .wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= 624 {
                self.mt[0] = self.mt[623];
                i = 1;
            }
            if j >= key.len() {
                j = 0;
            }
        }
        for _ in 0..623 {
            self.mt[i] = (self.mt[i]
                ^ ((self.mt[i - 1] ^ (self.mt[i - 1] >> 30)).wrapping_mul(1566083941)))
            .wrapping_sub(i as u32);
            i += 1;
            if i >= 624 {
                self.mt[0] = self.mt[623];
                i = 1;
            }
        }
        self.mt[0] = 0x8000_0000;
    }
    pub fn genrand_uint32(&mut self) -> u32 {
        if self.idx >= 624 {
            for i in 0..624 {
                let y = (self.mt[i] & 0x8000_0000) | (self.mt[(i + 1) % 624] & 0x7fff_ffff);
                self.mt[i] =
                    self.mt[(i + 397) % 624] ^ (y >> 1) ^ if y & 1 == 1 { 0x9908_b0df } else { 0 };
            }
            self.idx = 0;
        }
        let mut y = self.mt[self.idx];
        self.idx += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }
    pub fn random(&mut self) -> f64 {
        let a = (self.genrand_uint32() >> 5) as f64;
        let b = (self.genrand_uint32() >> 6) as f64;
        (a * 67108864.0 + b) / 9007199254740992.0
    }
}

// CPython set-of-ints iteration order (setobject.c): open addressing,
// i = hash & mask, perturb probing i = i*5 + perturb + 1, perturb >>= 5;
// grow when fill*5 >= mask*3 (x4, or x2 above 50000 used); discard leaves
// dummy slots (fill unchanged). Needed for exact RNG-draw order parity.
#[derive(Clone, Copy, PartialEq)]
enum Slot {
    Empty,
    Dummy,
    Val(i64),
}
struct PyIntSet {
    table: Vec<Slot>,
    used: usize,
    fill: usize,
}
impl PyIntSet {
    fn new() -> Self {
        PyIntSet {
            table: vec![Slot::Empty; 8],
            used: 0,
            fill: 0,
        }
    }
    fn mask(&self) -> usize {
        self.table.len() - 1
    }
    fn slot(&self, v: i64) -> (usize, bool) {
        let mask = self.mask();
        let h = if v == -1 { -2i64 } else { v } as u64 as usize;
        let mut i = h & mask;
        let mut perturb = h;
        let mut dummy: Option<usize> = None;
        loop {
            match self.table[i] {
                Slot::Empty => return (dummy.unwrap_or(i), false),
                Slot::Dummy => {
                    if dummy.is_none() {
                        dummy = Some(i);
                    }
                }
                Slot::Val(x) if x == v => return (i, true),
                _ => {}
            }
            i = (i * 5 + perturb + 1) & mask;
            perturb >>= 5;
        }
    }
    fn contains(&self, v: i64) -> bool {
        self.slot(v).1
    }
    fn insert(&mut self, v: i64) {
        let (i, found) = self.slot(v);
        if found {
            return;
        }
        if self.table[i] == Slot::Empty {
            self.fill += 1;
        }
        self.table[i] = Slot::Val(v);
        self.used += 1;
        if self.fill * 5 >= self.mask() * 3 {
            let grow = if self.used > 50000 {
                self.used * 2
            } else {
                self.used * 4
            };
            self.resize(grow);
        }
    }
    fn resize(&mut self, minused: usize) {
        let mut newsize = 8usize;
        while newsize <= minused {
            newsize <<= 1;
        }
        let old = std::mem::replace(&mut self.table, vec![Slot::Empty; newsize]);
        self.fill = self.used;
        for s in old {
            if let Slot::Val(v) = s {
                let (i, _) = self.slot(v);
                self.table[i] = Slot::Val(v);
            }
        }
    }
    fn discard(&mut self, v: i64) {
        let (i, found) = self.slot(v);
        if found {
            self.table[i] = Slot::Dummy;
            self.used -= 1;
        }
    }
    fn iter(&self) -> Vec<i64> {
        self.table
            .iter()
            .filter_map(|s| if let Slot::Val(v) = s { Some(*v) } else { None })
            .collect()
    }
    fn is_empty(&self) -> bool {
        self.used == 0
    }
}
pub fn broadcast_probability(phase: i64, step: i64) -> Result<f64, OrganelleError> {
    if phase < 1 || step < 1 {
        return Err(err("phase and step must be positive"));
    }
    // Clamp before the i32 cast: huge phase-step wrapped negative and
    // yielded p=1.0 instead of ~0. 2^-1075 underflows to 0.0.
    let exp = (phase - step).clamp(0, 1075) as i32;
    Ok(2f64.powi(-exp).min(1.0))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "broadcast" => {
            check_fields(input, &["phase", "step"])?;
            Ok(serde_json::json!({"p": broadcast_probability(
                field(input, "phase")?.as_i64().ok_or_else(|| err(format!("phase: expected integer, got {}", shape(&input["phase"]))))?,
                field(input, "step")?.as_i64().ok_or_else(|| err(format!("step: expected integer, got {}", shape(&input["step"]))))?)?}))
        }
        "mis" => {
            check_fields(input, &["graph", "seed", "phases"])?;
            // Optional first: mistyped phases was masked by malformed
            // graph/seed errors.
            let phases = match input.get("phases") {
                None => 8,
                Some(v) => v
                    .as_i64()
                    .ok_or_else(|| err(format!("phases: expected integer, got {}", shape(v))))?,
            };
            if !(0..=1024).contains(&phases) {
                return Err(err("phases must be in 0..=1024"));
            }
            let graph = field(input, "graph")?.as_object().ok_or_else(|| {
                err(format!(
                    "graph: expected object, got {}",
                    shape(&input["graph"])
                ))
            })?;
            let seed = field(input, "seed")?.as_i64().ok_or_else(|| {
                err(format!(
                    "seed: expected integer, got {}",
                    shape(&input["seed"])
                ))
            })?;
            if graph.len() > 100_000 {
                return Err(err("graph exceeds 100000 nodes"));
            }
            // Borrowed shape cap before parsing any node id/entry, and
            // the work budget includes adjacency: clash/union scans
            // walk edges per phase, not just nodes.
            let mut total_adj: usize = 0;
            for v in graph.values() {
                if let Some(arr) = v.as_array() {
                    total_adj = total_adj.saturating_add(arr.len());
                }
            }
            if total_adj > 100_000 {
                return Err(err("adjacency exceeds 100000 entries"));
            }
            // Wave110: budget ignored PyIntSet table scans (capacity is
            // several times `used`; iter() allocates per scan, per phase,
            // plus the phases=0 greedy/symmetry scans at budget 0).
            if (graph.len() + total_adj)
                .saturating_mul(8)
                .saturating_mul(phases.max(1) as usize)
                > 10_000_000
            {
                return Err(err("mis work ((nodes+edges)*8*phases) exceeds cap"));
            }
            let mut nodes: Vec<i64> = Vec::new();
            let mut adj: std::collections::HashMap<i64, PyIntSet> = Default::default();
            let mut total_edges: usize = 0;
            for (k, v) in graph {
                // Wave110: oversized keys were parsed/scanned uncapped;
                // ids beyond 2^53-1 lose integer identity when echoed.
                if k.len() > 20 {
                    return Err(err("node ids must be canonical integers <=20 chars"));
                }
                let n: i64 = k.parse().map_err(|_| err("integer node ids required"))?;
                if n.unsigned_abs() > 9_007_199_254_740_991 {
                    return Err(err("node ids must be within +/-(2^53-1)"));
                }
                if k != &n.to_string() {
                    return Err(err("node ids must be canonical integers"));
                }
                nodes.push(n);
                let arr = v.as_array().ok_or_else(|| {
                    err(format!(
                        "graph[{k:?}]: expected adjacency array, got {}",
                        shape(v)
                    ))
                })?;
                total_edges = total_edges.saturating_add(arr.len());
                if total_edges > 100_000 {
                    return Err(err("adjacency exceeds 100000 entries"));
                }
                let mut s = PyIntSet::new();
                for (ai, x) in arr.iter().enumerate() {
                    let x = x.as_i64().ok_or_else(|| {
                        err(format!(
                            "graph[{k:?}][{ai}]: expected integer node id, got {}",
                            shape(x)
                        ))
                    })?;
                    if x.unsigned_abs() > 9_007_199_254_740_991 {
                        return Err(err("node ids must be within +/-(2^53-1)"));
                    }
                    s.insert(x);
                }
                adj.insert(n, s);
            }
            for (n, s) in &adj {
                for x in s.iter() {
                    if x == *n {
                        return Err(err("self-loops are not allowed"));
                    }
                    match adj.get(&x) {
                        None => return Err(err("adjacency references a non-node")),
                        Some(other) if !other.contains(*n) => {
                            return Err(err("adjacency must be symmetric"));
                        }
                        _ => {}
                    }
                }
            }
            // Insertion order pinned ascending (JSON object order is not
            // guaranteed); Python parity dict built in same ascending order.
            nodes.sort();
            let mut rng = PyRandom::new(seed as i128);
            let mut undecided = PyIntSet::new();
            for n in &nodes {
                undecided.insert(*n);
            }
            let mut leaders = PyIntSet::new();
            let mut blocked = PyIntSet::new();
            for phase in 1..=phases {
                if undecided.is_empty() {
                    break;
                }
                let p = broadcast_probability(phases, phase)?;
                let mut broadcasts = PyIntSet::new();
                for n in undecided.iter() {
                    if rng.random() < p {
                        broadcasts.insert(n);
                    }
                }
                let mut new_leaders = PyIntSet::new();
                for n in broadcasts.iter() {
                    let nbrs = adj.get(&n);
                    let clash = nbrs
                        .map(|s| s.iter().iter().any(|x| broadcasts.contains(*x)))
                        .unwrap_or(false);
                    if !clash {
                        new_leaders.insert(n);
                    }
                }
                for n in new_leaders.iter() {
                    leaders.insert(n);
                }
                if !new_leaders.is_empty() {
                    // set().union(*(graph.get(n,set()) for n in new_leaders), new_leaders)
                    let mut union = PyIntSet::new();
                    for n in new_leaders.iter() {
                        if let Some(s) = adj.get(&n) {
                            for x in s.iter() {
                                union.insert(x);
                            }
                        }
                    }
                    for n in new_leaders.iter() {
                        union.insert(n);
                    }
                    for x in union.iter() {
                        blocked.insert(x);
                    }
                }
                for x in blocked.iter() {
                    undecided.discard(x);
                }
            }
            let mut rest = undecided.iter();
            rest.sort_by_key(|n| n.to_string());
            for n in rest {
                let clash = adj
                    .get(&n)
                    .map(|s| s.iter().iter().any(|x| leaders.contains(*x)))
                    .unwrap_or(false);
                if !clash {
                    leaders.insert(n);
                }
            }
            let mut out = leaders.iter();
            out.sort();
            Ok(serde_json::json!({"leaders": out, "n_leaders": out.len()}))
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "leader-election".to_string(), codon: "le".to_string(),
        version: "1.0.0".to_string(), description: "Reference distributed leader election organelle (ALGOS distributed_leader_election.py port)".to_string(),
        contracts: vec![Contract { op: "broadcast".to_string(), description: "Broadcast probability 1/2^(phase-step)".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["phase","step"],"properties":{"phase":{"description":"positive integer","type":"integer","minimum":1},"step":{"type":"integer","minimum":1}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "mis".to_string(), description: "Randomized maximal independent set, integer nodes, CPython set order".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["graph","seed"],"properties":{"graph":{"description":"canonical integer node-id keys within +/-(2^53-1), symmetric adjacency, no self-loops, total adjacency <= 100000, work budget ((nodes+edges)*8*phases) <= 10000000","type":"object","additionalProperties":{"type":"array","items":{"type":"integer"}}},"seed":{"description":"integer seed","type":"integer"},"phases":{"type":"integer","minimum":0,"maximum":1024,"default":8}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven, required_capability: None,
            granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
    }
}
pub struct Wrapped {
    manifest: OrganelleManifest,
}
pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(Wrapped {
        manifest: manifest(),
    })
}
impl Organelle for Wrapped {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }
    fn handle(
        &self,
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(super::manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
