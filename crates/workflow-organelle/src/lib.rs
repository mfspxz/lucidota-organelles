//! Workflow <-> Organelle bidirectional compiler (Zack, 2026-12-23 paste).
//!
//! One canonical IR both ways:
//!   WorkflowSpec --lower--> OrganelleManifest[] + MCP tool schemas + step receipts
//!   OrganelleManifest[] + observed receipt edges --lift--> WorkflowSpec
//! plus: falsification ratchet corpus, zoom projection (same receipt id at
//! every zoom), distill diamond (acquire -> implement -> distill) with an
//! epistemic-debt ledger, drift reconcile (claim vs wire), A/I/D dial
//! presets, and the DialPresetV1 evaluator (12-row data preset table,
//! tighten-only validator floors, budget caps, receipt schema identity).
//!
//! Invariants enforced in code, not prose:
//! - The JUDGE lives outside the composition graph: a step with role Judge,
//!   or requiring `cap.self.certify`, fails lowering. No self-certification.
//! - UNKNOWN is never promoted here; verdicts are Pass/Fail/Quarantined and
//!   a hash proves identity, never truth.
//! - Validator floors tighten, never loosen (monotonic; loosening = error).
//! - Receipt schema identity is a domain-separated SHA-256 of the canonical
//!   schema; zoom/preset changes never change it.
//! - Ratchet corpus entries are content-addressed; deleting one that a prior
//!   manifest recorded blocks the merge (verify_no_deletion).
//!
//! Hashing reuses receipt-choke's SHA-256 (one canonical implementation).

use std::collections::{BTreeMap, BTreeSet};

pub use receipt_choke::{hex, sha256};
pub type Digest32 = [u8; 32];

// ---------------------------------------------------------------- dial/zoom

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Zoom {
    /// L0 estate: topology + SLO/quarantine state. Dial word: macro.
    L0Estate,
    /// L1 organelle: MCP boundary + state machine. Dial word: meso.
    L1Organelle,
    /// L2 kernel: bit-packing, fixed-point, syscalls. Dial word: micro.
    L2Kernel,
}

impl Zoom {
    pub fn dial_word(self) -> &'static str {
        match self {
            Zoom::L0Estate => "macro",
            Zoom::L1Organelle => "meso",
            Zoom::L2Kernel => "micro",
        }
    }
    pub fn from_dial_word(w: &str) -> Option<Zoom> {
        match w {
            "macro" => Some(Zoom::L0Estate),
            "meso" => Some(Zoom::L1Organelle),
            "micro" => Some(Zoom::L2Kernel),
            _ => None,
        }
    }
}

/// Acquisition / Implementation / Distillation mixer, normalized to 100.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dial {
    pub acq: u8,
    pub imp: u8,
    pub dist: u8,
}

impl Dial {
    pub fn new(acq: u8, imp: u8, dist: u8) -> Result<Dial, CompileError> {
        if acq as u16 + imp as u16 + dist as u16 != 100 {
            return Err(CompileError::DialNotNormalized { acq, imp, dist });
        }
        Ok(Dial { acq, imp, dist })
    }
    pub const SCOUT: Dial = Dial {
        acq: 70,
        imp: 10,
        dist: 20,
    };
    pub const FORGE: Dial = Dial {
        acq: 15,
        imp: 65,
        dist: 20,
    };
    pub const COMPRESS: Dial = Dial {
        acq: 10,
        imp: 20,
        dist: 70,
    };
    pub const AUDIT: Dial = Dial {
        acq: 30,
        imp: 15,
        dist: 55,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuarantinePolicy {
    FailClosed,
    LeaseCheck,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepRole {
    Worker,
    /// Pinned outside the composition graph; lowering rejects it inside.
    Judge,
}

// --------------------------------------------------------------------- IR

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub id: String,
    pub organelle: String,
    pub role: StepRole,
    pub requires_caps: Vec<String>,
    pub emits_receipts: Vec<String>,
    pub quarantine_on_err: bool,
    pub zoom: Zoom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowSpec {
    pub id: String,
    pub zoom: Zoom,
    pub dial: Dial,
    pub requires_caps: Vec<String>,
    pub quarantine_policy: QuarantinePolicy,
    /// e.g. "corpus/receipt-keys" — relative, no traversal.
    pub ratchet_out: Option<String>,
    pub steps: Vec<Step>,
    /// (from_step, to_step) receipt/data edges.
    pub edges: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    pub name: String,
    pub ty: String,
    pub content_addressed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrganelleManifest {
    pub name: String,
    pub caps_provided: Vec<String>,
    /// Caps steps REQUIRE. Lowering must never claim these are provided.
    pub caps_required: Vec<String>,
    pub inputs: Vec<Port>,
    pub outputs: Vec<Port>,
    pub receipt_kinds: Vec<String>,
    pub zoom: Zoom,
    pub quarantine_policy: QuarantinePolicy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpToolSchema {
    pub name: String,
    pub organelle: String,
    pub required_caps: Vec<String>,
    pub input_fields: Vec<String>,
    pub output_fields: Vec<String>,
}

impl McpToolSchema {
    /// Minimal JSON rendering (hand-escaped; no serde in the hot path).
    pub fn to_json(&self) -> String {
        fn arr(v: &[String]) -> String {
            let inner: Vec<String> = v.iter().map(|s| format!("\"{}\"", esc(s))).collect();
            format!("[{}]", inner.join(","))
        }
        format!(
            "{{\"name\":\"{}\",\"organelle\":\"{}\",\"required_caps\":{},\"input_fields\":{},\"output_fields\":{}}}",
            esc(&self.name),
            esc(&self.organelle),
            arr(&self.required_caps),
            arr(&self.input_fields),
            arr(&self.output_fields)
        )
    }
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '"' => o.push_str("\\\""),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepReceiptTemplate {
    pub workflow_id: String,
    pub step_id: String,
    pub organelle: String,
    pub receipt_kinds: Vec<String>,
    pub quarantine_on_err: bool,
    pub zoom: Zoom,
    pub dial: Dial,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lowered {
    pub manifests: Vec<OrganelleManifest>,
    pub tools: Vec<McpToolSchema>,
    pub step_receipts: Vec<StepReceiptTemplate>,
    pub spec_receipt_id: Digest32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompileError {
    DialNotNormalized {
        acq: u8,
        imp: u8,
        dist: u8,
    },
    DuplicateStep(String),
    UnknownEdgeEndpoint(String),
    CycleDetected,
    BadCap(String),
    JudgeInsideGraph(String),
    SelfCertify(String),
    BadRatchetPath(String),
    EmptyWorkflow,
    LoosenAttempt {
        field: &'static str,
    },
    UnknownPreset(String),
    CapExceeded {
        cap: &'static str,
        limit: u64,
        observed: u64,
    },
    IllegalTransition {
        from: &'static str,
        to: &'static str,
    },
    MissingGate(&'static str),
    CorpusDeletion(Vec<String>),
    DuplicateCaseConflict(String),
}

fn valid_cap(c: &str) -> bool {
    // cap.<seg>.<seg>... lowercase alnum/underscore segments
    let mut parts = c.split('.');
    if parts.next() != Some("cap") {
        return false;
    }
    let mut n = 0;
    for p in parts {
        n += 1;
        if p.is_empty()
            || !p
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
        {
            return false;
        }
    }
    n >= 2
}

/// Wave132: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the wave97 set let these mint lookalike identities
/// and leak through error echoes; truncation marked with U+2026.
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
fn canonical_id(s: &str) -> bool {
    !s.is_empty()
        && s.chars().count() <= 256
        && s.trim() == s
        && !s
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || is_invisible(c))
}

fn valid_ratchet_path(p: &str) -> bool {
    // Wave97: backslash traversal, dot segments and invisible/format
    // characters passed the old segment check.
    !p.is_empty()
        && p.chars().count() <= 1024
        && !p.starts_with('/')
        && !p.contains('\\')
        && canonical_id(p)
        && !p
            .split('/')
            .any(|seg| seg == ".." || seg == "." || seg.is_empty())
}

/// Domain-separated, length-prefixed canonical encoding -> receipt identity.
/// Proves identity of the spec, never truth of any claim inside it.
pub fn spec_receipt_id(spec: &WorkflowSpec) -> Digest32 {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"muse.workflow-spec.v1\0");
    let mut push = |b: &[u8]| {
        buf.extend_from_slice(&(b.len() as u64).to_le_bytes());
        buf.extend_from_slice(b);
    };
    push(spec.id.as_bytes());
    push(spec.zoom.dial_word().as_bytes());
    push(&[spec.dial.acq, spec.dial.imp, spec.dial.dist]);
    push(match spec.quarantine_policy {
        QuarantinePolicy::FailClosed => b"fail_closed" as &[u8],
        QuarantinePolicy::LeaseCheck => b"lease_check",
    });
    // Wave97: None and Some("") hashed identically; discriminant first
    // (receipt ids change vs pre-wave97 encoding, labelled).
    match &spec.ratchet_out {
        None => push(&[0]),
        Some(p) => {
            push(&[1]);
            push(p.as_bytes());
        }
    }
    // Section counts: length-prefixing alone lets fields shift sections.
    let mut caps: Vec<&String> = spec.requires_caps.iter().collect();
    caps.sort();
    push(&(caps.len() as u64).to_le_bytes());
    for c in caps {
        push(c.as_bytes());
    }
    let mut steps: Vec<&Step> = spec.steps.iter().collect();
    steps.sort_by(|a, b| a.id.cmp(&b.id));
    push(&(steps.len() as u64).to_le_bytes());
    for s in steps {
        push(s.id.as_bytes());
        push(s.organelle.as_bytes());
        push(match s.role {
            StepRole::Worker => b"worker" as &[u8],
            StepRole::Judge => b"judge",
        });
        push(s.zoom.dial_word().as_bytes());
        push(&[s.quarantine_on_err as u8]);
        let mut sc: Vec<&String> = s.requires_caps.iter().collect();
        sc.sort();
        push(&(sc.len() as u64).to_le_bytes());
        for c in sc {
            push(c.as_bytes());
        }
        let mut er: Vec<&String> = s.emits_receipts.iter().collect();
        er.sort();
        push(&(er.len() as u64).to_le_bytes());
        for r in er {
            push(r.as_bytes());
        }
    }
    let mut edges: Vec<&(String, String)> = spec.edges.iter().collect();
    edges.sort();
    push(&(edges.len() as u64).to_le_bytes());
    for (a, b) in edges {
        push(a.as_bytes());
        push(b.as_bytes());
    }
    sha256(&buf)
}

fn validate_spec(spec: &WorkflowSpec) -> Result<(), CompileError> {
    if spec.steps.is_empty() {
        return Err(CompileError::EmptyWorkflow);
    }
    Dial::new(spec.dial.acq, spec.dial.imp, spec.dial.dist)?;
    if !canonical_id(&spec.id) {
        return Err(CompileError::BadCap("empty workflow id".into()));
    }
    {
        let mut seen = BTreeSet::new();
        for c in &spec.requires_caps {
            if !seen.insert(c) {
                return Err(CompileError::BadCap(format!("duplicate cap {}", echo(c))));
            }
        }
    }
    for c in &spec.requires_caps {
        if !valid_cap(c) {
            return Err(CompileError::BadCap(c.clone()));
        }
        if c == "cap.self.certify" {
            return Err(CompileError::SelfCertify(spec.id.clone()));
        }
    }
    if let Some(p) = &spec.ratchet_out
        && !valid_ratchet_path(p)
    {
        return Err(CompileError::BadRatchetPath(p.clone()));
    }
    let mut ids = BTreeSet::new();
    for s in &spec.steps {
        if !ids.insert(s.id.clone()) {
            return Err(CompileError::DuplicateStep(s.id.clone()));
        }
        if !canonical_id(&s.id) || !canonical_id(&s.organelle) {
            return Err(CompileError::BadCap("empty step id/organelle".into()));
        }
        {
            let mut seen = BTreeSet::new();
            for c in &s.requires_caps {
                if !seen.insert(c) {
                    return Err(CompileError::BadCap(format!("duplicate cap {}", echo(c))));
                }
            }
            let mut seen_r = BTreeSet::new();
            for r in &s.emits_receipts {
                if !canonical_id(r) || !seen_r.insert(r) {
                    return Err(CompileError::BadCap(format!(
                        "bad receipt kind {}",
                        echo(r)
                    )));
                }
            }
        }
        if s.role == StepRole::Judge {
            return Err(CompileError::JudgeInsideGraph(s.id.clone()));
        }
        for c in &s.requires_caps {
            if !valid_cap(c) {
                return Err(CompileError::BadCap(c.clone()));
            }
            if c == "cap.self.certify" {
                return Err(CompileError::SelfCertify(s.id.clone()));
            }
        }
    }
    {
        let mut seen_e = BTreeSet::new();
        for e in &spec.edges {
            if !seen_e.insert(e) {
                return Err(CompileError::BadCap("duplicate edge".into()));
            }
        }
    }
    for (a, b) in &spec.edges {
        if !ids.contains(a) {
            return Err(CompileError::UnknownEdgeEndpoint(a.clone()));
        }
        if !ids.contains(b) {
            return Err(CompileError::UnknownEdgeEndpoint(b.clone()));
        }
    }
    // Kahn cycle check.
    let mut indeg: BTreeMap<&str, usize> = ids.iter().map(|i| (i.as_str(), 0)).collect();
    for (_, b) in &spec.edges {
        *indeg.get_mut(b.as_str()).unwrap() += 1;
    }
    // Wave97: adjacency list; rescanning all edges per popped node was
    // O(V*E) and hung on a 150k-step chain.
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (a, b) in &spec.edges {
        adj.entry(a.as_str()).or_default().push(b.as_str());
    }
    let mut queue: Vec<&str> = indeg
        .iter()
        .filter(|&(_, &d)| d == 0)
        .map(|(&k, _)| k)
        .collect();
    let mut seen = 0usize;
    while let Some(n) = queue.pop() {
        seen += 1;
        if let Some(next) = adj.get(n) {
            for b in next {
                let d = indeg.get_mut(b).unwrap();
                *d -= 1;
                if *d == 0 {
                    queue.push(b);
                }
            }
        }
    }
    if seen != ids.len() {
        return Err(CompileError::CycleDetected);
    }
    Ok(())
}

/// Forward: workflow graph -> organelle manifests + MCP schemas + receipts.
pub fn lower(spec: &WorkflowSpec) -> Result<Lowered, CompileError> {
    validate_spec(spec)?;
    let mut by_organelle: BTreeMap<String, OrganelleManifest> = BTreeMap::new();
    let mut tools = Vec::new();
    let mut step_receipts = Vec::new();
    for s in &spec.steps {
        let m = by_organelle
            .entry(s.organelle.clone())
            .or_insert_with(|| OrganelleManifest {
                name: s.organelle.clone(),
                caps_provided: vec![],
                caps_required: vec![],
                inputs: vec![],
                outputs: vec![],
                receipt_kinds: vec![],
                zoom: s.zoom,
                quarantine_policy: spec.quarantine_policy,
            });
        // Wave97: contains() dedup was quadratic in caps/kinds per
        // organelle; set-extend then the sort below canonicalizes.
        m.caps_required.extend(s.requires_caps.iter().cloned());
        m.receipt_kinds.extend(s.emits_receipts.iter().cloned());
        m.inputs.push(Port {
            name: format!("{}.in", s.id),
            ty: "envelope".into(),
            content_addressed: true,
        });
        m.outputs.push(Port {
            name: format!("{}.out", s.id),
            ty: "envelope".into(),
            content_addressed: true,
        });
        tools.push(McpToolSchema {
            name: format!("{}.{}", s.organelle, s.id),
            organelle: s.organelle.clone(),
            required_caps: s.requires_caps.clone(),
            input_fields: vec![format!("{}.in", s.id)],
            output_fields: vec![format!("{}.out", s.id)],
        });
        step_receipts.push(StepReceiptTemplate {
            workflow_id: spec.id.clone(),
            step_id: s.id.clone(),
            organelle: s.organelle.clone(),
            receipt_kinds: s.emits_receipts.clone(),
            quarantine_on_err: s.quarantine_on_err,
            zoom: s.zoom,
            dial: spec.dial,
        });
    }
    for m in by_organelle.values_mut() {
        m.caps_provided.sort();
        m.caps_provided.dedup();
        m.caps_required.sort();
        m.caps_required.dedup();
        m.receipt_kinds.sort();
        m.receipt_kinds.dedup();
    }
    Ok(Lowered {
        manifests: by_organelle.into_values().collect(),
        tools,
        step_receipts,
        spec_receipt_id: spec_receipt_id(spec),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lifted {
    pub spec: WorkflowSpec,
    /// Observed edges naming unknown organelles: quarantined, not dropped.
    pub unknown_edges: Vec<(String, String)>,
}

/// Reverse: live manifests + observed receipt edges -> workflow map.
/// Docs cannot lie: only observed edges enter the spec.
pub fn lift(
    workflow_id: &str,
    manifests: &[OrganelleManifest],
    observed_edges: &[(String, String)],
    dial: Dial,
) -> Lifted {
    // Wave132: manifests were copied verbatim — duplicate names
    // minted duplicate step ids, cap.self.certify / bad caps and
    // non-canonical names entered the spec, and duplicate/self/cycle
    // edges were admitted, so the lifted spec failed validate_spec.
    // Invalid/duplicate manifests are quarantined (their edges land
    // in unknown_edges); caps/kinds canonicalized sorted-deduped.
    let mut steps = Vec::new();
    let mut all_caps = BTreeSet::new();
    let mut names: BTreeSet<&str> = BTreeSet::new();
    for m in manifests {
        let caps_ok = m
            .caps_provided
            .iter()
            .chain(m.caps_required.iter())
            .all(|c| valid_cap(c) && c != "cap.self.certify");
        let kinds_ok = m.receipt_kinds.iter().all(|r| canonical_id(r));
        if !canonical_id(&m.name) || !caps_ok || !kinds_ok || !names.insert(m.name.as_str()) {
            continue;
        }
        for c in m.caps_provided.iter().chain(m.caps_required.iter()) {
            all_caps.insert(c.clone());
        }
        let mut requires_caps: Vec<String> = if m.caps_required.is_empty() {
            m.caps_provided.clone()
        } else {
            m.caps_required.clone()
        };
        requires_caps.sort();
        requires_caps.dedup();
        let mut emits_receipts = m.receipt_kinds.clone();
        emits_receipts.sort();
        emits_receipts.dedup();
        steps.push(Step {
            id: m.name.clone(),
            organelle: m.name.clone(),
            role: StepRole::Worker,
            requires_caps,
            emits_receipts,
            quarantine_on_err: m.quarantine_policy == QuarantinePolicy::FailClosed,
            zoom: m.zoom,
        });
    }
    let mut edges: Vec<(String, String)> = Vec::new();
    let mut unknown_edges = Vec::new();
    let mut seen_edges: BTreeSet<&(String, String)> = BTreeSet::new();
    for e in observed_edges {
        let (a, b) = e;
        if a == b || !names.contains(a.as_str()) || !names.contains(b.as_str()) {
            unknown_edges.push(e.clone());
        } else if seen_edges.insert(e) {
            edges.push(e.clone());
        } else {
            unknown_edges.push(e.clone());
        }
    }
    // Cycle quarantine (Kahn): edges among nodes left in a cyclic
    // remainder move to unknown_edges, in observed order.
    {
        let mut indeg: BTreeMap<&str, usize> = names.iter().map(|n| (*n, 0)).collect();
        let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (a, b) in &edges {
            *indeg.get_mut(b.as_str()).unwrap() += 1;
            adj.entry(a.as_str()).or_default().push(b.as_str());
        }
        let mut queue: Vec<&str> = indeg
            .iter()
            .filter(|&(_, &d)| d == 0)
            .map(|(&k, _)| k)
            .collect();
        while let Some(n) = queue.pop() {
            if let Some(next) = adj.get(n) {
                for b in next {
                    let d = indeg.get_mut(b).unwrap();
                    *d -= 1;
                    if *d == 0 {
                        queue.push(b);
                    }
                }
            }
        }
        // Processed nodes end at indegree 0; cyclic remainder > 0.
        let acyclic: BTreeSet<String> = indeg
            .iter()
            .filter(|&(_, &d)| d == 0)
            .map(|(&k, _)| k.to_string())
            .collect();
        drop(adj);
        drop(indeg);
        if acyclic.len() != names.len() {
            let mut kept = Vec::new();
            for e in edges {
                if acyclic.contains(e.0.as_str()) && acyclic.contains(e.1.as_str()) {
                    kept.push(e);
                } else {
                    unknown_edges.push(e);
                }
            }
            edges = kept;
        }
    }
    Lifted {
        spec: WorkflowSpec {
            id: workflow_id.into(),
            zoom: Zoom::L1Organelle,
            dial,
            requires_caps: all_caps.into_iter().collect(),
            quarantine_policy: QuarantinePolicy::FailClosed,
            ratchet_out: None,
            steps,
            edges,
        },
        unknown_edges,
    }
}

// ------------------------------------------------------------- ratchet

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorpusCase {
    /// Content address: sha256 of reproducer bytes.
    pub case_id: Digest32,
    pub crate_name: String,
    pub vector: String,
    pub reproducer: Vec<u8>,
    pub receipt_hash: Digest32,
}

/// Falsification -> corpus ratchet. A killed exploit becomes a permanent,
/// content-addressed test vector; deleting a recorded case blocks merge.
#[derive(Debug, Default, Clone)]
pub struct RatchetCorpus {
    cases: BTreeMap<String, CorpusCase>, // key: hex(case_id)
}

impl RatchetCorpus {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add(
        &mut self,
        crate_name: &str,
        vector: &str,
        reproducer: Vec<u8>,
        receipt_hash: Digest32,
    ) -> Result<Digest32, CompileError> {
        // Wave97: empty reproducer / blank attribution is not a case;
        // re-add with conflicting attribution was silently dropped.
        if reproducer.is_empty() {
            return Err(CompileError::MissingGate("empty_reproducer"));
        }
        if reproducer.len() > 16 * 1024 * 1024 {
            return Err(CompileError::MissingGate("reproducer_too_large"));
        }
        if !canonical_id(crate_name) || !canonical_id(vector) {
            return Err(CompileError::MissingGate("corpus_attribution"));
        }
        let case_id = sha256(&reproducer);
        let key = hex(&case_id);
        if let Some(existing) = self.cases.get(&key) {
            if existing.reproducer != reproducer
                || existing.crate_name != crate_name
                || existing.vector != vector
                || existing.receipt_hash != receipt_hash
            {
                return Err(CompileError::DuplicateCaseConflict(key));
            }
            return Ok(case_id); // idempotent re-add
        }
        self.cases.insert(
            key,
            CorpusCase {
                case_id,
                crate_name: crate_name.into(),
                vector: vector.into(),
                reproducer,
                receipt_hash,
            },
        );
        Ok(case_id)
    }
    pub fn manifest(&self) -> Vec<String> {
        self.cases.keys().cloned().collect()
    }
    pub fn len(&self) -> usize {
        self.cases.len()
    }
    pub fn is_empty(&self) -> bool {
        self.cases.is_empty()
    }
    pub fn get(&self, case_hex: &str) -> Option<&CorpusCase> {
        self.cases.get(case_hex)
    }
    /// Seed-corpus pruning only; regression corpus must never call this
    /// (DualCorpus enforces that boundary).
    pub fn prune_except(&mut self, keep: &[String]) -> usize {
        let before = self.cases.len();
        self.cases.retain(|k, _| keep.iter().any(|x| x == k));
        before - self.cases.len()
    }
    /// Merge gate: every case a prior manifest recorded must still exist.
    pub fn verify_no_deletion(&self, prior_manifest: &[String]) -> Result<(), CompileError> {
        let missing: Vec<String> = prior_manifest
            .iter()
            .filter(|k| !self.cases.contains_key(*k))
            .cloned()
            .collect();
        if missing.is_empty() {
            Ok(())
        } else {
            Err(CompileError::CorpusDeletion(missing))
        }
    }
}

/// Greedy delta-minimization: shrink a reproducer while `still_fails` holds.
/// Deterministic; predicate is the deterministic judge, never a model.
pub fn minimize<F: FnMut(&[u8]) -> bool>(input: &[u8], mut still_fails: F) -> Vec<u8> {
    let mut cur = input.to_vec();
    if !still_fails(&cur) {
        return cur;
    }
    let mut chunk = (cur.len() / 2).max(1);
    while chunk >= 1 {
        let mut i = 0;
        let mut progressed = false;
        while i < cur.len() {
            let end = (i + chunk).min(cur.len());
            let mut cand = cur.clone();
            cand.drain(i..end);
            if !cand.is_empty() && still_fails(&cand) {
                cur = cand;
                progressed = true;
            } else {
                i = end;
            }
        }
        if !progressed {
            if chunk == 1 {
                break;
            }
            chunk = (chunk / 2).max(1);
        }
    }
    cur
}

// ------------------------------------------------------------- zoom

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Projection {
    /// Same receipt id at every zoom — zoom changes view, not identity.
    pub receipt_id: Digest32,
    pub zoom: Zoom,
    pub organelles: Vec<String>,
    /// L0: aggregated organelle edges. L1/L2: step edges.
    pub edges: Vec<(String, String)>,
    /// L0: empty. L1: step ids. L2: step ids + caps (kernel detail).
    pub detail: Vec<String>,
}

pub fn project(spec: &WorkflowSpec, zoom: Zoom) -> Projection {
    let receipt_id = spec_receipt_id(spec);
    let mut organelles: Vec<String> = spec
        .steps
        .iter()
        .map(|s| s.organelle.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    organelles.sort();
    let step_org: BTreeMap<&str, &str> = spec
        .steps
        .iter()
        .map(|s| (s.id.as_str(), s.organelle.as_str()))
        .collect();
    match zoom {
        Zoom::L0Estate => {
            let edges: Vec<(String, String)> = spec
                .edges
                .iter()
                .filter_map(|(a, b)| {
                    Some((
                        step_org.get(a.as_str())?.to_string(),
                        step_org.get(b.as_str())?.to_string(),
                    ))
                })
                .filter(|(a, b)| a != b)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            Projection {
                receipt_id,
                zoom,
                organelles,
                edges,
                detail: vec![],
            }
        }
        Zoom::L1Organelle => Projection {
            receipt_id,
            zoom,
            organelles,
            edges: spec.edges.clone(),
            detail: spec.steps.iter().map(|s| s.id.clone()).collect(),
        },
        Zoom::L2Kernel => Projection {
            receipt_id,
            zoom,
            organelles,
            edges: spec.edges.clone(),
            detail: spec
                .steps
                .iter()
                .map(|s| {
                    format!(
                        "{} caps=[{}] quarantine_on_err={}",
                        s.id,
                        s.requires_caps.join(","),
                        s.quarantine_on_err
                    )
                })
                .collect(),
        },
    }
}

// ------------------------------------------------- distill diamond + debt

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimState {
    Claimed,
    Unverified,
    Proven,
    Disproven,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiamondStage {
    Acquired {
        claim: ClaimState,
        source_hash: Digest32,
    },
    Implemented {
        claim: ClaimState,
        test_receipt: Digest32,
    },
    Distilled {
        rule: String,
        trace_hash: Digest32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DistillDiamond {
    pub id: String,
    pub stage: DiamondStage,
}

impl DistillDiamond {
    pub fn acquire(id: &str, claim: ClaimState, source: &[u8]) -> Self {
        DistillDiamond {
            id: id.into(),
            stage: DiamondStage::Acquired {
                claim,
                source_hash: sha256(source),
            },
        }
    }
    /// Implement gate: a non-zero deterministic test receipt is required.
    pub fn implement(&mut self, test_receipt: Digest32) -> Result<(), CompileError> {
        match self.stage {
            DiamondStage::Acquired { claim, .. } => {
                if test_receipt == [0u8; 32] {
                    return Err(CompileError::MissingGate("test_receipt"));
                }
                self.stage = DiamondStage::Implemented {
                    claim,
                    test_receipt,
                };
                Ok(())
            }
            DiamondStage::Implemented { .. } => Err(CompileError::IllegalTransition {
                from: "implemented",
                to: "implemented",
            }),
            DiamondStage::Distilled { .. } => Err(CompileError::IllegalTransition {
                from: "distilled",
                to: "implemented",
            }),
        }
    }
    /// Distill gate: only a Proven claim compresses into a rule. UNKNOWN,
    /// CLAIMED and UNVERIFIED stay debt — never laundered into an invariant.
    pub fn distill(&mut self, rule: &str, trace: &[u8]) -> Result<(), CompileError> {
        match self.stage {
            DiamondStage::Implemented { claim, .. } => {
                if claim != ClaimState::Proven {
                    return Err(CompileError::MissingGate("proven_claim"));
                }
                self.stage = DiamondStage::Distilled {
                    rule: rule.into(),
                    trace_hash: sha256(trace),
                };
                Ok(())
            }
            DiamondStage::Acquired { .. } => Err(CompileError::IllegalTransition {
                from: "acquired",
                to: "distilled",
            }),
            DiamondStage::Distilled { .. } => Err(CompileError::IllegalTransition {
                from: "distilled",
                to: "distilled",
            }),
        }
    }
}

/// Epistemic debt: what is still propping up claims without proof.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DebtLedger {
    pub unknowns: u64,
    pub unverified_backends: u64,
    pub undistilled: u64,
    pub claimed_unproven: u64,
}

impl DebtLedger {
    pub fn from_diamonds(diamonds: &[DistillDiamond], unverified_backends: u64) -> Self {
        let mut d = DebtLedger {
            unverified_backends,
            ..Default::default()
        };
        for dm in diamonds {
            match dm.stage {
                DiamondStage::Acquired { claim, .. } | DiamondStage::Implemented { claim, .. } => {
                    d.undistilled += 1;
                    match claim {
                        ClaimState::Unknown => d.unknowns += 1,
                        ClaimState::Claimed | ClaimState::Unverified => d.claimed_unproven += 1,
                        _ => {}
                    }
                }
                DiamondStage::Distilled { .. } => {}
            }
        }
        d
    }
    /// Weighted debt; weights are policy, stated here, not hidden.
    pub fn score(&self) -> u64 {
        self.unknowns
            .saturating_mul(3)
            .saturating_add(self.unverified_backends.saturating_mul(5))
            .saturating_add(self.undistilled)
            .saturating_add(self.claimed_unproven.saturating_mul(2))
    }
}

// ------------------------------------------------------------- drift

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeStamp {
    Proven,
    Partial,
    Unwired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriftRow {
    pub from: String,
    pub to: String,
    pub stamp: EdgeStamp,
}

/// Claim vs wire: an edge is Proven only if the wire (actual deps/observed
/// receipts) carries it; claimed-but-absent is Unwired; wire-but-unclaimed
/// is Partial (real, undocumented).
pub fn drift_reconcile(claimed: &[(String, String)], wire: &[(String, String)]) -> Vec<DriftRow> {
    let claimed_set: BTreeSet<&(String, String)> = claimed.iter().collect();
    let wire_set: BTreeSet<&(String, String)> = wire.iter().collect();
    let mut rows = Vec::new();
    for e in &claimed_set {
        rows.push(DriftRow {
            from: e.0.clone(),
            to: e.1.clone(),
            stamp: if wire_set.contains(e) {
                EdgeStamp::Proven
            } else {
                EdgeStamp::Unwired
            },
        });
    }
    for e in &wire_set {
        if !claimed_set.contains(e) {
            rows.push(DriftRow {
                from: e.0.clone(),
                to: e.1.clone(),
                stamp: EdgeStamp::Partial,
            });
        }
    }
    rows.sort_by(|a, b| (&a.from, &a.to).cmp(&(&b.from, &b.to)));
    rows
}

/// Parse `name = { path = "..." }` / `name = "x"` lines under [dependencies]
/// of a Cargo.toml into wire edges (crate -> dep). Deliberately small:
/// full TOML parsing is a crate's job; this is the offline drift probe.
pub fn cargo_wire_edges(crate_name: &str, cargo_toml: &str) -> Vec<(String, String)> {
    // Wave132: only bare `name = ...` lines under exactly
    // [dependencies] were seen — [dependencies.foo] tables, dotted
    // keys, quoted keys, package renames and trailing header
    // comments were missed/misnamed, and multiline inline tables
    // minted false deps from continuation lines. Dev/build deps
    // stay excluded; duplicates deduped in first-seen order.
    fn unquote(s: &str) -> &str {
        let s = s.trim();
        s.strip_prefix('"')
            .and_then(|x| x.strip_suffix('"'))
            .or_else(|| s.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
            .unwrap_or(s)
    }
    fn package_rename(value: &str) -> Option<String> {
        // `package = "real"` as an inline-table key, not a substring
        // of some other value.
        let mut rest = value;
        while let Some(pos) = rest.find("package") {
            let before_ok = rest[..pos].trim_end().ends_with(['{', ',']);
            let after = rest[pos + "package".len()..].trim_start();
            if before_ok && let Some(v) = after.strip_prefix('=') {
                let v = v.trim_start();
                if let Some(q) = v.chars().next().filter(|c| *c == '"' || *c == '\'')
                    && let Some(end) = v[1..].find(q)
                {
                    return Some(v[1..1 + end].to_string());
                }
            }
            rest = &rest[pos + "package".len()..];
        }
        None
    }
    let mut out: Vec<(String, String)> = Vec::new();
    let push_dep = |out: &mut Vec<(String, String)>, dep: String| {
        if !dep.is_empty() && !out.iter().any(|(_, d)| *d == dep) {
            out.push((crate_name.to_string(), dep));
        }
    };
    #[derive(PartialEq)]
    enum Section {
        Other,
        Deps,
        DepTable(usize), // index into out for package rename
    }
    let mut section = Section::Other;
    let mut brace_depth: i64 = 0;
    for line in cargo_toml.lines() {
        let t = line.trim();
        if brace_depth > 0 {
            brace_depth += t.matches('{').count() as i64 - t.matches('}').count() as i64;
            continue;
        }
        if t.starts_with('[') && !t.starts_with("[[") {
            let inner = t.split(']').next().unwrap_or("").trim_start_matches('[');
            let parts: Vec<&str> = inner.split('.').map(|p| unquote(p.trim())).collect();
            section = match parts.as_slice() {
                ["dependencies"] => Section::Deps,
                ["dependencies", name] => {
                    push_dep(&mut out, name.to_string());
                    Section::DepTable(out.len().saturating_sub(1))
                }
                _ => Section::Other,
            };
            continue;
        }
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let Some((key, value)) = t.split_once('=') else {
            continue;
        };
        match &section {
            Section::Deps => {
                brace_depth = value.matches('{').count() as i64 - value.matches('}').count() as i64;
                let dep = package_rename(value).unwrap_or_else(|| {
                    unquote(key.trim().split('.').next().unwrap_or("")).to_string()
                });
                push_dep(&mut out, dep);
            }
            Section::DepTable(idx) => {
                if unquote(key.trim()) == "package" {
                    let real = unquote(value.trim()).to_string();
                    if !real.is_empty() && *idx < out.len() {
                        out[*idx].1 = real;
                    }
                }
            }
            Section::Other => {}
        }
    }
    out
}

// ------------------------------------------- DialPresetV1: data + evaluator

/// Validator floors. Tighten-only: mins may rise, maxes may fall; any
/// loosening attempt is an error, never a silent edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValidatorFloors {
    pub min_distill_pct: u8,
    pub min_test_receipts: u32,
    pub min_ratchet_cases: u32,
    pub max_unknowns: u64,
    pub max_unverified_backends: u64,
}

impl ValidatorFloors {
    pub fn tighten(&mut self, next: ValidatorFloors) -> Result<(), CompileError> {
        if next.min_distill_pct < self.min_distill_pct {
            return Err(CompileError::LoosenAttempt {
                field: "min_distill_pct",
            });
        }
        if next.min_test_receipts < self.min_test_receipts {
            return Err(CompileError::LoosenAttempt {
                field: "min_test_receipts",
            });
        }
        if next.min_ratchet_cases < self.min_ratchet_cases {
            return Err(CompileError::LoosenAttempt {
                field: "min_ratchet_cases",
            });
        }
        if next.max_unknowns > self.max_unknowns {
            return Err(CompileError::LoosenAttempt {
                field: "max_unknowns",
            });
        }
        if next.max_unverified_backends > self.max_unverified_backends {
            return Err(CompileError::LoosenAttempt {
                field: "max_unverified_backends",
            });
        }
        *self = next;
        Ok(())
    }
}

/// Budget caps for a run under a preset. Exceeding any cap quarantines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetCaps {
    pub max_depth: u32,
    pub max_calls: u64,
    pub max_wall_ms: u64,
    pub max_tokens: u64,
}

/// Receipt schema identity: canonical field list hashed domain-separated.
/// Zoom and preset never change it; a field change always does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReceiptSchema {
    pub name: &'static str,
    pub version: u32,
    pub fields: &'static [&'static str],
}

impl ReceiptSchema {
    pub fn identity(&self) -> Digest32 {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"muse.receipt-schema.v1\0");
        let mut push = |b: &[u8]| {
            buf.extend_from_slice(&(b.len() as u64).to_le_bytes());
            buf.extend_from_slice(b);
        };
        push(self.name.as_bytes());
        push(&self.version.to_le_bytes());
        for f in self.fields {
            push(f.as_bytes());
        }
        sha256(&buf)
    }
}

pub const RECEIPT_SCHEMA_V1: ReceiptSchema = ReceiptSchema {
    name: "muse.receipt",
    version: 1,
    fields: &[
        "workflow_id",
        "parent_hash",
        "inputs_hash",
        "outputs_hash",
        "verdict",
        "zoom",
        "dial_used",
        "preset_id",
        "schema_identity",
    ],
};

/// One row of the preset table. Presets are DATA: adding a row never
/// changes evaluator code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DialPresetV1 {
    pub id: &'static str,
    pub dial: Dial,
    pub zoom: Zoom,
    pub floors: ValidatorFloors,
    pub caps: BudgetCaps,
    pub required_caps: &'static [&'static str],
    pub schema: ReceiptSchema,
}

const fn floors(
    min_distill_pct: u8,
    min_test_receipts: u32,
    min_ratchet_cases: u32,
    max_unknowns: u64,
    max_unverified_backends: u64,
) -> ValidatorFloors {
    ValidatorFloors {
        min_distill_pct,
        min_test_receipts,
        min_ratchet_cases,
        max_unknowns,
        max_unverified_backends,
    }
}
const fn caps(max_depth: u32, max_calls: u64, max_wall_ms: u64, max_tokens: u64) -> BudgetCaps {
    BudgetCaps {
        max_depth,
        max_calls,
        max_wall_ms,
        max_tokens,
    }
}
const fn dial(acq: u8, imp: u8, dist: u8) -> Dial {
    Dial { acq, imp, dist }
}

/// The 12-row preset table. First four are Zack's named dials verbatim;
/// the rest are workflow-shaped rows (hammer/ratchet/zoom/distill/drift/
/// acquire/implement/ship) over the same evaluator.
pub const PRESETS_V1: [DialPresetV1; 12] = [
    DialPresetV1 {
        id: "scout",
        dial: dial(70, 10, 20),
        zoom: Zoom::L0Estate,
        floors: floors(10, 0, 0, 1000, 10),
        caps: caps(2, 200, 600_000, 2_000_000),
        required_caps: &["cap.acquire.fetch", "cap.ledger.append"],
        schema: RECEIPT_SCHEMA_V1,
    },
    DialPresetV1 {
        id: "forge",
        dial: dial(15, 65, 20),
        zoom: Zoom::L1Organelle,
        floors: floors(10, 1, 1, 100, 2),
        caps: caps(3, 120, 900_000, 1_500_000),
        required_caps: &["cap.hammer.exec", "cap.ledger.append"],
        schema: RECEIPT_SCHEMA_V1,
    },
    DialPresetV1 {
        id: "compress",
        dial: dial(10, 20, 70),
        zoom: Zoom::L1Organelle,
        floors: floors(60, 1, 1, 10, 0),
        caps: caps(2, 60, 600_000, 800_000),
        required_caps: &["cap.distill.rule", "cap.ledger.append"],
        schema: RECEIPT_SCHEMA_V1,
    },
    DialPresetV1 {
        id: "audit",
        dial: dial(30, 15, 55),
        zoom: Zoom::L0Estate,
        floors: floors(40, 1, 0, 50, 1),
        caps: caps(2, 80, 600_000, 1_000_000),
        required_caps: &["cap.drift.reconcile", "cap.ledger.append"],
        schema: RECEIPT_SCHEMA_V1,
    },
    DialPresetV1 {
        id: "hammer",
        dial: dial(10, 70, 20),
        zoom: Zoom::L2Kernel,
        floors: floors(5, 1, 1, 100, 2),
        caps: caps(3, 96, 900_000, 1_200_000),
        required_caps: &["cap.hammer.exec", "cap.ratchet.corpus"],
        schema: RECEIPT_SCHEMA_V1,
    },
    DialPresetV1 {
        id: "ratchet",
        dial: dial(5, 35, 60),
        zoom: Zoom::L2Kernel,
        floors: floors(50, 1, 1, 10, 0),
        caps: caps(1, 20, 300_000, 200_000),
        required_caps: &["cap.ratchet.corpus", "cap.ledger.append"],
        schema: RECEIPT_SCHEMA_V1,
    },
    DialPresetV1 {
        id: "zoom",
        dial: dial(25, 25, 50),
        zoom: Zoom::L0Estate,
        floors: floors(30, 1, 0, 100, 2),
        caps: caps(2, 40, 300_000, 400_000),
        required_caps: &["cap.zoom.project"],
        schema: RECEIPT_SCHEMA_V1,
    },
    DialPresetV1 {
        id: "distill",
        dial: dial(10, 20, 70),
        zoom: Zoom::L1Organelle,
        floors: floors(70, 1, 0, 0, 0),
        caps: caps(1, 30, 300_000, 300_000),
        required_caps: &["cap.distill.rule"],
        schema: RECEIPT_SCHEMA_V1,
    },
    DialPresetV1 {
        id: "drift",
        dial: dial(40, 10, 50),
        zoom: Zoom::L0Estate,
        floors: floors(30, 0, 0, 100, 5),
        caps: caps(1, 40, 300_000, 400_000),
        required_caps: &["cap.drift.reconcile"],
        schema: RECEIPT_SCHEMA_V1,
    },
    DialPresetV1 {
        id: "acquire",
        dial: dial(80, 5, 15),
        zoom: Zoom::L0Estate,
        floors: floors(5, 0, 0, 1000, 10),
        caps: caps(2, 300, 900_000, 3_000_000),
        required_caps: &["cap.acquire.fetch"],
        schema: RECEIPT_SCHEMA_V1,
    },
    DialPresetV1 {
        id: "implement",
        dial: dial(10, 80, 10),
        zoom: Zoom::L2Kernel,
        floors: floors(5, 1, 0, 50, 1),
        caps: caps(2, 60, 900_000, 800_000),
        required_caps: &["cap.implement.slice", "cap.ledger.append"],
        schema: RECEIPT_SCHEMA_V1,
    },
    DialPresetV1 {
        id: "ship",
        dial: dial(5, 25, 70),
        zoom: Zoom::L1Organelle,
        floors: floors(70, 2, 1, 0, 0),
        caps: caps(1, 30, 600_000, 300_000),
        required_caps: &[
            "cap.distill.rule",
            "cap.ratchet.corpus",
            "cap.ledger.append",
        ],
        schema: RECEIPT_SCHEMA_V1,
    },
];

pub fn preset_by_id(id: &str) -> Result<&'static DialPresetV1, CompileError> {
    PRESETS_V1
        .iter()
        .find(|p| p.id == id)
        .ok_or_else(|| CompileError::UnknownPreset(echo(id)))
}

/// Observed run metrics fed to the evaluator. All counts, no vibes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunMetrics {
    pub depth_used: u32,
    pub calls_used: u64,
    pub wall_ms: u64,
    pub tokens_used: u64,
    pub test_receipts: u32,
    pub ratchet_cases: u32,
    pub debt: DebtLedger,
    pub distilled: u64,
    pub total_items: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail,
    Quarantined,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evaluation {
    pub preset_id: &'static str,
    pub verdict: Verdict,
    pub reasons: Vec<String>,
    pub schema_identity: Digest32,
    pub dial_used: Dial,
    pub zoom: Zoom,
}

/// DialPresetV1 evaluator. Order: caps first (breach = Quarantined, the run
/// itself is suspect), then floors (miss = Fail), else Pass. A floor miss
/// never upgrades UNKNOWN debt into a pass, and caps never widen here.
pub fn evaluate_preset(preset: &DialPresetV1, m: &RunMetrics) -> Evaluation {
    let mut reasons = Vec::new();
    let mut quarantined = false;
    let cap_checks: [(&str, u64, u64); 4] = [
        (
            "max_depth",
            preset.caps.max_depth as u64,
            m.depth_used as u64,
        ),
        ("max_calls", preset.caps.max_calls, m.calls_used),
        ("max_wall_ms", preset.caps.max_wall_ms, m.wall_ms),
        ("max_tokens", preset.caps.max_tokens, m.tokens_used),
    ];
    for (name, limit, observed) in cap_checks {
        if observed > limit {
            quarantined = true;
            reasons.push(format!("cap {name} exceeded: {observed} > {limit}"));
        }
    }
    // Wave97: saturating_mul(100) overflowed before the divide, so
    // distilled == total == u64::MAX scored 1%; exact u128 ratio.
    let distill_pct = if m.total_items == 0 {
        0
    } else {
        ((m.distilled as u128 * 100) / m.total_items as u128).min(100) as u8
    };
    let f = &preset.floors;
    let mut floor_miss = false;
    if m.distilled > m.total_items {
        // >100% distill is corrupt metrics, not a pass (u8 wrap laundered it).
        floor_miss = true;
        reasons.push(format!(
            "distilled {} > total_items {}",
            m.distilled, m.total_items
        ));
    }
    if distill_pct < f.min_distill_pct {
        floor_miss = true;
        reasons.push(format!(
            "floor min_distill_pct: {distill_pct} < {}",
            f.min_distill_pct
        ));
    }
    if m.test_receipts < f.min_test_receipts {
        floor_miss = true;
        reasons.push(format!(
            "floor min_test_receipts: {} < {}",
            m.test_receipts, f.min_test_receipts
        ));
    }
    if m.ratchet_cases < f.min_ratchet_cases {
        floor_miss = true;
        reasons.push(format!(
            "floor min_ratchet_cases: {} < {}",
            m.ratchet_cases, f.min_ratchet_cases
        ));
    }
    if m.debt.unknowns > f.max_unknowns {
        floor_miss = true;
        reasons.push(format!(
            "floor max_unknowns: {} > {}",
            m.debt.unknowns, f.max_unknowns
        ));
    }
    if m.debt.unverified_backends > f.max_unverified_backends {
        floor_miss = true;
        reasons.push(format!(
            "floor max_unverified_backends: {} > {}",
            m.debt.unverified_backends, f.max_unverified_backends
        ));
    }
    let verdict = if quarantined {
        Verdict::Quarantined
    } else if floor_miss {
        Verdict::Fail
    } else {
        Verdict::Pass
    };
    Evaluation {
        preset_id: preset.id,
        verdict,
        reasons,
        schema_identity: preset.schema.identity(),
        dial_used: preset.dial,
        zoom: preset.zoom,
    }
}

/// Split when a workflow has two failure modes; fuse when steps share one
/// atomic boundary. Both preserve the judge pin (validate_spec re-runs).
pub fn split_step(
    spec: &WorkflowSpec,
    step_id: &str,
    a: Step,
    b: Step,
) -> Result<WorkflowSpec, CompileError> {
    let mut out = spec.clone();
    let pos = out
        .steps
        .iter()
        .position(|s| s.id == step_id)
        .ok_or_else(|| CompileError::UnknownEdgeEndpoint(step_id.into()))?;
    out.steps.remove(pos);
    let (a_id, b_id) = (a.id.clone(), b.id.clone());
    out.steps.push(a);
    out.steps.push(b);
    for e in out.edges.iter_mut() {
        if e.1 == step_id {
            e.1 = a_id.clone();
        }
        if e.0 == step_id {
            e.0 = b_id.clone();
        }
    }
    out.edges.push((a_id, b_id));
    validate_spec(&out)?;
    Ok(out)
}

pub fn fuse_steps(
    spec: &WorkflowSpec,
    x: &str,
    y: &str,
    fused: Step,
) -> Result<WorkflowSpec, CompileError> {
    if x == y || !spec.steps.iter().any(|s| s.id == x) {
        return Err(CompileError::UnknownEdgeEndpoint(x.into()));
    }
    if !spec.steps.iter().any(|s| s.id == y) {
        return Err(CompileError::UnknownEdgeEndpoint(y.into()));
    }
    let mut out = spec.clone();
    out.steps.retain(|s| s.id != x && s.id != y);
    let fid = fused.id.clone();
    out.steps.push(fused);
    out.edges
        .retain(|(a, b)| !(a == x && b == y) && !(a == y && b == x));
    for e in out.edges.iter_mut() {
        if e.0 == x || e.0 == y {
            e.0 = fid.clone();
        }
        if e.1 == x || e.1 == y {
            e.1 = fid.clone();
        }
    }
    out.edges.retain(|(a, b)| a != b);
    out.edges.sort();
    out.edges.dedup();
    validate_spec(&out)?;
    Ok(out)
}

// ------------------------------------------- DSSE export adapter (stub)

/// DSSE (Dead Simple Signing Envelope, in-toto) export adapter.
/// Envelope shape and PAE are real and spec-shaped; signing is NOT wired:
/// the unsigned-stub exporter exists only under `cfg(test)`: there is
/// deliberately NO Cargo feature for it, so no profile, feature-unification,
/// or debug-assertions setting can link a stub signer into a shipped
/// artifact. Verification always fails closed until an audited backend
/// lands. Never fake-verify (same rule as Blake3Ed25519 receipts).

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DsseEnvelope {
    // pub(crate): external code cannot forge an envelope struct literal;
    // the only constructor is the cfg(test) unsigned stub exporter.
    pub(crate) payload_type: String,
    pub(crate) payload_b64: String,
    /// (keyid, sig_b64) pairs. The test-only stub exporter emits one
    /// explicitly unsigned entry; production code never constructs one.
    pub(crate) signatures: Vec<(String, String)>,
}

pub fn b64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        out.push(T[(b[0] >> 2) as usize] as char);
        out.push(T[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            T[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[(b[2] & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// PAE(type, body) = "DSSEv1" SP LEN(type) SP type SP LEN(body) SP body.
/// The payload type is inside the signed bytes; no canonical-JSON gamble.
pub fn dsse_pae(payload_type: &str, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"DSSEv1 ");
    out.extend_from_slice(payload_type.len().to_string().as_bytes());
    out.push(b' ');
    out.extend_from_slice(payload_type.as_bytes());
    out.push(b' ');
    out.extend_from_slice(payload.len().to_string().as_bytes());
    out.push(b' ');
    out.extend_from_slice(payload);
    out
}

/// in-toto Statement v1 wrapping a predicate (e.g. SLSA provenance or a
/// muse receipt). Subject is bound by digest, not by name/tag.
pub fn intoto_statement(
    subject_name: &str,
    subject_digest: &Digest32,
    predicate_type: &str,
    predicate_json: &str,
) -> String {
    format!(
        "{{\"_type\":\"https://in-toto.io/Statement/v1\",\"subject\":[{{\"name\":\"{}\",\"digest\":{{\"sha256\":\"{}\"}}}}],\"predicateType\":\"{}\",\"predicate\":{}}}",
        esc(subject_name),
        hex(subject_digest),
        esc(predicate_type),
        predicate_json
    )
}

/// Test-only unsigned exporter. `cfg(test)` only, no feature escape
/// hatch: this symbol cannot exist in any non-test build.
#[cfg(test)]
pub fn export_dsse_stub(payload_type: &str, payload: &[u8]) -> DsseEnvelope {
    DsseEnvelope {
        payload_type: payload_type.into(),
        payload_b64: b64_encode(payload),
        signatures: vec![("UNSIGNED-STUB".into(), String::new())],
    }
}

impl DsseEnvelope {
    pub fn to_json(&self) -> String {
        let sigs: Vec<String> = self
            .signatures
            .iter()
            .map(|(k, s)| format!("{{\"keyid\":\"{}\",\"sig\":\"{}\"}}", esc(k), esc(s)))
            .collect();
        format!(
            "{{\"payloadType\":\"{}\",\"payload\":\"{}\",\"signatures\":[{}]}}",
            esc(&self.payload_type),
            self.payload_b64,
            sigs.join(",")
        )
    }
    /// Fail-closed until an audited signer/verifier backend is wired.
    pub fn verify_stub(&self) -> Result<(), CompileError> {
        Err(CompileError::MissingGate("dsse_signer_backend"))
    }
}

// ------------------------------------------- pause / reset run semantics

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Running,
    Paused,
    Quarantined,
    Completed,
}

/// Pause/reset semantics, Temporal-shaped but estate-ruled:
/// - Pause holds the run in place: no new calls recorded, state/metrics/
///   receipt head preserved, reason recorded (Temporal Workflow Pause:
///   no new tasks dispatched, in-flight may finish, state not lost).
/// - Reset terminates the current epoch and starts a new one with cleared
///   metrics (Temporal Reset: new Run from a chosen point) — BUT tightened
///   validator floors and the ratchet corpus SURVIVE reset. Reset is never
///   a way to loosen a floor or shed a regression case.
/// - Resetting a Quarantined run requires explicit judge acknowledgement.
#[derive(Debug, Clone)]
pub struct RunControl {
    // Wave132: fields were pub — external code could set
    // state=Running out of Quarantined (bypassing judge ack),
    // loosen floors, or rewind epoch. Private + accessors now;
    // floors change only through tighten_floors.
    state: RunState,
    epoch: u64,
    metrics: RunMetrics,
    floors: ValidatorFloors,
    receipt_head: Digest32,
    last_reason: String,
}

/// Wave132: pause/quarantine/reset reasons were unvalidated
/// (empty/blank/invisible-only/unbounded accepted).
fn valid_reason(reason: &str) -> bool {
    !reason.trim().is_empty()
        && reason.chars().count() <= 256
        && !reason.chars().any(|c| c.is_control() || is_invisible(c))
}

impl RunControl {
    pub fn new(floors: ValidatorFloors) -> Self {
        RunControl {
            state: RunState::Running,
            epoch: 0,
            metrics: RunMetrics::default(),
            floors,
            receipt_head: [0u8; 32],
            last_reason: String::new(),
        }
    }
    pub fn state(&self) -> RunState {
        self.state
    }
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    pub fn metrics(&self) -> &RunMetrics {
        &self.metrics
    }
    pub fn floors(&self) -> &ValidatorFloors {
        &self.floors
    }
    pub fn receipt_head(&self) -> &Digest32 {
        &self.receipt_head
    }
    pub fn last_reason(&self) -> &str {
        &self.last_reason
    }
    pub fn tighten_floors(&mut self, next: ValidatorFloors) -> Result<(), CompileError> {
        self.floors.tighten(next)
    }
    pub fn complete(&mut self) -> Result<(), CompileError> {
        if self.state != RunState::Running {
            return Err(CompileError::IllegalTransition {
                from: "not-running",
                to: "completed",
            });
        }
        self.state = RunState::Completed;
        Ok(())
    }
    pub fn pause(&mut self, reason: &str) -> Result<(), CompileError> {
        if !valid_reason(reason) {
            return Err(CompileError::MissingGate("pause_reason"));
        }
        if self.state != RunState::Running {
            return Err(CompileError::IllegalTransition {
                from: "not-running",
                to: "paused",
            });
        }
        self.state = RunState::Paused;
        self.last_reason = reason.into();
        Ok(())
    }
    pub fn resume(&mut self) -> Result<(), CompileError> {
        if self.state != RunState::Paused {
            return Err(CompileError::IllegalTransition {
                from: "not-paused",
                to: "running",
            });
        }
        self.state = RunState::Running;
        Ok(())
    }
    pub fn record_call(&mut self) -> Result<(), CompileError> {
        if self.state != RunState::Running {
            return Err(CompileError::IllegalTransition {
                from: "not-running",
                to: "record_call",
            });
        }
        self.metrics.calls_used = self
            .metrics
            .calls_used
            .checked_add(1)
            .ok_or(CompileError::MissingGate("calls_overflow"))?;
        Ok(())
    }
    pub fn quarantine(&mut self, reason: &str) -> Result<(), CompileError> {
        if !valid_reason(reason) {
            return Err(CompileError::MissingGate("quarantine_reason"));
        }
        if self.state == RunState::Completed {
            return Err(CompileError::IllegalTransition {
                from: "completed",
                to: "quarantined",
            });
        }
        self.state = RunState::Quarantined;
        self.last_reason = reason.into();
        Ok(())
    }
    pub fn reset(&mut self, reason: &str, judge_ack: bool) -> Result<(), CompileError> {
        if self.state == RunState::Quarantined && !judge_ack {
            return Err(CompileError::MissingGate("judge_ack_reset_quarantined"));
        }
        if !valid_reason(reason) {
            return Err(CompileError::MissingGate("reset_reason"));
        }
        if self.state == RunState::Completed {
            return Err(CompileError::IllegalTransition {
                from: "completed",
                to: "running",
            });
        }
        self.epoch = self
            .epoch
            .checked_add(1)
            .ok_or(CompileError::MissingGate("epoch_overflow"))?;
        self.metrics = RunMetrics::default();
        self.state = RunState::Running;
        self.last_reason = reason.into();
        // floors and receipt_head deliberately preserved.
        Ok(())
    }
}

// ------------------------------------------------------------- dual corpus

/// Dual corpus (ClusterFuzz-shaped): a prunable seed corpus for exploration
/// and a regression corpus that only grows. A minimized seed that still
/// falsifies graduates into regression; regression deletion blocks merge,
/// seed pruning is routine corpus hygiene.
#[derive(Debug, Default, Clone)]
pub struct DualCorpus {
    pub regression: RatchetCorpus,
    pub seeds: RatchetCorpus,
}

impl DualCorpus {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn add_seed(
        &mut self,
        crate_name: &str,
        vector: &str,
        reproducer: Vec<u8>,
        receipt: Digest32,
    ) -> Result<Digest32, CompileError> {
        self.seeds.add(crate_name, vector, reproducer, receipt)
    }
    pub fn add_regression(
        &mut self,
        crate_name: &str,
        vector: &str,
        reproducer: Vec<u8>,
        receipt: Digest32,
    ) -> Result<Digest32, CompileError> {
        self.regression.add(crate_name, vector, reproducer, receipt)
    }
    /// Graduate a seed into regression (same content address; seed copy
    /// remains until pruned, regression copy is permanent).
    pub fn graduate(&mut self, seed_case_hex: &str) -> Result<Digest32, CompileError> {
        let case =
            self.seeds.get(seed_case_hex).cloned().ok_or_else(|| {
                CompileError::UnknownPreset(format!("seed {}", echo(seed_case_hex)))
            })?;
        self.regression.add(
            &case.crate_name,
            &case.vector,
            case.reproducer,
            case.receipt_hash,
        )
    }
    pub fn prune_seeds(&mut self, keep: &[String]) -> usize {
        self.seeds.prune_except(keep)
    }
    pub fn verify_merge_gate(
        &self,
        prior_regression_manifest: &[String],
    ) -> Result<(), CompileError> {
        self.regression
            .verify_no_deletion(prior_regression_manifest)
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    fn step(id: &str, org: &str, caps: &[&str]) -> Step {
        Step {
            id: id.into(),
            organelle: org.into(),
            role: StepRole::Worker,
            requires_caps: caps.iter().map(|c| c.to_string()).collect(),
            emits_receipts: vec!["step.done".into()],
            quarantine_on_err: true,
            zoom: Zoom::L1Organelle,
        }
    }

    fn demo_spec() -> WorkflowSpec {
        WorkflowSpec {
            id: "wf.hammer.ratchet".into(),
            zoom: Zoom::L1Organelle,
            dial: Dial::FORGE,
            requires_caps: vec!["cap.hammer.exec".into(), "cap.ledger.append".into()],
            quarantine_policy: QuarantinePolicy::FailClosed,
            ratchet_out: Some("corpus/receipt-keys".into()),
            steps: vec![
                step("attack", "nim-hammer", &["cap.hammer.exec"]),
                step(
                    "gate",
                    "receipt-keys",
                    &["cap.crypto.verify", "cap.ledger.append"],
                ),
                step("freeze", "ratchet", &["cap.ratchet.corpus"]),
            ],
            edges: vec![
                ("attack".into(), "gate".into()),
                ("gate".into(), "freeze".into()),
            ],
        }
    }

    #[test]
    fn lower_lift_roundtrip_preserves_caps_and_edges() {
        let spec = demo_spec();
        let lowered = lower(&spec).unwrap();
        assert_eq!(lowered.manifests.len(), 3);
        assert_eq!(lowered.tools.len(), 3);
        assert!(lowered.tools[0].to_json().contains("\"required_caps\""));
        let observed: Vec<(String, String)> = vec![
            ("nim-hammer".into(), "receipt-keys".into()),
            ("receipt-keys".into(), "ratchet".into()),
            ("ghost".into(), "ratchet".into()),
        ];
        let lifted = lift("wf.lifted", &lowered.manifests, &observed, Dial::FORGE);
        assert_eq!(lifted.unknown_edges.len(), 1); // quarantined, not dropped
        assert_eq!(lifted.spec.edges.len(), 2);
        for c in ["cap.hammer.exec", "cap.crypto.verify", "cap.ratchet.corpus"] {
            assert!(
                lifted.spec.requires_caps.iter().any(|x| x == c),
                "lost cap {c}"
            );
        }
        // Lifted spec itself lowers cleanly (round-trip closes).
        lower(&lifted.spec).unwrap();
    }

    #[test]
    fn judge_inside_and_self_certify_rejected() {
        let mut spec = demo_spec();
        spec.steps[0].role = StepRole::Judge;
        assert!(matches!(
            lower(&spec),
            Err(CompileError::JudgeInsideGraph(_))
        ));
        let mut spec = demo_spec();
        spec.steps[0].requires_caps.push("cap.self.certify".into());
        assert!(matches!(lower(&spec), Err(CompileError::SelfCertify(_))));
    }

    #[test]
    fn cycle_dup_badcap_traversal_rejected() {
        let mut spec = demo_spec();
        spec.edges.push(("freeze".into(), "attack".into()));
        assert_eq!(lower(&spec), Err(CompileError::CycleDetected));
        let mut spec = demo_spec();
        spec.steps.push(step("attack", "x", &[]));
        assert!(matches!(lower(&spec), Err(CompileError::DuplicateStep(_))));
        let mut spec = demo_spec();
        spec.steps[0].requires_caps = vec!["hammer.exec".into()];
        assert!(matches!(lower(&spec), Err(CompileError::BadCap(_))));
        let mut spec = demo_spec();
        spec.ratchet_out = Some("../escape".into());
        assert!(matches!(lower(&spec), Err(CompileError::BadRatchetPath(_))));
    }

    #[test]
    fn ratchet_content_addressed_and_deletion_blocks() {
        let mut corpus = RatchetCorpus::new();
        let id = corpus
            .add(
                "receipt-keys",
                "replay-nonce",
                b"bad-envelope".to_vec(),
                [7u8; 32],
            )
            .unwrap();
        assert_eq!(id, sha256(b"bad-envelope"));
        // Idempotent re-add.
        corpus
            .add(
                "receipt-keys",
                "replay-nonce",
                b"bad-envelope".to_vec(),
                [7u8; 32],
            )
            .unwrap();
        assert_eq!(corpus.len(), 1);
        let manifest = corpus.manifest();
        corpus.verify_no_deletion(&manifest).unwrap();
        let empty = RatchetCorpus::new();
        assert!(matches!(
            empty.verify_no_deletion(&manifest),
            Err(CompileError::CorpusDeletion(m)) if m.len() == 1
        ));
    }

    #[test]
    fn minimize_shrinks_to_kernel() {
        let input = b"xxxxxxxxNEEDLExxxxxxxx".to_vec();
        let out = minimize(&input, |c| c.windows(6).any(|w| w == b"NEEDLE"));
        assert_eq!(out, b"NEEDLE".to_vec());
    }

    #[test]
    fn zoom_projection_same_receipt_id() {
        let spec = demo_spec();
        let ids: Vec<Digest32> = [Zoom::L0Estate, Zoom::L1Organelle, Zoom::L2Kernel]
            .iter()
            .map(|&z| project(&spec, z).receipt_id)
            .collect();
        assert!(ids.windows(2).all(|w| w[0] == w[1]));
        assert_eq!(project(&spec, Zoom::L0Estate).detail.len(), 0);
        assert_eq!(project(&spec, Zoom::L0Estate).edges.len(), 2);
        assert!(project(&spec, Zoom::L2Kernel).detail[0].contains("caps="));
        assert_eq!(Zoom::from_dial_word("micro"), Some(Zoom::L2Kernel));
    }

    #[test]
    fn distill_diamond_gates_and_debt() {
        let mut d = DistillDiamond::acquire("blake3-backend", ClaimState::Unverified, b"spec");
        assert!(d.distill("rule", b"trace").is_err()); // skip implement
        assert!(d.implement([0u8; 32]).is_err()); // zero receipt
        d.implement([9u8; 32]).unwrap();
        assert_eq!(
            d.distill("rule", b"trace"),
            Err(CompileError::MissingGate("proven_claim"))
        );
        let mut p = DistillDiamond::acquire("storm-gate", ClaimState::Proven, b"spec");
        p.implement([9u8; 32]).unwrap();
        p.distill("poison never AllowFast", b"trace").unwrap();
        let debt = DebtLedger::from_diamonds(&[d, p], 1);
        assert_eq!(debt.undistilled, 1);
        assert_eq!(debt.claimed_unproven, 1);
        assert_eq!(debt.score(), 5 + 1 + 2);
    }

    #[test]
    fn drift_stamps_and_cargo_wire() {
        let claimed = vec![("a".into(), "b".into()), ("a".into(), "ghost".into())];
        let wire = vec![("a".into(), "b".into()), ("a".into(), "real".into())];
        let rows = drift_reconcile(&claimed, &wire);
        let stamp = |to: &str| rows.iter().find(|r| r.to == to).unwrap().stamp;
        assert_eq!(stamp("b"), EdgeStamp::Proven);
        assert_eq!(stamp("ghost"), EdgeStamp::Unwired);
        assert_eq!(stamp("real"), EdgeStamp::Partial);
        let toml = "[package]\nname=\"x\"\n[dependencies]\nreceipt-choke = { path = \"../rc\" }\n# comment\n";
        assert_eq!(
            cargo_wire_edges("workflow-organelle", toml),
            vec![(
                "workflow-organelle".to_string(),
                "receipt-choke".to_string()
            )]
        );
    }

    #[test]
    fn preset_table_is_12_rows_data() {
        assert_eq!(PRESETS_V1.len(), 12);
        let mut ids = BTreeSet::new();
        for p in &PRESETS_V1 {
            assert!(ids.insert(p.id), "dup preset {}", p.id);
            Dial::new(p.dial.acq, p.dial.imp, p.dial.dist).unwrap();
            for c in p.required_caps {
                assert!(valid_cap(c), "bad cap {c} in {}", p.id);
            }
        }
        // Zack's four named dials verbatim.
        assert_eq!(preset_by_id("scout").unwrap().dial, Dial::SCOUT);
        assert_eq!(preset_by_id("forge").unwrap().dial, Dial::FORGE);
        assert_eq!(preset_by_id("compress").unwrap().dial, Dial::COMPRESS);
        assert_eq!(preset_by_id("audit").unwrap().dial, Dial::AUDIT);
        assert!(preset_by_id("nope").is_err());
    }

    #[test]
    fn floors_tighten_never_loosen() {
        let mut f = preset_by_id("forge").unwrap().floors;
        let mut tighter = f;
        tighter.min_test_receipts += 1;
        tighter.max_unknowns = 0;
        f.tighten(tighter).unwrap();
        let mut looser = f;
        looser.max_unknowns += 1;
        assert_eq!(
            f.tighten(looser),
            Err(CompileError::LoosenAttempt {
                field: "max_unknowns"
            })
        );
        let mut looser2 = f;
        looser2.min_distill_pct -= 1;
        assert!(f.tighten(looser2).is_err());
    }

    #[test]
    fn evaluator_caps_quarantine_floors_fail() {
        let forge = preset_by_id("forge").unwrap();
        let good = RunMetrics {
            depth_used: 3,
            calls_used: 50,
            wall_ms: 1000,
            tokens_used: 1000,
            test_receipts: 1,
            ratchet_cases: 1,
            debt: DebtLedger::default(),
            distilled: 50,
            total_items: 100,
        };
        assert_eq!(evaluate_preset(forge, &good).verdict, Verdict::Pass);
        let mut over_cap = good;
        over_cap.calls_used = forge.caps.max_calls + 1;
        let ev = evaluate_preset(forge, &over_cap);
        assert_eq!(ev.verdict, Verdict::Quarantined);
        assert!(ev.reasons[0].contains("max_calls"));
        let mut floor_miss = good;
        floor_miss.test_receipts = 0;
        assert_eq!(evaluate_preset(forge, &floor_miss).verdict, Verdict::Fail);
        // Ship preset: any unknown debt fails the floor.
        let ship = preset_by_id("ship").unwrap();
        let mut m = good;
        m.depth_used = 1; // within ship caps, so the floor decides
        m.calls_used = 10;
        m.debt.unknowns = 1;
        m.test_receipts = 2;
        m.distilled = 90;
        assert_eq!(evaluate_preset(ship, &m).verdict, Verdict::Fail);
    }

    #[test]
    fn receipt_schema_identity_stable_and_sensitive() {
        let a = RECEIPT_SCHEMA_V1.identity();
        // Same identity across every preset/zoom in the table.
        for p in &PRESETS_V1 {
            assert_eq!(p.schema.identity(), a);
        }
        let changed = ReceiptSchema {
            version: 2,
            ..RECEIPT_SCHEMA_V1
        };
        assert_ne!(changed.identity(), a);
        let reordered = ReceiptSchema {
            fields: &[
                "parent_hash",
                "workflow_id",
                "inputs_hash",
                "outputs_hash",
                "verdict",
                "zoom",
                "dial_used",
                "preset_id",
                "schema_identity",
            ],
            ..RECEIPT_SCHEMA_V1
        };
        assert_ne!(reordered.identity(), a);
    }

    #[test]
    fn split_fuse_preserve_validation() {
        let spec = demo_spec();
        let split = split_step(
            &spec,
            "gate",
            step("gate-a", "receipt-keys", &["cap.crypto.verify"]),
            step("gate-b", "receipt-keys", &["cap.ledger.append"]),
        )
        .unwrap();
        lower(&split).unwrap();
        let fused = fuse_steps(
            &spec,
            "gate",
            "freeze",
            step("gate-freeze", "receipt-keys", &["cap.ledger.append"]),
        )
        .unwrap();
        lower(&fused).unwrap();
        assert_eq!(fused.steps.len(), 2);
    }

    #[test]
    fn dsse_stub_unsigned_and_pae_shape() {
        assert_eq!(b64_encode(b"hello"), "aGVsbG8=");
        assert_eq!(b64_encode(b"h"), "aA==");
        let pae = dsse_pae("application/vnd.in-toto+json", b"{}");
        assert_eq!(pae, b"DSSEv1 28 application/vnd.in-toto+json 2 {}".to_vec());
        let stmt = intoto_statement(
            "receipt",
            &[3u8; 32],
            "https://slsa.dev/provenance/v1",
            "{}",
        );
        assert!(stmt.contains("in-toto.io/Statement/v1"));
        let env = export_dsse_stub("application/vnd.in-toto+json", stmt.as_bytes());
        assert_eq!(env.signatures[0].0, "UNSIGNED-STUB");
        assert!(env.to_json().contains("\"payloadType\""));
        assert!(env.verify_stub().is_err()); // fail-closed, never fake-verified
    }

    #[test]
    fn pause_reset_semantics_floors_survive() {
        let forge = preset_by_id("forge").unwrap();
        let mut run = RunControl::new(forge.floors);
        run.record_call().unwrap();
        run.pause("operator hold").unwrap();
        assert!(run.record_call().is_err()); // paused: no new progress
        assert_eq!(run.metrics().calls_used, 1); // state preserved
        run.resume().unwrap();
        run.record_call().unwrap();
        // Tighten floors, then reset: floors must survive.
        let mut tighter = *run.floors();
        tighter.max_unknowns = 0;
        run.tighten_floors(tighter).unwrap();
        run.reset("nondeterminism fixed", false).unwrap();
        assert_eq!(run.epoch(), 1);
        assert_eq!(run.metrics().calls_used, 0);
        assert_eq!(run.floors().max_unknowns, 0);
        // Quarantined reset needs judge ack + reason.
        run.quarantine("cap breach").unwrap();
        assert!(run.reset("retry", false).is_err());
        assert!(run.reset("", true).is_err());
        run.reset("judge reviewed", true).unwrap();
        assert_eq!(run.state(), RunState::Running);
    }

    #[test]
    fn dual_corpus_graduate_and_prune() {
        let mut dual = DualCorpus::new();
        let seed = dual
            .add_seed("receipt-keys", "replay", b"seed-input".to_vec(), [1u8; 32])
            .unwrap();
        let other = dual
            .add_seed("receipt-keys", "noise", b"noise".to_vec(), [2u8; 32])
            .unwrap();
        let graduated = dual.graduate(&hex(&seed)).unwrap();
        assert_eq!(graduated, seed); // same content address
        assert_eq!(dual.regression.len(), 1);
        let manifest = dual.regression.manifest();
        // Pruning seeds never touches regression.
        let pruned = dual.prune_seeds(&[hex(&other)]);
        assert_eq!(pruned, 1);
        assert_eq!(dual.seeds.len(), 1);
        dual.verify_merge_gate(&manifest).unwrap();
        assert!(dual.graduate("deadbeef").is_err());
    }

    #[test]
    fn fuzz_mutated_specs_never_panic() {
        // Deterministic LCG fuzz: mutate caps/edges/roles, lower must
        // return Ok/Err, never panic, and Ok implies judge-free.
        let mut state = 0x9E37_79B9u64;
        let mut next = move || {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (state >> 33) as u32
        };
        for _ in 0..20_000 {
            let mut spec = demo_spec();
            match next() % 5 {
                0 => spec.steps[(next() % 3) as usize].role = StepRole::Judge,
                1 => spec.edges.push((format!("s{}", next() % 5), "gate".into())),
                2 => spec.steps[(next() % 3) as usize]
                    .requires_caps
                    .push(format!("cap.x.{}", next() % 9)),
                3 => {
                    spec.dial = Dial {
                        acq: (next() % 100) as u8,
                        imp: 0,
                        dist: 0,
                    }
                }
                _ => spec.ratchet_out = Some(format!("corpus/{}", next() % 7)),
            }
            if let Ok(lowered) = lower(&spec) {
                assert!(spec.steps.iter().all(|s| s.role == StepRole::Worker));
                assert_eq!(lowered.spec_receipt_id, spec_receipt_id(&spec));
            }
        }
    }
}

// ------------------------------------------------- presets TOML (data only)
/// Owned preset row parsed from presets/presets_v1.toml. Zero-dep strict
/// subset parser: unknown keys, loosened floors, dial!=100, depth/calls
/// out of hard caps all reject. Data can tighten, never loosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetRow {
    pub id: String,
    pub zoom: Zoom,
    pub dial: Dial,
    pub max_depth: u32,
    pub max_calls: u64,
}
pub const HARD_MAX_DEPTH: u32 = 4;
pub const HARD_MAX_CALLS: u64 = 10_000;
/// Wave132: Rust integer parse accepts '+'-sign and leading-zero
/// spellings; preset numbers must be canonical decimal.
fn parse_canonical_u64(v: &str) -> Result<u64, String> {
    if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) || (v.len() > 1 && v.starts_with('0'))
    {
        return Err(format!("bad number {}", echo(v)));
    }
    v.parse().map_err(|_| format!("bad number {}", echo(v)))
}
pub fn parse_presets_toml(text: &str) -> Result<Vec<PresetRow>, String> {
    if text.len() > 4 * 1024 * 1024 {
        return Err("preset toml too large".into());
    }
    let mut rows = Vec::new();
    // Wave97: zoom presence tracked (missing zoom defaulted to L1);
    // strict quoted strings and bracketed dial; bounded error echoes.
    let mut cur: Option<(String, Zoom, Dial, u32, u64, bool)> = None;
    let mut seen_schema = false;
    let mut seen_q = false;
    let mut seen_f = false;
    let mut seen_keys: Vec<String> = Vec::new();
    let flush = |cur: &mut Option<(String, Zoom, Dial, u32, u64, bool)>,
                 rows: &mut Vec<PresetRow>|
     -> Result<(), String> {
        if let Some((id, zoom, dial, md, mc, zoom_seen)) = cur.take() {
            if id.is_empty() {
                return Err("preset id empty".into());
            }
            if !zoom_seen {
                return Err("preset zoom missing".into());
            }
            if dial.acq as u16 + dial.imp as u16 + dial.dist as u16 != 100 {
                return Err("dial missing or !=100".into());
            }
            if md == 0 || md > HARD_MAX_DEPTH {
                return Err(format!("max_depth {md} out of 1..={HARD_MAX_DEPTH}"));
            }
            if mc == 0 || mc > HARD_MAX_CALLS {
                return Err(format!("max_calls {mc} out of bounds"));
            }
            if rows.len() >= 1024 {
                return Err("too many preset rows".into());
            }
            if rows.iter().any(|r: &PresetRow| r.id == id) {
                return Err(format!("duplicate preset {}", echo(&id)));
            }
            rows.push(PresetRow {
                id,
                zoom,
                dial,
                max_depth: md,
                max_calls: mc,
            });
        }
        Ok(())
    };
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line == "[[preset]]" {
            flush(&mut cur, &mut rows)?;
            seen_keys.clear();
            cur = Some((
                String::new(),
                Zoom::L1Organelle,
                Dial {
                    acq: 0,
                    imp: 0,
                    dist: 0,
                },
                0,
                0,
                false,
            ));
            continue;
        }
        let (k, v) = line.split_once('=').ok_or(format!("line {} no =", n + 1))?;
        let (k, v) = (k.trim(), v.trim());
        if seen_keys.iter().any(|x| x == k) {
            return Err(format!("line {} duplicate key {}", n + 1, echo(k)));
        }
        seen_keys.push(k.to_string());
        match (cur.is_some(), k) {
            (false, "schema_version") => {
                if v != "1" {
                    return Err("schema_version must 1".into());
                }
                seen_schema = true;
            }
            (false, "require_quarantine") => {
                if v != "true" {
                    return Err("require_quarantine cannot loosen".into());
                }
                seen_q = true;
            }
            (false, "forbid_self_promote") => {
                if v != "true" {
                    return Err("forbid_self_promote cannot loosen".into());
                }
                seen_f = true;
            }
            (true, "id") => {
                let inner = v
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .filter(|s| !s.contains('"') && canonical_id(s))
                    .ok_or("id must be a quoted canonical string")?;
                cur.as_mut().unwrap().0 = inner.to_string();
            }
            (true, "zoom") => {
                let c = cur.as_mut().unwrap();
                c.5 = true;
                c.1 = match v {
                    "\"L0_estate\"" => Zoom::L0Estate,
                    "\"L1_organelle\"" => Zoom::L1Organelle,
                    "\"L2_kernel\"" => Zoom::L2Kernel,
                    _ => return Err(format!("bad zoom {}", echo(v))),
                };
            }
            (true, "dial") => {
                let inner = v
                    .strip_prefix('[')
                    .and_then(|s| s.strip_suffix(']'))
                    .ok_or("dial must be [a,b,c]")?;
                let nums: Vec<u8> = inner
                    .split(',')
                    .map(|s| {
                        parse_canonical_u64(s.trim())
                            .and_then(|n| u8::try_from(n).map_err(|_| "bad dial".to_string()))
                    })
                    .collect::<Result<_, _>>()?;
                if nums.len() != 3 {
                    return Err("dial needs 3".into());
                }
                cur.as_mut().unwrap().2 =
                    Dial::new(nums[0], nums[1], nums[2]).map_err(|e| format!("{e:?}"))?;
            }
            (true, "max_depth") => {
                cur.as_mut().unwrap().3 = u32::try_from(parse_canonical_u64(v)?)
                    .map_err(|_| "bad max_depth".to_string())?;
            }
            (true, "max_calls") => {
                cur.as_mut().unwrap().4 = parse_canonical_u64(v)?;
            }
            _ => return Err(format!("line {} unknown key {}", n + 1, echo(k))),
        }
    }
    flush(&mut cur, &mut rows)?;
    if !(seen_schema && seen_q && seen_f) {
        return Err("missing schema/quarantine/forbid header".into());
    }
    if rows.is_empty() {
        return Err("no presets".into());
    }
    Ok(rows)
}
#[cfg(test)]
mod preset_toml_tests {
    use super::*;
    const GOOD: &str = "schema_version=1\nrequire_quarantine=true\nforbid_self_promote=true\n[[preset]]\nid=\"forge.hammer\"\nzoom=\"L1_organelle\"\ndial=[15,65,20]\nmax_depth=3\nmax_calls=12\n";
    #[test]
    fn parses_and_rejects_loosening() {
        assert_eq!(parse_presets_toml(GOOD).unwrap().len(), 1);
        assert!(
            parse_presets_toml(
                &GOOD.replace("forbid_self_promote=true", "forbid_self_promote=false")
            )
            .is_err()
        );
        assert!(parse_presets_toml(&GOOD.replace("max_depth=3", "max_depth=99")).is_err());
        assert!(parse_presets_toml(&GOOD.replace("[15,65,20]", "[15,65,21]")).is_err());
        assert!(parse_presets_toml(&GOOD.replace("max_calls=12", "evil=1")).is_err());
    }
}
