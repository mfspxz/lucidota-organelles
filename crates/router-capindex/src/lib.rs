//! router-capindex — the Order 005 decision-2 substrate.
//!
//! Loads the capability registry (`~/workspace/capability-registry/registry.jsonl`,
//! read-only) plus the drafted contracts (`REGISTRY-CONTRACTS-DRAFT.jsonl`) and
//! produces a typed capability index: indexed retrieval by problem class, then
//! typed compatibility checks over the Louisiana type vocabulary.
//!
//! Deterministic end to end: no LLM, no clock, no randomness, no hash-map
//! iteration in any output path. Same inputs -> byte-identical outputs.

/// Membrane adapter (feature `membrane`): registry-row wiring over this library.
#[cfg(feature = "membrane")]
pub mod organelle;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

pub(crate) fn is_invisible_format(c: char) -> bool {
    matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
        | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}

// ---------------------------------------------------------------------------
// Type vocabulary (TYPED-DAG-DESIGN.md): Digest, Receipt, Verdict,
// ErrorRecord, Proposal<T>, Verified<T>, plus primitives. `Unknown` is a
// first-class member: absent knowledge is represented, never papered over.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum TypeExpr {
    Digest,
    Receipt,
    Verdict,
    ErrorRecord,
    Proposal(Box<TypeExpr>),
    Verified(Box<TypeExpr>),
    Text,
    Bytes,
    Bool,
    Int,
    Json,
    Timestamp,
    Unknown,
}

impl TypeExpr {
    /// Parse the canonical string form: `Digest`, `Proposal<Text>`, ...
    pub fn parse(s: &str) -> Result<TypeExpr, String> {
        if s.len() > 1024 {
            return Err("type expression too long".to_string());
        }
        Self::parse_depth(s, 0)
    }
    fn parse_depth(s: &str, depth: usize) -> Result<TypeExpr, String> {
        // Unbounded nesting recursed to stack overflow (wave32).
        if depth > 32 {
            return Err("type expression nested too deeply".to_string());
        }
        // Wave124: canonical spelling only — padded/interior-spaced
        // forms are not the type vocabulary; echoes are bounded.
        for (prefix, ctor) in [("Proposal<", 0u8), ("Verified<", 1u8)] {
            if let Some(rest) = s.strip_prefix(prefix) {
                let inner = rest
                    .strip_suffix('>')
                    .ok_or_else(|| format!("unbalanced type: {}", bounded(s)))?;
                let inner = TypeExpr::parse_depth(inner, depth + 1)?;
                return Ok(if ctor == 0 {
                    TypeExpr::Proposal(Box::new(inner))
                } else {
                    TypeExpr::Verified(Box::new(inner))
                });
            }
        }
        Ok(match s {
            "Digest" => TypeExpr::Digest,
            "Receipt" => TypeExpr::Receipt,
            "Verdict" => TypeExpr::Verdict,
            "ErrorRecord" => TypeExpr::ErrorRecord,
            "Text" => TypeExpr::Text,
            "Bytes" => TypeExpr::Bytes,
            "Bool" => TypeExpr::Bool,
            "Int" => TypeExpr::Int,
            "Json" => TypeExpr::Json,
            "Timestamp" => TypeExpr::Timestamp,
            "Unknown" => TypeExpr::Unknown,
            other => return Err(format!("not in the type vocabulary: {}", bounded(other))),
        })
    }
}

impl fmt::Display for TypeExpr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TypeExpr::Proposal(t) => write!(f, "Proposal<{t}>"),
            TypeExpr::Verified(t) => write!(f, "Verified<{t}>"),
            TypeExpr::Digest => write!(f, "Digest"),
            TypeExpr::Receipt => write!(f, "Receipt"),
            TypeExpr::Verdict => write!(f, "Verdict"),
            TypeExpr::ErrorRecord => write!(f, "ErrorRecord"),
            TypeExpr::Text => write!(f, "Text"),
            TypeExpr::Bytes => write!(f, "Bytes"),
            TypeExpr::Bool => write!(f, "Bool"),
            TypeExpr::Int => write!(f, "Int"),
            TypeExpr::Json => write!(f, "Json"),
            TypeExpr::Timestamp => write!(f, "Timestamp"),
            TypeExpr::Unknown => write!(f, "Unknown"),
        }
    }
}

// ---------------------------------------------------------------------------
// Compatibility. Rules (TYPED-DAG-DESIGN.md SS5/SS7):
//  - exact match feeds;
//  - Verified<T> may feed a plain T target (verification is a property a
//    consumer may ignore; the reverse fabricates verification -> refused);
//  - Proposal<T> is contained: it may be consumed ONLY as a check subject.
//    Proposal<T> -> T is refused; Proposal<T> -> Verified<T> is possible
//    only through a check capability (NeedsCheck), never directly;
//  - no numeric promotion, no string coercions;
//  - Unknown on either side yields Unknown, never Compatible.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Compat {
    /// Producer type cannot feed the consumer type.
    Incompatible,
    /// Compatibility cannot be decided (Unknown involved).
    Unknown,
    /// Feeding is possible only if a check capability discharges
    /// Proposal<T> -> Verified<T> somewhere in the composition.
    NeedsCheck,
    /// Producer feeds the consumer, non-exactly (wrapper stripping).
    Compatible,
    /// Producer type is exactly the consumer type.
    Exact,
}

fn contains_unknown(t: &TypeExpr) -> bool {
    // Iterative: programmatic deep nesting must not overflow the stack.
    let mut stack = vec![t];
    while let Some(x) = stack.pop() {
        match x {
            TypeExpr::Unknown => return true,
            TypeExpr::Proposal(inner) | TypeExpr::Verified(inner) => stack.push(inner),
            _ => {}
        }
    }
    false
}

pub fn can_feed(producer: &TypeExpr, consumer: &TypeExpr) -> Compat {
    // Unknown anywhere yields Unknown, never Exact/NeedsCheck (wave32:
    // Unknown==Unknown was Exact, Proposal<Unknown>->Verified<Unknown>
    // was NeedsCheck, contradicting the stated rule).
    if contains_unknown(producer) || contains_unknown(consumer) {
        return Compat::Unknown;
    }
    if producer == consumer {
        return Compat::Exact;
    }
    // Iterative Verified-stripping (was recursion). Wave124:
    // Verified<X> feeds X whatever X is — Verified<Verified<T>>
    // feeds Verified<T>, Verified<Proposal<T>> feeds Proposal<T>;
    // verification is a property a consumer may ignore.
    let mut producer = producer;
    while let TypeExpr::Verified(t) = producer {
        if t.as_ref() == consumer {
            return Compat::Compatible;
        }
        producer = t;
    }
    match (producer, consumer) {
        // Proposal<T> -> Verified<T>: only via a check capability.
        (TypeExpr::Proposal(p), TypeExpr::Verified(v)) => {
            if p == v {
                Compat::NeedsCheck
            } else {
                Compat::Incompatible
            }
        }
        // Proposal containment: a Proposal feeds nothing else directly.
        (TypeExpr::Proposal(_), _) => Compat::Incompatible,
        // Plain T -> Verified<T> would fabricate verification.
        (_, TypeExpr::Verified(_)) => Compat::Incompatible,
        // Anything -> Proposal is not a feed (Proposal is a source wrapper).
        (_, TypeExpr::Proposal(_)) => Compat::Incompatible,
        _ => Compat::Incompatible,
    }
}

/// Does `cap` act as a check for payload type `t` — i.e. does it consume
/// `Proposal<T>` and produce `Verified<T>` (plus a Verdict)?
pub fn is_check_for(cap: &Capability, t: &TypeExpr) -> bool {
    // Wave124: a check for Unknown discharges nothing.
    if contains_unknown(t) {
        return false;
    }
    let want_in = TypeExpr::Proposal(Box::new(t.clone()));
    let want_out = TypeExpr::Verified(Box::new(t.clone()));
    cap.inputs.iter().any(|p| p.ty == want_in)
        && cap.outputs.iter().any(|p| p.ty == want_out)
        && cap.outputs.iter().any(|p| p.ty == TypeExpr::Verdict)
}

// ---------------------------------------------------------------------------
// Index records.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContractKind {
    /// Typed I/O extracted from a drafted contract (draft: true rows).
    Typed,
    /// Registry carries prose contract text only; typed I/O is UNKNOWN.
    ProseOnly,
    /// No contract anywhere; everything about I/O is UNKNOWN.
    Uncontracted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypedPort {
    pub ty: TypeExpr,
    /// Which contract section + keyword produced this type. Provenance is
    /// part of the record: an extracted type can always be traced back to
    /// the words that justify it.
    pub provenance: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capability {
    pub id: String,
    pub name: String,
    pub state: String,
    pub provider: String,
    pub transport: String,
    pub contract_kind: ContractKind,
    /// False when no typed I/O could be extracted: inputs/outputs are then
    /// empty AND unknown — retrieval grades them Unknown, never Compatible.
    pub io_known: bool,
    pub inputs: Vec<TypedPort>,
    pub outputs: Vec<TypedPort>,
    pub problem_classes: Vec<String>,
    /// The contract's stated failure conditions (draft DOES NOT GUARANTEE
    /// clauses; for prose-only rows, the registry limitations text).
    pub failure_conditions: Vec<String>,
    pub failure_conditions_known: bool,
    /// Index-level cautions: name-vs-behaviour mismatches that a consumer
    /// must see before trusting the capability's name.
    pub cautions: Vec<String>,
    pub registry_contract: Option<String>,
    pub limitations: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coverage {
    pub registry_rows: usize,
    pub unique_ids: usize,
    pub duplicate_rows: usize,
    pub typed: usize,
    pub prose_only: usize,
    pub uncontracted: usize,
    pub io_known: usize,
    pub io_unknown: usize,
    pub with_problem_classes: usize,
    pub without_problem_classes: usize,
    pub with_failure_conditions: usize,
    pub cautioned: usize,
    /// Capabilities whose extracted ports use Proposal<T>/Verified<T>.
    /// Measured, expected 0: the drafted contracts predate the taint
    /// vocabulary, so extraction honestly emits none.
    pub taint_typed: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Index {
    pub capabilities: Vec<Capability>, // sorted by id
    pub coverage: Coverage,
}

impl Index {
    pub fn get(&self, id: &str) -> Option<&Capability> {
        self.capabilities.iter().find(|c| c.id == id)
    }

    /// Check capabilities in the index that can discharge Proposal<T> ->
    /// Verified<T> for payload type `t`.
    pub fn checks_for(&self, t: &TypeExpr) -> Vec<&Capability> {
        self.capabilities
            .iter()
            .filter(|c| is_check_for(c, t))
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Deterministic extraction.
//
// Typed I/O is extracted ONLY from the drafted contracts' INPUTS / OUTPUTS
// sections, by a fixed keyword table over word tokens (camelCase split,
// case-folded). Every extracted type carries provenance (section + keyword).
// Where no keyword fires, no type is emitted and the port set stays UNKNOWN.
// The table never emits Proposal<T>/Verified<T>: the drafted contracts
// predate the taint vocabulary, and inventing taint types from prose verbs
// ("verified", "proposal") would be fabrication, not extraction.
// ---------------------------------------------------------------------------

/// Split text into lowercase word tokens, splitting camelCase and treating
/// every non-alphanumeric byte as a separator.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut prev_lower_or_digit = false;
    for ch in text.chars() {
        // Wave124: fullwidth folds to ASCII and invisible joiners
        // vanish, so extraction sees the word that renders.
        let ch = match ch {
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(ch as u32 - 0xfee0).unwrap_or(ch),
            c if is_invisible_format(c) => continue,
            c => c,
        };
        if ch.is_alphanumeric() {
            if ch.is_uppercase() && prev_lower_or_digit && !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            prev_lower_or_digit = ch.is_lowercase() || ch.is_ascii_digit();
            cur.extend(ch.to_lowercase());
        } else {
            prev_lower_or_digit = false;
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn contains_seq(tokens: &[String], seq: &[&str]) -> bool {
    if seq.is_empty() || seq.len() > tokens.len() {
        return false;
    }
    tokens
        .windows(seq.len())
        .any(|w| w.iter().map(|s| s.as_str()).collect::<Vec<_>>().as_slice() == seq)
}

/// (type, keyword token sequences) — checked in this fixed order; a type is
/// emitted at most once per section, credited to the first keyword that fires.
const TYPE_KEYWORDS: &[(TypeExpr, &[&[&str]])] = &[
    (
        TypeExpr::Digest,
        &[
            &["sha256"],
            &["sha", "256"],
            &["digest"],
            &["content", "hash"],
            &["artifact", "hash"],
            &["hex", "digest"],
        ],
    ),
    (TypeExpr::Receipt, &[&["receipt"]]),
    (
        TypeExpr::Verdict,
        &[&["verdict"], &["valence"], &["ternary"]],
    ),
    (
        TypeExpr::ErrorRecord,
        &[&["error", "record"], &["organelle", "error"]],
    ),
    (TypeExpr::Timestamp, &[&["timestamp"]]),
    (TypeExpr::Bytes, &[&["bytes"]]),
    (TypeExpr::Bool, &[&["bool"], &["boolean"]]),
    (TypeExpr::Int, &[&["usize"], &["integer"]]),
    (TypeExpr::Json, &[&["json"], &["serde", "json"], &["value"]]),
    (TypeExpr::Text, &[&["string"], &["text"]]),
];

fn extract_types(section: &str, section_name: &str) -> Vec<TypedPort> {
    let tokens = tokenize(section);
    let mut ports: Vec<TypedPort> = Vec::new();
    for (ty, seqs) in TYPE_KEYWORDS {
        for seq in *seqs {
            if contains_seq(&tokens, seq) {
                ports.push(TypedPort {
                    ty: ty.clone(),
                    provenance: format!("{section_name}: keyword '{}'", seq.join(" ")),
                });
                break;
            }
        }
    }
    ports
}

/// Problem-class tags: a fixed vocabulary, each tag fired by keyword token
/// sequences over PURPOSE + name + contract text. Tags are retrieval aids
/// (candidate generation), never decisions — documented in README.md.
const TAG_RULES: &[(&str, &[&[&str]])] = &[
    (
        "verification",
        &[&["verdict"], &["verify"], &["verification"], &["epistemic"]],
    ),
    ("signing", &[&["sign"], &["signature"], &["ed25519"]]),
    ("hashing", &[&["hash"], &["sha256"], &["digest"]]),
    (
        "storage",
        &[&["store"], &["storage"], &["cas"], &["kv"], &["sqlite"]],
    ),
    (
        "policy",
        &[&["policy"], &["predicate"], &["quota"], &["breaker"]],
    ),
    (
        "model_inference",
        &[&["model"], &["llm"], &["chat"], &["inference"]],
    ),
    (
        "transport",
        &[&["http"], &["fetch"], &["transport"], &["scrape"]],
    ),
    ("text", &[&["text"], &["template"], &["transform"]]),
    ("graph", &[&["graph"], &["traversal"]]),
    ("lease_queue", &[&["lease"], &["queue"]]),
    ("time", &[&["clock"], &["timestamp"], &["time"]]),
    (
        "credentials",
        &[&["credential"], &["keystore"], &["secret"]],
    ),
    ("notification", &[&["notify"], &["notification"]]),
    ("schema", &[&["schema"], &["validate"], &["validation"]]),
    ("code_analysis", &[&["parse"], &["code", "graph"]]),
    ("payments", &[&["payout"], &["payment"], &["split"]]),
    ("geo", &[&["geo"], &["gtfs"]]),
    ("device", &[&["device"], &["discovery"]]),
    ("ontology", &[&["ontology"], &["terms"]]),
    ("replay", &[&["replay"]]),
    ("manifest", &[&["manifest"], &["declaration"]]),
    ("equivalence", &[&["equivalence"]]),
    ("claims", &[&["claim"], &["reconciler"]]),
    ("entropy", &[&["entropy"], &["csprng"]]),
];

fn extract_tags(text: &str) -> Vec<String> {
    let tokens = tokenize(text);
    let mut tags: Vec<String> = Vec::new();
    for (tag, seqs) in TAG_RULES {
        if seqs.iter().any(|s| contains_seq(&tokens, s)) {
            tags.push((*tag).to_string());
        }
    }
    tags // TAG_RULES order is fixed -> deterministic
}

/// The three name-vs-behaviour mismatches named in REGISTRY-CONTRACTS-NOTES.md
/// (Surprises #1-#3), encoded as index-level cautions. Consume these
/// capabilities at their drafted contract, not their name.
pub const CAUTIONS: &[(&str, &str, &str)] = &[
    (
        "organelle/ref-evidence-gate",
        "NAME-vs-CONTRACT: despite the name, this capability inspects NO evidence. It is a wording linter over claim text (hardcoded regexes/status words); usable only as a narrow anti-overclaim wording check, never as evidence verification.",
        "REGISTRY-CONTRACTS-NOTES.md surprise #1",
    ),
    (
        "organelle/ref-verified-context",
        "NAME-vs-CONTRACT: despite the name, this proves self-consistency, not provenance: the signature is checked against a public key enclosed in the artifact itself, so a self-signed fabrication verifies. Usable only behind an external trust root pinning signer keys.",
        "REGISTRY-CONTRACTS-NOTES.md surprise #2",
    ),
    (
        "organelle/claim-reconciler",
        "NAME-vs-CONTRACT: this capability's own test suite documents live bypasses (defects CR-1..CR-4: self-service open-store, fabricated probe defeating a real claim, per-grant self-attestation refusal). Consume only behind fixes or explicit acceptance of CR-1..CR-4.",
        "REGISTRY-CONTRACTS-NOTES.md surprise #3",
    ),
];

// ---------------------------------------------------------------------------
// Source rows.
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RegistryRow {
    id: String,
    name: Option<String>,
    state: Option<String>,
    provider: Option<String>,
    transport: Option<String>,
    contract: Option<String>,
    limitations: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftRow {
    id: String,
    contract: Option<String>,
}

/// Split a drafted contract into its ` | `-separated sections, keyed by the
/// section header before the first ':'.
fn contract_sections(contract: &str) -> Result<BTreeMap<String, String>, String> {
    let mut map = BTreeMap::new();
    for part in contract.split(" | ") {
        if let Some((k, v)) = part.split_once(':') {
            let key = k.trim().to_string();
            // wave86: duplicate section headers silently overwrote.
            if map.insert(key.clone(), v.trim().to_string()).is_some() {
                return Err(format!("duplicate contract section: {}", bounded(&key)));
            }
        }
    }
    Ok(map)
}

fn split_clauses(section: &str) -> Vec<String> {
    section
        .split("; ")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn read_jsonl<T: for<'de> Deserialize<'de>>(path: &std::path::Path) -> Result<Vec<T>, String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut rows = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        rows.push(
            serde_json::from_str(line)
                .map_err(|e| format!("{} line {}: {e}", path.display(), i + 1))?,
        );
    }
    Ok(rows)
}

/// Build the index from the registry + drafted contracts.
///
/// Registry chain semantics (append-only, hash-chained): rows for one id are
/// successive records; the LAST row wins for scalar fields. The contract is
/// the last NON-EMPTY contract stated for the id — a later row with an empty
/// contract field does not erase a stated contract (writer/reader invariant:
/// recovery must never silently destroy valid evidence). Duplicate rows are
/// counted in coverage, never hidden.
/// Bounded caller-string echo for errors (wave86).
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || is_invisible_format(c) {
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
fn valid_row_id(id: &str) -> bool {
    // wave86: padded/control-char ids were accepted as identities.
    // Wave124: bidi/invisible lookalikes too; cap counts chars.
    !id.is_empty()
        && id.trim() == id
        && id.chars().count() <= 512
        && !id.chars().any(|c| c.is_control() || is_invisible_format(c))
}

pub fn build_index(
    registry_path: &std::path::Path,
    drafts_path: &std::path::Path,
) -> Result<Index, String> {
    let reg_rows: Vec<RegistryRow> = read_jsonl(registry_path)?;
    let draft_rows: Vec<DraftRow> = read_jsonl(drafts_path)?;
    // Blank ids are not identities; an empty draft contract is no
    // contract (was: Typed with unknown I/O); duplicate drafts keep the
    // last NON-EMPTY contract, mirroring the registry chain (wave32).
    for row in &reg_rows {
        if !valid_row_id(&row.id) {
            return Err(format!("invalid registry id: {}", bounded(&row.id)));
        }
    }
    let mut drafts: BTreeMap<String, String> = BTreeMap::new();
    for d in draft_rows {
        if !valid_row_id(&d.id) {
            return Err(format!("invalid draft id: {}", bounded(&d.id)));
        }
        if let Some(c) = d.contract {
            if !c.trim().is_empty() {
                drafts.insert(d.id, c);
            }
        }
    }

    // Fold the chain: last row wins; last non-empty contract kept.
    let raw_rows = reg_rows.len();
    let mut by_id: BTreeMap<String, RegistryRow> = BTreeMap::new();
    let mut contracts: BTreeMap<String, String> = BTreeMap::new();
    for row in &reg_rows {
        if let Some(c) = &row.contract {
            if !c.trim().is_empty() {
                contracts.insert(row.id.clone(), c.clone());
            }
        }
    }
    for row in reg_rows.into_iter() {
        by_id.insert(row.id.clone(), row);
    }

    // wave86: drafts for ids absent from the registry were silently
    // ignored (ghost contracts).
    for id in drafts.keys() {
        if !by_id.contains_key(id) {
            return Err(format!("draft for unknown registry id: {}", bounded(id)));
        }
    }

    let mut coverage = Coverage {
        registry_rows: raw_rows,
        duplicate_rows: raw_rows - by_id.len(),
        ..Coverage::default()
    };

    let mut caps: Vec<Capability> = Vec::new();
    for (id, row) in &by_id {
        let draft = drafts.get(id);
        let (kind, io_known, inputs, outputs, failures, failures_known) = match draft {
            Some(contract) => {
                let secs = contract_sections(contract)?;
                let inputs = secs
                    .get("INPUTS")
                    .map(|s| extract_types(s, "INPUTS"))
                    .unwrap_or_default();
                let outputs = secs
                    .get("OUTPUTS")
                    .map(|s| extract_types(s, "OUTPUTS"))
                    .unwrap_or_default();
                // Wave124: an empty INPUTS/OUTPUTS section states
                // nothing; it is not known I/O.
                let io_known = secs.get("INPUTS").is_some_and(|s| !s.trim().is_empty())
                    && secs.get("OUTPUTS").is_some_and(|s| !s.trim().is_empty());
                let (failures, fk) = match secs.get("DOES NOT GUARANTEE") {
                    Some(s) => (split_clauses(s), true),
                    None => (Vec::new(), false),
                };
                (ContractKind::Typed, io_known, inputs, outputs, failures, fk)
            }
            None => match contracts.get(id) {
                Some(_) => {
                    let (f, fk) = match &row.limitations {
                        Some(l) if !l.trim().is_empty() => (vec![l.clone()], true),
                        _ => (Vec::new(), false),
                    };
                    (
                        ContractKind::ProseOnly,
                        false,
                        Vec::new(),
                        Vec::new(),
                        f,
                        fk,
                    )
                }
                None => {
                    let (f, fk) = match &row.limitations {
                        Some(l) if !l.trim().is_empty() => (vec![l.clone()], true),
                        _ => (Vec::new(), false),
                    };
                    (
                        ContractKind::Uncontracted,
                        false,
                        Vec::new(),
                        Vec::new(),
                        f,
                        fk,
                    )
                }
            },
        };

        let tag_text = format!(
            "{} {} {}",
            row.name.clone().unwrap_or_default(),
            draft.map(|s| s.as_str()).unwrap_or(""),
            contracts.get(id).map(|s| s.as_str()).unwrap_or("")
        );
        let problem_classes = extract_tags(&tag_text);

        let cautions: Vec<String> = CAUTIONS
            .iter()
            .filter(|(cid, _, _)| cid == &id.as_str())
            .map(|(_, text, src)| format!("{text} [source: {src}]"))
            .collect();

        let cap = Capability {
            id: id.clone(),
            name: row.name.clone().unwrap_or_default(),
            state: row.state.clone().unwrap_or_default(),
            provider: row.provider.clone().unwrap_or_default(),
            transport: row.transport.clone().unwrap_or_default(),
            contract_kind: kind,
            io_known,
            inputs,
            outputs,
            problem_classes,
            failure_conditions: failures,
            failure_conditions_known: failures_known,
            cautions,
            registry_contract: contracts.get(id).cloned(),
            limitations: row.limitations.clone(),
        };
        match cap.contract_kind {
            ContractKind::Typed => coverage.typed += 1,
            ContractKind::ProseOnly => coverage.prose_only += 1,
            ContractKind::Uncontracted => coverage.uncontracted += 1,
        }
        if cap.io_known {
            coverage.io_known += 1;
        } else {
            coverage.io_unknown += 1;
        }
        if cap.problem_classes.is_empty() {
            coverage.without_problem_classes += 1;
        } else {
            coverage.with_problem_classes += 1;
        }
        if cap.failure_conditions_known {
            coverage.with_failure_conditions += 1;
        }
        if !cap.cautions.is_empty() {
            coverage.cautioned += 1;
        }
        let taint = cap
            .inputs
            .iter()
            .chain(cap.outputs.iter())
            .any(|p| matches!(p.ty, TypeExpr::Proposal(_) | TypeExpr::Verified(_)));
        if taint {
            coverage.taint_typed += 1;
        }
        caps.push(cap);
    }

    coverage.unique_ids = caps.len();
    Ok(Index {
        capabilities: caps,
        coverage,
    })
}

/// Count raw registry rows (for coverage.registry_rows / duplicate_rows).
pub fn count_registry_rows(registry_path: &std::path::Path) -> Result<usize, String> {
    let text = std::fs::read_to_string(registry_path)
        .map_err(|e| format!("read {}: {e}", registry_path.display()))?;
    Ok(text.lines().filter(|l| !l.trim().is_empty()).count())
}

// ---------------------------------------------------------------------------
// Persistence: SQLite (rusqlite, bundled). Why SQLite and not a JSON blob:
// ROUTER-DESIGN-BRIEF decision 2 specifies an indexed query over
// problem_classes; a B-tree index on (tag) and on (direction, type) is the
// ALGO-INDEX class-1 mechanism (indexed equality lookup). The artifact stays
// queryable by any SQLite client, and retrieval below genuinely runs its
// candidate generation as SQL against these indexes.
// ---------------------------------------------------------------------------

pub fn write_sqlite(index: &Index, path: &std::path::Path) -> Result<(), String> {
    // Validate BEFORE touching the destination: the old code deleted the
    // existing file first, so a failing write destroyed it (wave32).
    {
        let mut seen = std::collections::BTreeSet::new();
        for cap in &index.capabilities {
            if !seen.insert(cap.id.as_str()) {
                return Err(format!("duplicate capability id: {}", bounded(&cap.id)));
            }
        }
    }
    let tmp_path = path.with_file_name(format!(
        ".{}.tmp{}",
        path.file_name().and_then(|s| s.to_str()).unwrap_or("index"),
        std::process::id()
    ));
    let _ = std::fs::remove_file(&tmp_path);
    let result = write_sqlite_inner(index, &tmp_path);
    match result {
        Ok(()) => {
            std::fs::rename(&tmp_path, path).map_err(|e| format!("rename {}: {e}", path.display()))
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_path);
            Err(e)
        }
    }
}

fn write_sqlite_inner(index: &Index, path: &std::path::Path) -> Result<(), String> {
    let mut conn =
        rusqlite::Connection::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    tx.execute_batch(
        "CREATE TABLE capabilities(
            id TEXT PRIMARY KEY, name TEXT, state TEXT, provider TEXT,
            transport TEXT, contract_kind TEXT, io_known INTEGER,
            failure_known INTEGER, registry_contract TEXT, limitations TEXT);
         CREATE TABLE cap_ports(
            id TEXT, direction TEXT, ty TEXT, provenance TEXT,
            PRIMARY KEY(id, direction, ty));
         CREATE INDEX idx_ports_ty ON cap_ports(direction, ty);
         CREATE TABLE cap_tags(id TEXT, tag TEXT, PRIMARY KEY(id, tag));
         CREATE INDEX idx_tags_tag ON cap_tags(tag);
         CREATE TABLE cap_failures(id TEXT, idx INTEGER, clause TEXT,
            PRIMARY KEY(id, idx));
         CREATE TABLE cap_cautions(id TEXT, caution TEXT, source TEXT);
         CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT);",
    )
    .map_err(|e| e.to_string())?;
    for cap in &index.capabilities {
        let kind = match cap.contract_kind {
            ContractKind::Typed => "typed",
            ContractKind::ProseOnly => "prose_only",
            ContractKind::Uncontracted => "uncontracted",
        };
        tx.execute(
            "INSERT INTO capabilities VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            rusqlite::params![
                cap.id,
                cap.name,
                cap.state,
                cap.provider,
                cap.transport,
                kind,
                cap.io_known as i64,
                cap.failure_conditions_known as i64,
                cap.registry_contract,
                cap.limitations
            ],
        )
        .map_err(|e| e.to_string())?;
        for (dir, ports) in [("in", &cap.inputs), ("out", &cap.outputs)] {
            let mut seen_ty = std::collections::BTreeSet::new();
            for p in ports.iter().filter(|p| seen_ty.insert(p.ty.to_string())) {
                tx.execute(
                    "INSERT INTO cap_ports VALUES(?1,?2,?3,?4)",
                    rusqlite::params![cap.id, dir, p.ty.to_string(), p.provenance],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        let mut seen_tag = std::collections::BTreeSet::new();
        for tag in cap.problem_classes.iter().filter(|t| seen_tag.insert(*t)) {
            tx.execute(
                "INSERT INTO cap_tags VALUES(?1,?2)",
                rusqlite::params![cap.id, tag],
            )
            .map_err(|e| e.to_string())?;
        }
        for (i, clause) in cap.failure_conditions.iter().enumerate() {
            tx.execute(
                "INSERT INTO cap_failures VALUES(?1,?2,?3)",
                rusqlite::params![cap.id, i as i64, clause],
            )
            .map_err(|e| e.to_string())?;
        }
        let mut seen_caution = std::collections::BTreeSet::new();
        for caution in cap.cautions.iter().filter(|c| seen_caution.insert(*c)) {
            tx.execute(
                "INSERT INTO cap_cautions VALUES(?1,?2,'')",
                rusqlite::params![cap.id, caution],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    let cov = serde_json::to_string(&index.coverage).map_err(|e| e.to_string())?;
    tx.execute(
        "INSERT INTO meta VALUES('coverage', ?1)",
        rusqlite::params![cov],
    )
    .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(())
}

pub fn load_sqlite(path: &std::path::Path) -> Result<Index, String> {
    // Wave124: read-only open — loading a missing db must not
    // create the file it then fails to read.
    let conn =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| format!("open {}: {e}", path.display()))?;
    let cov_json: String = conn
        .query_row("SELECT value FROM meta WHERE key='coverage'", [], |r| {
            r.get(0)
        })
        .map_err(|e| e.to_string())?;
    let coverage: Coverage = serde_json::from_str(&cov_json).map_err(|e| e.to_string())?;

    let mut stmt = conn
        .prepare("SELECT id, name, state, provider, transport, contract_kind, io_known, failure_known, registry_contract, limitations FROM capabilities ORDER BY id")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, Option<String>>(9)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut caps = Vec::new();
    for row in rows {
        let (
            id,
            name,
            state,
            provider,
            transport,
            kind,
            io_known,
            fail_known,
            reg_contract,
            limitations,
        ) = row.map_err(|e| e.to_string())?;
        let ports = |dir: &str| -> Result<Vec<TypedPort>, String> {
            let mut s = conn
                .prepare(
                    "SELECT ty, provenance FROM cap_ports WHERE id=?1 AND direction=?2 ORDER BY ty",
                )
                .map_err(|e| e.to_string())?;
            let ps = s
                .query_map(rusqlite::params![id, dir], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .map_err(|e| e.to_string())?;
            let mut v = Vec::new();
            for p in ps {
                let (ty, prov) = p.map_err(|e| e.to_string())?;
                v.push(TypedPort {
                    ty: TypeExpr::parse(&ty).map_err(|e| e.to_string())?,
                    provenance: prov,
                });
            }
            Ok(v)
        };
        let mut ts = conn
            .prepare("SELECT tag FROM cap_tags WHERE id=?1 ORDER BY tag")
            .map_err(|e| e.to_string())?;
        let tag_rows = ts
            .query_map(rusqlite::params![id], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        let mut tags = Vec::new();
        for t in tag_rows {
            tags.push(t.map_err(|e| e.to_string())?);
        }
        let mut fs = conn
            .prepare("SELECT clause FROM cap_failures WHERE id=?1 ORDER BY idx")
            .map_err(|e| e.to_string())?;
        let fail_rows = fs
            .query_map(rusqlite::params![id], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        let mut failures = Vec::new();
        for f in fail_rows {
            failures.push(f.map_err(|e| e.to_string())?);
        }
        let mut cs = conn
            .prepare("SELECT caution FROM cap_cautions WHERE id=?1 ORDER BY caution")
            .map_err(|e| e.to_string())?;
        let caut_rows = cs
            .query_map(rusqlite::params![id], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        let mut cautions = Vec::new();
        for c in caut_rows {
            cautions.push(c.map_err(|e| e.to_string())?);
        }
        let inputs = ports("in")?;
        let outputs = ports("out")?;
        caps.push(Capability {
            id,
            name,
            state,
            provider,
            transport,
            contract_kind: match kind.as_str() {
                "typed" => ContractKind::Typed,
                "prose_only" => ContractKind::ProseOnly,
                "uncontracted" => ContractKind::Uncontracted,
                other => return Err(format!("unknown contract_kind in db: {}", bounded(other))),
            },
            io_known: match io_known {
                0 => false,
                1 => true,
                other => return Err(format!("invalid io_known in db: {other}")),
            },
            inputs,
            outputs,
            problem_classes: tags,
            failure_conditions: failures,
            failure_conditions_known: match fail_known {
                0 => false,
                1 => true,
                other => return Err(format!("invalid failure_known in db: {other}")),
            },
            cautions,
            registry_contract: reg_contract,
            limitations,
        });
    }
    Ok(Index {
        capabilities: caps,
        coverage,
    })
}

/// Candidate ids for a problem class, via the SQLite tag index — the
/// decision-2 stage-1 shape (indexed retrieval narrows; types decide).
pub fn sql_candidates_by_tag(path: &std::path::Path, tag: &str) -> Result<Vec<String>, String> {
    let conn =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut stmt = conn
        .prepare("SELECT id FROM cap_tags WHERE tag=?1 ORDER BY id")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![tag], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    let mut ids = Vec::new();
    for r in rows {
        ids.push(r.map_err(|e| e.to_string())?);
    }
    Ok(ids)
}

// ---------------------------------------------------------------------------
// Retrieval.
//
// Query: an optional problem class + a required output type + the input
// types the caller can supply. A capability is a candidate iff it carries
// the problem-class tag (when one is given). Each candidate is graded:
//   output grade = best can_feed(output, required) over its outputs
//                  (Unknown when its I/O is unknown);
//   input grade  = worst can_feed(available, input) over its inputs,
//                  considering the best available producer per input
//                  (Unknown when its I/O is unknown).
// Incompatible candidates are excluded; NeedsCheck candidates are returned
// only when a check capability for the payload type exists in the index,
// and are annotated with it.
//
// Ranking is a total order, applied by sort keys (all ascending):
//   1. grade rank: Exact-output before Compatible before NeedsCheck
//      before Unknown;
//   2. cautioned capabilities after uncautioned (same grade);
//   3. registry state evidence rank: proven < reachable < installed
//      < advertised < anything else;
//   4. capability id, lexicographic — the final tiebreak, so the order
//      is total and runs are byte-identical.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Query {
    pub problem_class: Option<String>,
    pub required_output: TypeExpr,
    pub available_inputs: Vec<TypeExpr>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    pub id: String,
    pub output_grade: Compat,
    pub input_grade: Compat,
    pub via_check: Option<String>,
    pub cautioned: bool,
    pub state: String,
}

fn state_rank(state: &str) -> u8 {
    match state {
        "proven" => 0,
        "reachable" => 1,
        "installed" => 2,
        "advertised" => 3,
        _ => 4,
    }
}

fn grade_rank(g: Compat) -> u8 {
    match g {
        Compat::Exact => 0,
        Compat::Compatible => 1,
        Compat::NeedsCheck => 2,
        Compat::Unknown => 3,
        Compat::Incompatible => 4,
    }
}

pub fn retrieve(index: &Index, q: &Query) -> Vec<Hit> {
    let mut hits: Vec<Hit> = Vec::new();
    for cap in &index.capabilities {
        if let Some(class) = &q.problem_class {
            if !cap.problem_classes.iter().any(|t| t == class) {
                continue;
            }
        }
        // Output grade.
        let (out_grade, via_check) = if !cap.io_known {
            (Compat::Unknown, None)
        } else {
            let mut best = Compat::Incompatible;
            let mut check_id: Option<String> = None;
            for p in &cap.outputs {
                let g = can_feed(&p.ty, &q.required_output);
                if grade_rank(g) < grade_rank(best) {
                    best = g;
                }
                if g == Compat::NeedsCheck {
                    if let TypeExpr::Verified(t) = &q.required_output {
                        if let Some(chk) = index.checks_for(t).first() {
                            check_id = Some(chk.id.clone());
                        }
                    }
                }
            }
            (best, check_id)
        };
        if out_grade == Compat::Incompatible {
            continue;
        }
        if out_grade == Compat::NeedsCheck && via_check.is_none() {
            continue; // no check capability in the index can discharge it
        }
        // Input grade: worst input, best available producer per input.
        let in_grade = if !cap.io_known {
            Compat::Unknown
        } else if cap.inputs.is_empty() {
            Compat::Exact
        } else {
            let mut worst = Compat::Exact;
            for p in &cap.inputs {
                let mut best_for_input = Compat::Incompatible;
                for avail in &q.available_inputs {
                    let g = can_feed(avail, &p.ty);
                    if grade_rank(g) < grade_rank(best_for_input) {
                        best_for_input = g;
                    }
                }
                if q.available_inputs.is_empty() {
                    best_for_input = Compat::Unknown;
                }
                if grade_rank(best_for_input) > grade_rank(worst) {
                    worst = best_for_input;
                }
            }
            worst
        };
        if in_grade == Compat::Incompatible {
            continue;
        }
        // Input-side NeedsCheck (available Proposal<T> feeding a
        // Verified<T> input) was returned bare with no check capability
        // required or annotated, unlike the output side (wave32).
        let mut via_check = via_check;
        if in_grade == Compat::NeedsCheck {
            // wave86: EVERY input needing a check must be dischargeable;
            // previously one found check masked another input with none.
            let mut found: Option<String> = None;
            let mut all_discharged = true;
            for p in &cap.inputs {
                if let TypeExpr::Verified(t) = &p.ty {
                    if q.available_inputs
                        .iter()
                        .any(|a| can_feed(a, &p.ty) == Compat::NeedsCheck)
                    {
                        match index.checks_for(t).first() {
                            Some(chk) => {
                                if found.is_none() {
                                    found = Some(chk.id.clone());
                                }
                            }
                            None => all_discharged = false,
                        }
                    }
                }
            }
            match (all_discharged, found) {
                (true, Some(id)) => {
                    if via_check.is_none() {
                        via_check = Some(id);
                    }
                }
                _ => continue,
            }
        }
        hits.push(Hit {
            id: cap.id.clone(),
            output_grade: out_grade,
            input_grade: in_grade,
            via_check,
            cautioned: !cap.cautions.is_empty(),
            state: cap.state.clone(),
        });
    }
    hits.sort_by(|a, b| {
        grade_rank(a.output_grade)
            .cmp(&grade_rank(b.output_grade))
            .then(grade_rank(a.input_grade).cmp(&grade_rank(b.input_grade)))
            .then(a.cautioned.cmp(&b.cautioned))
            .then(state_rank(&a.state).cmp(&state_rank(&b.state)))
            .then(a.id.cmp(&b.id))
    });
    hits
}

// ---------------------------------------------------------------------------
// Canonical dump: a deterministic text form of the whole index. Two builds
// from the same sources must produce byte-identical dumps (SQLite file
// bytes may legitimately differ; the logical content may not).
// ---------------------------------------------------------------------------

fn dump_escape(s: &str) -> String {
    // Field-boundary ambiguity: unescaped |, newline, comma let distinct
    // indexes produce identical dumps (wave32). Wave124: an
    // empty-string entry must not dump as an absent list.
    if s.is_empty() {
        return "\\e".to_string();
    }
    s.replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace(',', "\\,")
}

pub fn canonical_dump(index: &Index) -> String {
    let mut out = String::new();
    let cov = &index.coverage;
    out.push_str(&format!(
        "coverage rows={} unique={} dup={} typed={} prose={} uncontracted={} io_known={} io_unknown={} tagged={} untagged={} failures_known={} cautioned={} taint_typed={}\n",
        cov.registry_rows, cov.unique_ids, cov.duplicate_rows, cov.typed,
        cov.prose_only, cov.uncontracted, cov.io_known, cov.io_unknown,
        cov.with_problem_classes, cov.without_problem_classes,
        cov.with_failure_conditions, cov.cautioned, cov.taint_typed
    ));
    for cap in &index.capabilities {
        let kind = match cap.contract_kind {
            ContractKind::Typed => "typed",
            ContractKind::ProseOnly => "prose_only",
            ContractKind::Uncontracted => "uncontracted",
        };
        // Canonical form: port and tag lists are sorted here so the dump
        // does not depend on extraction order vs storage order.
        // wave86: dump omitted/reduced provider, transport, provenance,
        // failure text, cautions text, contract and limitations, so
        // distinct indexes produced identical dumps.
        let port = |p: &TypedPort| {
            format!(
                "{}:{}",
                dump_escape(&p.ty.to_string()),
                dump_escape(&p.provenance)
            )
        };
        let mut ins: Vec<String> = cap.inputs.iter().map(port).collect();
        let mut outs: Vec<String> = cap.outputs.iter().map(port).collect();
        let mut tags: Vec<String> = cap.problem_classes.iter().map(|t| dump_escape(t)).collect();
        ins.sort();
        ins.dedup();
        outs.sort();
        outs.dedup();
        tags.sort();
        tags.dedup();
        // Wave124: storage dedupes ports/tags/cautions (pinned
        // wave32); the canonical dump dedupes the same lists so a
        // duplicate-bearing index dumps identically to its reload.
        let mut cautions: Vec<String> = cap.cautions.iter().map(|s| dump_escape(s)).collect();
        cautions.sort();
        cautions.dedup();
        let opt = |o: &Option<String>| match o {
            None => "-".to_string(),
            Some(s) => format!("+{}", dump_escape(s)),
        };
        out.push_str(&format!(
            "{}|{}|{}|{}|{}|{}|io={}|in={}|out={}|tags={}|failures_known={}|failures={}|cautions={}|contract={}|limitations={}\n",
            dump_escape(&cap.id),
            kind,
            dump_escape(&cap.state),
            dump_escape(&cap.name),
            dump_escape(&cap.provider),
            dump_escape(&cap.transport),
            cap.io_known as u8,
            ins.join(","),
            outs.join(","),
            tags.join(","),
            cap.failure_conditions_known as u8,
            cap.failure_conditions
                .iter()
                .map(|s| dump_escape(s))
                .collect::<Vec<_>>()
                .join(","),
            cautions.join(","),
            opt(&cap.registry_contract),
            opt(&cap.limitations)
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn type_parse_roundtrip_and_reject() {
        for s in [
            "Digest",
            "Proposal<Receipt>",
            "Verified<Proposal<Text>>",
            "Unknown",
        ] {
            assert_eq!(TypeExpr::parse(s).unwrap().to_string(), s);
        }
        assert!(TypeExpr::parse("Proposal<Receipt").is_err());
        assert!(TypeExpr::parse("Float").is_err());
    }
    #[test]
    fn can_feed_rules() {
        let d = TypeExpr::Digest;
        assert_eq!(can_feed(&d, &d), Compat::Exact);
        assert_eq!(can_feed(&TypeExpr::Unknown, &d), Compat::Unknown);
        let prop = TypeExpr::Proposal(Box::new(d.clone()));
        let ver = TypeExpr::Verified(Box::new(d.clone()));
        assert_eq!(can_feed(&prop, &ver), Compat::NeedsCheck);
        assert_eq!(can_feed(&prop, &d), Compat::Incompatible);
        assert_eq!(can_feed(&d, &ver), Compat::Incompatible);
        assert_eq!(can_feed(&ver, &d), Compat::Compatible);
    }
    #[test]
    fn tokenize_deterministic() {
        assert_eq!(
            tokenize("Hash-Chain, hash chain!"),
            tokenize("hash chain hash-chain")
        );
    }
}
