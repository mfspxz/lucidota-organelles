//! org-033 — Reference organelle: graph-store-query (codon `gs`).
//!
//! Typed triple storage with traversal and temporal query
//! (GAP-08 in the 2026-11-22 decomposition map: five scoped
//! softwares — WRK, EXC, SDX, VAN, MCP — hand-roll graph storage
//! and query today: wreck's graph views, the Exchange's
//! evidence-graph SQLite store, SupDox's manual section graph,
//! VanCan's standalone graph checker, and the MCP graph server's
//! arbitrary-Cypher surface).
//!
//! The doctrine this crate implements is Zack's graph doctrine,
//! and it is enforced in the API, not in documentation:
//!
//! * **Ternary state, always attached.**  Every assertion carries
//!   a [`State`] — `Proven` | `Claimed` | `Unknown` — and a
//!   provenance reference.  There is NO query shape in this crate
//!   that returns a bare fact: every result element is a full
//!   [`Assertion`], state and provenance included.  An `Unknown`
//!   assertion is returned *as* unknown by every query — never
//!   silently dropped, never promoted, never coerced to false or
//!   to absence.  Unknown stays unknown.
//! * **Time is the fourth dimension, and it is data.**  Every
//!   assertion carries a validity interval
//!   (`valid_from_ms` inclusive, `valid_to_ms` exclusive; either
//!   side may be unbounded).  Temporal filtering takes the query
//!   time `T` as an input — the store never reads a clock.
//! * **No invented edges.**  The store contains exactly the
//!   assertions callers put in it.  Traversal follows asserted
//!   edges only, to exactly the depth the caller supplies.
//! * **Stable ids are content hashes.**  An assertion's id is the
//!   sha256 of its canonical content (subject, predicate, object,
//!   state, provenance, validity interval) — never a process-local
//!   hash, never a sequence number.  Same assertion, same id,
//!   every run, every backend.  Node ids follow the typed-traits
//!   rule: `sha256(canonical_json(thing))` (see [`thing_id`]).
//! * **Type vocabulary aligned with typed-traits-v1**
//!   (`~/workspace/coal-harbour-cute-city/typed-traits.json`):
//!   node classes and verbs are the schema's — see [`CLASSES`]
//!   and [`VERBS`].  The store itself accepts any non-empty
//!   predicate string (adopters with their own predicate sets —
//!   the Exchange, the MCP graph server — are not forced into one
//!   domain's verbs); the constants are the shared vocabulary,
//!   and a caller that wants the closed vocabulary enforced can
//!   gate assertion with `ref-policy-gate` (org-029).
//!
//! Storage sits behind the [`Store`] trait.  [`MemoryStore`] is
//! the test/embedded backend; `SqliteStore` (feature `sqlite`,
//! native only) is the durable backend.  All query logic lives in
//! the core over the store's full assertion set, sorted by
//! assertion id, so query results are identical — byte for byte —
//! on every backend and independent of insertion order.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[cfg(feature = "organelle")]
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
#[cfg(feature = "organelle")]
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};

// ---------------------------------------------------------------------
// Type vocabulary, aligned with typed-traits-v1
// (~/workspace/coal-harbour-cute-city/typed-traits.json).
// ---------------------------------------------------------------------

/// Node classes in typed-traits-v1.
pub const CLASSES: &[&str] = &[
    "Authority",
    "Community",
    "Funder",
    "Lease",
    "Operator",
    "Person",
    "Place",
    "Program",
    "Vehicle",
];

/// Verbs (predicates) in typed-traits-v1, in the schema's own
/// snake_case surface form (the compressed triples write
/// `contains`, `located_at`, `authorizes`, `operates`, …).
pub const VERBS: &[&str] = &[
    "does",
    "is_done_to",
    "touches",
    "located_at",
    "authorizes",
    "operates",
    "funds",
    "competes_with",
    "partners_with",
    "contains",
    "permits",
    "requires",
    "supports",
    "finds",
    "opens",
    "decides",
    "endorses",
    "leases",
    "binds",
    "expires",
    "renews",
    "lends",
    "subsidizes",
    "trains",
    "employs",
    "hosts",
    "patrols",
    "moves",
    "carries",
    "represents",
    "endorses_claimed",
];

/// The typed-traits id rule: `sha256(canonical_json(thing))`.
/// Canonical JSON here is serde_json's serialization of a
/// `Value` (object keys sorted — serde_json maps are B-trees
/// without the preserve-order feature), hashed as UTF-8 bytes.
/// Never a process-local hash: the same Thing has the same id
/// in every run.
pub fn thing_id(canonical_thing: &Value) -> Result<String, String> {
    // Wave6: refuse out-of-domain numbers instead of hashing legacy
    // float/u64 bytes (mirrors organelle_manifest::
    // check_canonical_numbers; this crate's pure core cannot link
    // the manifest crate without breaking its zero-host-dep shape).
    // Wave60: iterative + depth/node bounded — the recursive check
    // (and canonical_json below) overflowed the stack on deeply
    // nested values instead of refusing them.
    fn check(v: &Value) -> Result<(), String> {
        // Wave93: node/depth caps but no byte cap — a 2MB string
        // literal hashed and stored unbounded. Count canonical
        // escaped bytes exactly, cap 1MiB.
        fn escaped_len(s: &str) -> usize {
            s.chars()
                .map(|c| match c {
                    '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
                    c if (c as u32) < 0x20 => 6,
                    c => c.len_utf8(),
                })
                .sum()
        }
        let mut stack: Vec<(&Value, usize)> = vec![(v, 0)];
        let (mut nodes, mut bytes) = (0usize, 0usize);
        while let Some((cur, depth)) = stack.pop() {
            nodes += 1;
            if depth > 64 || nodes > 100_000 || bytes > 1_048_576 {
                return Err("canonical: depth/node/byte bounds exceeded".into());
            }
            match cur {
                Value::Number(n) if n.is_f64() => {
                    return Err("canonical: floats are not permitted".into())
                }
                Value::Number(n) if n.as_i64().is_none() => {
                    return Err("canonical: integer outside i64 interop range".into())
                }
                Value::Number(n) => bytes += n.to_string().len(),
                Value::String(s) => bytes += escaped_len(s) + 2,
                Value::Bool(b) => bytes += if *b { 4 } else { 5 },
                Value::Null => bytes += 4,
                Value::Array(a) => {
                    bytes += 2 + a.len().saturating_sub(1);
                    stack.extend(a.iter().map(|x| (x, depth + 1)));
                }
                Value::Object(m) => {
                    bytes += 2 + m.len().saturating_sub(1);
                    for (k, x) in m {
                        bytes += escaped_len(k) + 3;
                        stack.push((x, depth + 1));
                    }
                }
            }
        }
        if bytes > 1_048_576 {
            return Err("canonical: depth/node/byte bounds exceeded".into());
        }
        Ok(())
    }
    check(canonical_thing)?;
    Ok(hex::encode(Sha256::digest(
        canonical_json(canonical_thing).as_bytes(),
    )))
}

/// Canonical JSON: object keys sorted recursively, independent of
/// serde_json's `preserve_order` feature. Feature unification means
/// any crate in a composed build (e.g. ref-truth-store's adversarial
/// dev-dependency) can switch serde_json's Map to insertion order;
/// hashes/bytes derived from plain `to_vec` would then silently
/// change with the build graph. Sorting here makes them stable.
fn canonical_json(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let inner: Vec<String> = keys
                .iter()
                .map(|k| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(k).expect("string key serializes"),
                        canonical_json(&map[*k])
                    )
                })
                .collect();
            format!("{{{}}}", inner.join(","))
        }
        serde_json::Value::Array(items) => {
            let inner: Vec<String> = items.iter().map(canonical_json).collect();
            format!("[{}]", inner.join(","))
        }
        other => other.to_string(),
    }
}

// ---------------------------------------------------------------------
// Core types.
// ---------------------------------------------------------------------

/// Ternary assertion state.  `Unknown` is a first-class value:
/// it is stored, returned, and counted exactly like the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Proven,
    Claimed,
    Unknown,
}

/// One end of a triple.  A subject is always a [`Term::Node`]
/// (enforced at assertion time); an object may be a node or a
/// literal value.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Term {
    Node { id: String },
    Literal { value: Value },
}

/// Wave165: derived Deserialize ignored unknown extra fields on
/// term objects ({"kind":"node","id":"a","note":"x"}).
impl<'de> Deserialize<'de> for Term {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let v = Value::deserialize(deserializer)?;
        let bad = |m: &str| serde::de::Error::custom(m.to_string());
        let obj = v.as_object().ok_or_else(|| bad("term must be an object"))?;
        let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
        keys.sort_unstable();
        match keys.as_slice() {
            ["id", "kind"] if obj["kind"] == "node" => {
                let id = obj["id"]
                    .as_str()
                    .ok_or_else(|| bad("term node id must be a string"))?;
                Ok(Term::Node { id: id.to_string() })
            }
            ["kind", "value"] if obj["kind"] == "literal" => Ok(Term::Literal {
                value: obj["value"].clone(),
            }),
            _ => Err(bad(
                "term keys must be exactly kind+id (node) or kind+value (literal)",
            )),
        }
    }
}

impl Term {
    pub fn node(id: impl Into<String>) -> Self {
        Term::Node { id: id.into() }
    }

    pub fn literal(value: Value) -> Self {
        Term::Literal { value }
    }

    /// The node id, if this term is a node.
    pub fn as_node(&self) -> Option<&str> {
        match self {
            Term::Node { id } => Some(id),
            Term::Literal { .. } => None,
        }
    }
}

/// A declared node (a Thing): id, class, and trait names, per
/// typed-traits-v1.  Declaration is bookkeeping for consumers
/// that type their nodes; assertions do not require the nodes
/// they mention to be declared (the store records what callers
/// assert — it does not invent, and it does not gatekeep).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NodeDecl {
    pub id: String,
    pub class: String,
    pub traits: Vec<String>,
}

/// Wave128: derived Deserialize accepted non-canonical ids and
/// duplicate traits as if store-issued.
impl<'de> Deserialize<'de> for NodeDecl {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            id: String,
            class: String,
            traits: Vec<String>,
        }
        let raw = Raw::deserialize(deserializer)?;
        let mut traits = raw.traits;
        traits.sort();
        let node = NodeDecl {
            id: raw.id,
            class: raw.class,
            traits,
        };
        validate_node_decl(&node).map_err(serde::de::Error::custom)?;
        Ok(node)
    }
}

/// One asserted triple with its state, provenance, and validity
/// interval.  This is the ONLY shape any query in this crate
/// returns — there is no bare-fact projection.
///
/// The `id` is derived: sha256 over the canonical content.
/// Two assertions that differ in state, provenance, or validity
/// are different assertions and coexist; the graph records who
/// asserted what, in which state, on what evidence, for when.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Assertion {
    pub id: String,
    pub subject: Term,
    pub predicate: String,
    pub object: Term,
    pub state: State,
    /// Provenance reference: where this assertion comes from
    /// (a source id, a receipt id, a document span — the
    /// caller's reference vocabulary).  Required, non-empty.
    pub provenance: String,
    /// Validity interval start, epoch milliseconds, inclusive.
    /// `None` = valid from the unbounded past.
    pub valid_from_ms: Option<i64>,
    /// Validity interval end, epoch milliseconds, exclusive.
    /// `None` = valid into the unbounded future.
    pub valid_to_ms: Option<i64>,
}

/// Wave128: derived Deserialize accepted forged ids, literal
/// subjects and unknown fields as if store-issued.
impl<'de> Deserialize<'de> for Assertion {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            id: String,
            subject: Term,
            predicate: String,
            object: Term,
            state: State,
            provenance: String,
            // Wave165: Option fields deserialized missing as null,
            // conflating absent validity with unbounded.
            valid_from_ms: Value,
            valid_to_ms: Value,
        }
        let raw = Raw::deserialize(deserializer)?;
        let parse_valid = |v: &Value, field: &str| -> Result<Option<i64>, D::Error> {
            match v {
                Value::Null => Ok(None),
                _ => v.as_i64().filter(|_| !v.is_f64()).map(Some).ok_or_else(|| {
                    serde::de::Error::custom(format!("{field} must be an integer or null"))
                }),
            }
        };
        let valid_from_ms = parse_valid(&raw.valid_from_ms, "valid_from_ms")?;
        let valid_to_ms = parse_valid(&raw.valid_to_ms, "valid_to_ms")?;
        let rebuilt = Assertion::new(
            raw.subject,
            raw.predicate,
            raw.object,
            raw.state,
            raw.provenance,
            valid_from_ms,
            valid_to_ms,
        )
        .map_err(serde::de::Error::custom)?;
        if raw.id != rebuilt.id {
            return Err(serde::de::Error::custom(
                "assertion id does not match its content hash",
            ));
        }
        Ok(rebuilt)
    }
}

/// Wave60: canonical identity strings — non-empty, unpadded, no
/// controls, bounded. Padded variants (" a" vs "a") were distinct
/// identities for the same thing.
fn is_invisible(c: char) -> bool {
    // Wave128: extended invisible set.
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
        | '\u{202f}' | '\u{205f}' | '\u{3000}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}

/// Wave128: store growth was unbounded on every backend.
pub const MAX_ASSERTIONS: usize = 100_000;
pub const MAX_NODES: usize = 100_000;

fn canonical_identity(field: &str, value: &str) -> Result<(), GraphError> {
    if value.is_empty()
        || value.trim() != value
        || value.chars().count() > 4096
        || value.chars().any(|c| c.is_control() || is_invisible(c))
    {
        return Err(GraphError::Invalid(format!(
            "{field} must be 1..=4096 chars, unpadded, no controls/invisibles"
        )));
    }
    Ok(())
}

impl Assertion {
    /// Build an assertion, deriving its content-hash id.
    /// Validates the doctrine's structural rules: the subject
    /// must be a node, the predicate and provenance must be
    /// non-empty, and a stated interval must not be empty.
    pub fn new(
        subject: Term,
        predicate: impl Into<String>,
        object: Term,
        state: State,
        provenance: impl Into<String>,
        valid_from_ms: Option<i64>,
        valid_to_ms: Option<i64>,
    ) -> Result<Self, GraphError> {
        let predicate = predicate.into();
        let provenance = provenance.into();
        match subject.as_node() {
            None => {
                return Err(GraphError::Invalid(
                    "subject must be a node term; a literal cannot be a subject".to_string(),
                ))
            }
            Some(id) => canonical_identity("subject node id", id)?,
        }
        canonical_identity("predicate", &predicate)?;
        canonical_identity("provenance", &provenance)?;
        // Wave60: object node identities canonical too, and literal
        // objects must be canonical values — a float or >i64 literal
        // previously reached content_id's expect() and PANICKED.
        match &object {
            Term::Node { id } => canonical_identity("object node id", id)?,
            Term::Literal { value } => {
                thing_id(value).map_err(GraphError::Invalid)?;
            }
        }
        if let (Some(from), Some(to)) = (valid_from_ms, valid_to_ms) {
            if from >= to {
                return Err(GraphError::Invalid(format!(
                    "validity interval [{from}, {to}) is empty"
                )));
            }
        }
        let mut a = Assertion {
            id: String::new(),
            subject,
            predicate,
            object,
            state,
            provenance,
            valid_from_ms,
            valid_to_ms,
        };
        a.id = a.content_id()?;
        Ok(a)
    }

    /// sha256 over the canonical content (everything but the id).
    fn content_id(&self) -> Result<String, GraphError> {
        let canonical = serde_json::json!({
            "subject": self.subject,
            "predicate": self.predicate,
            "object": self.object,
            "state": self.state,
            "provenance": self.provenance,
            "valid_from_ms": self.valid_from_ms,
            "valid_to_ms": self.valid_to_ms,
        });
        // Wave93: was expect() — a near-cap literal plus max-size
        // identities could push the whole past the byte cap and
        // panic instead of refusing.
        thing_id(&canonical).map_err(GraphError::Invalid)
    }

    /// Is this assertion valid at time `t` (epoch ms)?
    /// Interval semantics: `valid_from_ms` inclusive,
    /// `valid_to_ms` exclusive, `None` unbounded.
    pub fn valid_at(&self, t: i64) -> bool {
        if let Some(from) = self.valid_from_ms {
            if t < from {
                return false;
            }
        }
        if let Some(to) = self.valid_to_ms {
            if t >= to {
                return false;
            }
        }
        true
    }
}

/// Errors.  `Invalid` is a caller error (the assertion or query
/// violates a structural rule); `Store` is a backend failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphError {
    Invalid(String),
    Store(String),
}

impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GraphError::Invalid(m) => write!(f, "invalid: {m}"),
            GraphError::Store(m) => write!(f, "store: {m}"),
        }
    }
}

impl std::error::Error for GraphError {}

// ---------------------------------------------------------------------
// Storage.  The core runs every query over the store's full,
// id-sorted assertion set, so results do not depend on the
// backend's indexing choices — identical on every backend, and
// independent of insertion order.
// ---------------------------------------------------------------------

pub trait Store {
    /// Insert an assertion; returns the stored record.  An
    /// assertion whose id is already present is a replay: the
    /// stored record is returned and nothing changes.
    fn put_assertion(&mut self, assertion: Assertion) -> Result<Assertion, GraphError>;
    /// Fetch one assertion by id.
    fn get_assertion(&mut self, id: &str) -> Result<Option<Assertion>, GraphError>;
    /// Every assertion, sorted by id.
    fn assertions(&mut self) -> Result<Vec<Assertion>, GraphError>;
    /// Insert a node declaration; identical replay returns the
    /// existing record, a conflicting re-declaration is refused.
    fn put_node(&mut self, node: NodeDecl) -> Result<NodeDecl, GraphError>;
    /// Fetch one node declaration by id.
    fn get_node(&mut self, id: &str) -> Result<Option<NodeDecl>, GraphError>;
    /// Every node declaration, sorted by id.
    fn nodes(&mut self) -> Result<Vec<NodeDecl>, GraphError>;
}

/// The in-memory backend: two B-tree maps.  Iteration order is
/// id order by construction, which is what makes every query
/// over it deterministic.
#[derive(Debug, Default)]
pub struct MemoryStore {
    assertions: BTreeMap<String, Assertion>,
    nodes: BTreeMap<String, NodeDecl>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Wave93: direct Store::put_assertion accepted forged ids and
/// silently returned the existing record on id collision with
/// different content. Validate id == content hash everywhere.
pub(crate) fn validate_assertion(assertion: &Assertion) -> Result<(), GraphError> {
    let rebuilt = Assertion::new(
        assertion.subject.clone(),
        assertion.predicate.clone(),
        assertion.object.clone(),
        assertion.state,
        assertion.provenance.clone(),
        assertion.valid_from_ms,
        assertion.valid_to_ms,
    )?;
    if assertion.id != rebuilt.id {
        return Err(GraphError::Invalid(
            "assertion id does not match its content hash".to_string(),
        ));
    }
    Ok(())
}

/// Wave165: malformed ids returned None, indistinguishable from
/// genuine absence (the organelle surface already rejected them).
pub(crate) fn validate_assertion_id(id: &str) -> Result<(), GraphError> {
    if id.len() != 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(GraphError::Invalid(
            "id must be 64 lowercase hex chars".to_string(),
        ));
    }
    Ok(())
}

pub(crate) fn validate_node_decl(node: &NodeDecl) -> Result<(), GraphError> {
    canonical_identity("node id", &node.id)?;
    canonical_identity("node class", &node.class)?;
    if node.traits.len() > 1024 {
        return Err(GraphError::Invalid("traits cap 1024".to_string()));
    }
    let mut seen = BTreeSet::new();
    for t in &node.traits {
        canonical_identity("trait", t)?;
        if !seen.insert(t.clone()) {
            return Err(GraphError::Invalid("duplicate trait".to_string()));
        }
    }
    Ok(())
}

impl Store for MemoryStore {
    fn put_assertion(&mut self, assertion: Assertion) -> Result<Assertion, GraphError> {
        validate_assertion(&assertion)?;
        match self.assertions.get(&assertion.id) {
            Some(existing) if *existing == assertion => Ok(existing.clone()),
            Some(_) => Err(GraphError::Invalid(
                "assertion id collision with different content".to_string(),
            )),
            None => {
                if self.assertions.len() >= MAX_ASSERTIONS {
                    return Err(GraphError::Invalid("assertion cap 100000".to_string()));
                }
                let stored = assertion.clone();
                self.assertions.insert(assertion.id.clone(), assertion);
                Ok(stored)
            }
        }
    }

    fn get_assertion(&mut self, id: &str) -> Result<Option<Assertion>, GraphError> {
        validate_assertion_id(id)?;
        Ok(self.assertions.get(id).cloned())
    }

    fn assertions(&mut self) -> Result<Vec<Assertion>, GraphError> {
        Ok(self.assertions.values().cloned().collect())
    }

    fn put_node(&mut self, mut node: NodeDecl) -> Result<NodeDecl, GraphError> {
        // Wave165: trait order is not semantic; canonicalize so a
        // re-declaration with the same set replays, not conflicts.
        node.traits.sort();
        validate_node_decl(&node)?;
        // Wave128: re-declaration silently replaced class/traits
        // history; identical replay is fine, conflict is not.
        match self.nodes.get(&node.id) {
            Some(existing) if *existing == node => return Ok(existing.clone()),
            Some(_) => {
                return Err(GraphError::Invalid(
                    "node re-declaration conflicts with existing declaration".to_string(),
                ))
            }
            None => {}
        }
        if self.nodes.len() >= MAX_NODES {
            return Err(GraphError::Invalid("node cap 100000".to_string()));
        }
        self.nodes.insert(node.id.clone(), node.clone());
        Ok(node)
    }

    fn get_node(&mut self, id: &str) -> Result<Option<NodeDecl>, GraphError> {
        canonical_identity("node id", id)?;
        Ok(self.nodes.get(id).cloned())
    }

    fn nodes(&mut self) -> Result<Vec<NodeDecl>, GraphError> {
        Ok(self.nodes.values().cloned().collect())
    }
}

// ---------------------------------------------------------------------
// Queries.  Every query returns full assertions — state and
// provenance attached, always.  `at_ms` is an input: `None`
// means no temporal filtering (the assertion set as asserted),
// `Some(t)` means only assertions valid at `t`.
// ---------------------------------------------------------------------

/// A lookup filter.  Every field is optional; a field left
/// `None` matches everything.  There is deliberately no state
/// field that could hide `Unknown` by default — callers who
/// want a state restriction ask for it explicitly and still
/// receive each returned assertion's state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    pub subject: Option<Term>,
    pub predicate: Option<String>,
    pub object: Option<Term>,
    pub at_ms: Option<i64>,
}

impl Query {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn subject(mut self, subject: Term) -> Self {
        self.subject = Some(subject);
        self
    }

    pub fn predicate(mut self, predicate: impl Into<String>) -> Self {
        self.predicate = Some(predicate.into());
        self
    }

    pub fn object(mut self, object: Term) -> Self {
        self.object = Some(object);
        self
    }

    pub fn at(mut self, at_ms: i64) -> Self {
        self.at_ms = Some(at_ms);
        self
    }

    fn matches(&self, a: &Assertion) -> bool {
        if let Some(s) = &self.subject {
            if *s != a.subject {
                return false;
            }
        }
        if let Some(p) = &self.predicate {
            if *p != a.predicate {
                return false;
            }
        }
        if let Some(o) = &self.object {
            if *o != a.object {
                return false;
            }
        }
        if let Some(t) = self.at_ms {
            if !a.valid_at(t) {
                return false;
            }
        }
        true
    }
}

/// Traversal direction over node-to-node assertions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Follow subject → object.
    Out,
    /// Follow object → subject.
    In,
    /// Follow both.
    Both,
}

/// A node reached by traversal, with the depth at which it was
/// first reached (the start node is depth 0).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReachedNode {
    pub id: String,
    pub depth: u32,
}

/// The result of a bounded traversal: every assertion traversed
/// (full assertions — state and provenance attached) and every
/// node reached, with depths.  Both lists are in deterministic
/// order (assertions by id, reached nodes by (depth, id)).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Traversal {
    pub assertions: Vec<Assertion>,
    pub reached: Vec<ReachedNode>,
}

/// Counts over the store — telemetry.  Assertions are counted
/// BY STATE, so a store's unknown mass is a number, never a
/// surprise (the hypertimeline's lesson: 153,057 nodes against
/// 306 assertions is a coverage fact, and it belongs in stats,
/// not in prose).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stats {
    pub assertions: usize,
    pub nodes: usize,
    pub by_state: BTreeMap<String, usize>,
}

/// The graph store core, generic over the storage backend.
pub struct GraphStore<S: Store> {
    store: S,
}

impl<S: Store> GraphStore<S> {
    pub fn new(store: S) -> Self {
        GraphStore { store }
    }

    pub fn store_mut(&mut self) -> &mut S {
        &mut self.store
    }

    /// Assert a triple.  Returns the stored assertion (with its
    /// content-hash id).  Re-asserting identical content is a
    /// replay and returns the existing record.
    #[allow(clippy::too_many_arguments)] // internal API; parameter struct would churn every caller for no safety gain
    pub fn assert(
        &mut self,
        subject: Term,
        predicate: impl Into<String>,
        object: Term,
        state: State,
        provenance: impl Into<String>,
        valid_from_ms: Option<i64>,
        valid_to_ms: Option<i64>,
    ) -> Result<Assertion, GraphError> {
        let a = Assertion::new(
            subject,
            predicate,
            object,
            state,
            provenance,
            valid_from_ms,
            valid_to_ms,
        )?;
        self.store.put_assertion(a)
    }

    /// Insert a fully-formed assertion (validating that its id
    /// matches its content — a mismatched id is refused, so an
    /// assertion's name can never lie about its content).
    pub fn assert_raw(&mut self, assertion: Assertion) -> Result<Assertion, GraphError> {
        // Wave60: a self-consistent id is not validation — struct-
        // literal assertions bypassed every Assertion::new rule
        // (literal subject, blank predicate/provenance, empty
        // interval, float literal panicking in content_id).
        let rebuilt = Assertion::new(
            assertion.subject.clone(),
            assertion.predicate.clone(),
            assertion.object.clone(),
            assertion.state,
            assertion.provenance.clone(),
            assertion.valid_from_ms,
            assertion.valid_to_ms,
        )?;
        if assertion.id != rebuilt.id {
            return Err(GraphError::Invalid(
                "assertion id does not match its content hash".to_string(),
            ));
        }
        self.store.put_assertion(assertion)
    }

    /// Fetch one assertion by id.
    pub fn get(&mut self, id: &str) -> Result<Option<Assertion>, GraphError> {
        self.store.get_assertion(id)
    }

    /// Declare a node (a Thing): id, class, traits.
    pub fn declare_node(
        &mut self,
        id: impl Into<String>,
        class: impl Into<String>,
        traits: Vec<String>,
    ) -> Result<NodeDecl, GraphError> {
        let mut traits = traits;
        traits.sort();
        self.store.put_node(NodeDecl {
            id: id.into(),
            class: class.into(),
            traits,
        })
    }

    pub fn get_node(&mut self, id: &str) -> Result<Option<NodeDecl>, GraphError> {
        self.store.get_node(id)
    }

    pub fn nodes(&mut self) -> Result<Vec<NodeDecl>, GraphError> {
        self.store.nodes()
    }

    /// Every assertion in the store, sorted by id.
    pub fn list(&mut self) -> Result<Vec<Assertion>, GraphError> {
        self.store.assertions()
    }

    /// Filtered lookup: point lookup when all three of
    /// subject/predicate/object are stated, predicate scan when
    /// only the predicate is, and every combination between.
    /// Results are sorted by assertion id.
    pub fn lookup(&mut self, query: &Query) -> Result<Vec<Assertion>, GraphError> {
        // Wave128: non-canonical query fields silently matched
        // nothing, indistinguishable from genuine absence.
        if let Some(subject) = &query.subject {
            match subject.as_node() {
                Some(id) => canonical_identity("subject node id", id)?,
                None => {
                    return Err(GraphError::Invalid(
                        "query subject must be a node term".to_string(),
                    ))
                }
            }
        }
        if let Some(predicate) = &query.predicate {
            canonical_identity("predicate", predicate)?;
        }
        match &query.object {
            Some(Term::Node { id }) => canonical_identity("object node id", id)?,
            // Wave165: a non-canonical literal query (float,
            // oversize) silently matched nothing.
            Some(Term::Literal { value }) => {
                thing_id(value).map_err(GraphError::Invalid)?;
            }
            None => {}
        }
        Ok(self
            .store
            .assertions()?
            .into_iter()
            .filter(|a| query.matches(a))
            .collect())
    }

    /// Point lookup: the exact triple, optionally at a time.
    pub fn point(
        &mut self,
        subject: &Term,
        predicate: &str,
        object: &Term,
        at_ms: Option<i64>,
    ) -> Result<Vec<Assertion>, GraphError> {
        self.lookup(&Query {
            subject: Some(subject.clone()),
            predicate: Some(predicate.to_string()),
            object: Some(object.clone()),
            at_ms,
        })
    }

    /// Predicate scan: every assertion with this predicate,
    /// optionally at a time.
    pub fn by_predicate(
        &mut self,
        predicate: &str,
        at_ms: Option<i64>,
    ) -> Result<Vec<Assertion>, GraphError> {
        self.lookup(&Query {
            predicate: Some(predicate.to_string()),
            at_ms,
            ..Query::default()
        })
    }

    /// One hop: every assertion touching `node` in the given
    /// direction (as subject for `Out`, as object for `In`,
    /// either for `Both`), optionally at a time.
    pub fn neighbors(
        &mut self,
        node: &str,
        direction: Direction,
        at_ms: Option<i64>,
    ) -> Result<Vec<Assertion>, GraphError> {
        canonical_identity("node", node)?;
        let all = self.store.assertions()?;
        Ok(all
            .into_iter()
            .filter(|a| {
                if let Some(t) = at_ms {
                    if !a.valid_at(t) {
                        return false;
                    }
                }
                let as_subject = a.subject.as_node() == Some(node);
                let as_object = a.object.as_node() == Some(node);
                match direction {
                    Direction::Out => as_subject,
                    Direction::In => as_object,
                    Direction::Both => as_subject || as_object,
                }
            })
            .collect())
    }

    /// Bounded multi-hop traversal from `start` over
    /// node-to-node assertions.  `max_depth` is the caller's
    /// bound and it is exact: depth 0 returns no assertions and
    /// only the start node; depth 1 returns exactly the one-hop
    /// assertions; an assertion at hop `d` is included only if
    /// `d <= max_depth`.  Cycles terminate: a node is expanded
    /// at most once, at its shallowest depth.  Traversal
    /// follows asserted edges only — nothing is invented.
    pub fn traverse(
        &mut self,
        start: &str,
        max_depth: u32,
        direction: Direction,
        at_ms: Option<i64>,
    ) -> Result<Traversal, GraphError> {
        canonical_identity("start node", start)?;
        let all = self.store.assertions()?;
        // Wave93: traversal rescanned every assertion at every
        // depth — O(depth x assertions), a 60k chain hung. Build
        // the adjacency index once, then BFS frontier by frontier.
        // Semantics unchanged: a node expands only at its
        // shallowest depth; an assertion is included when its
        // from-node is in the frontier at depth <= max_depth.
        let mut adjacency: std::collections::HashMap<&str, Vec<(&Assertion, &str)>> =
            std::collections::HashMap::new();
        for a in &all {
            if let Some(t) = at_ms {
                if !a.valid_at(t) {
                    continue;
                }
            }
            let (from, to) = match (a.subject.as_node(), a.object.as_node()) {
                (Some(s), Some(o)) => (s, o),
                _ => continue,
            };
            match direction {
                Direction::Out => adjacency.entry(from).or_default().push((a, to)),
                Direction::In => adjacency.entry(to).or_default().push((a, from)),
                Direction::Both => {
                    adjacency.entry(from).or_default().push((a, to));
                    if to != from {
                        adjacency.entry(to).or_default().push((a, from));
                    }
                }
            }
        }
        let mut reached: BTreeMap<String, u32> = BTreeMap::new();
        reached.insert(start.to_string(), 0);
        let mut included: BTreeMap<String, Assertion> = BTreeMap::new();
        let mut frontier: Vec<String> = vec![start.to_string()];
        for depth in 1..=max_depth {
            if frontier.is_empty() {
                break;
            }
            let mut next: Vec<String> = Vec::new();
            for node in &frontier {
                if let Some(edges) = adjacency.get(node.as_str()) {
                    for (a, to) in edges {
                        included.entry(a.id.clone()).or_insert_with(|| (*a).clone());
                        if !reached.contains_key(*to) {
                            reached.insert((*to).to_string(), depth);
                            next.push((*to).to_string());
                        }
                    }
                }
            }
            frontier = next;
        }

        let mut reached_vec: Vec<ReachedNode> = reached
            .into_iter()
            .map(|(id, depth)| ReachedNode { id, depth })
            .collect();
        reached_vec.sort_by(|x, y| (x.depth, &x.id).cmp(&(y.depth, &y.id)));
        Ok(Traversal {
            assertions: included.into_values().collect(),
            reached: reached_vec,
        })
    }

    /// Store counts, by state.
    pub fn stats(&mut self) -> Result<Stats, GraphError> {
        let all = self.store.assertions()?;
        let nodes = self.store.nodes()?;
        // Wave128: absent states omitted — the unknown mass
        // must always be a number, including zero.
        let mut by_state: BTreeMap<String, usize> = BTreeMap::from([
            ("proven".to_string(), 0),
            ("claimed".to_string(), 0),
            ("unknown".to_string(), 0),
        ]);
        for a in &all {
            let key = serde_json::to_value(a.state)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_else(|| "unknown".to_string());
            *by_state.entry(key).or_insert(0) += 1;
        }
        Ok(Stats {
            assertions: all.len(),
            nodes: nodes.len(),
            by_state,
        })
    }
}

#[cfg(all(feature = "sqlite", not(target_arch = "wasm32")))]
mod sqlite;

#[cfg(all(feature = "sqlite", not(target_arch = "wasm32")))]
pub use sqlite::SqliteStore;

// ---------------------------------------------------------------------
// Organelle surface.  A stateful organelle: it owns one graph
// store over the in-memory backend.  Every op returns full
// assertions — the surface has no bare-fact projection either.
// ---------------------------------------------------------------------

#[cfg(feature = "organelle")]
fn manifest() -> OrganelleManifest {
    let term_schema = serde_json::json!({
        "description": "a node id string, or {\"node\": id}, or {\"literal\": value}",
    });
    let obj = |required: &[&str], props: Vec<(String, Value)>| {
        // Wave60: schemas were open (no additionalProperties).
        serde_json::json!({
            "type": "object",
            "additionalProperties": false,
            "required": required,
            "properties": Value::Object(props.into_iter().collect()),
        })
    };
    let prop = |name: &str, ty: &str| (name.to_string(), serde_json::json!({"type": ty}));
    // Wave93: schema strings/integers were unbounded while the
    // handler enforces 4096-char identities, 1024 traits and
    // non-negative depth.
    let id_prop = |name: &str| {
        (
            name.to_string(),
            serde_json::json!({"type": "string", "minLength": 1, "maxLength": 4096}),
        )
    };
    let write = Some(MutationClass::Write);
    let read = Some(MutationClass::ReadOnly);
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "graph-store".to_string(),
        codon: "gs".to_string(),
        version: "1.0.0".to_string(),
        description:
            "typed triple store with ternary state (proven/claimed/unknown), provenance, \
             and validity intervals on every assertion; point lookup, predicate scan, \
             one-hop and bounded traversal, temporal filtering; no query returns a bare \
             fact stripped of state or provenance; strict canonical input handling"
                .to_string(),
        contracts: vec![
            Contract {
                op: "declare_node".to_string(),
                description: "declare_node {id, class, traits} -> the node declaration; class and traits use the typed-traits-v1 vocabulary; strict canonical input handling".to_string(),
                input_schema: obj(&["id", "class"], vec![id_prop("id"), id_prop("class"), ("traits".to_string(), serde_json::json!({"type": "array", "maxItems": 1024, "items": {"type": "string", "minLength": 1, "maxLength": 4096}}))]),
                mutation_class: write,
                required_capability: Some("graph.store".to_string()),
            },
            Contract {
                op: "assert".to_string(),
                description: "assert {subject, predicate, object, state, provenance, valid_from_ms?, valid_to_ms?} -> the stored assertion with its content-hash id; provenance is required and non-empty; re-asserting identical content is a replay; strict canonical input handling".to_string(),
                input_schema: obj(&["subject", "predicate", "object", "state", "provenance"], vec![id_prop("subject"), id_prop("predicate"), ("object".to_string(), term_schema.clone()), ("state".to_string(), serde_json::json!({"enum": ["proven", "claimed", "unknown"]})), id_prop("provenance"), prop("valid_from_ms", "integer"), prop("valid_to_ms", "integer")]),
                mutation_class: write,
                required_capability: Some("graph.store".to_string()),
            },
            Contract {
                op: "get".to_string(),
                description: "get {id} -> the assertion or null; strict canonical input handling".to_string(),
                input_schema: obj(&["id"], vec![("id".to_string(), serde_json::json!({"type": "string", "pattern": "^[0-9a-f]{64}$"}))]),
                mutation_class: read,
                required_capability: None,
            },
            Contract {
                op: "lookup".to_string(),
                description: "lookup {subject?, predicate?, object?, at_ms?} -> assertions matching every stated field (point lookup / predicate scan), each with state and provenance, sorted by id; strict canonical input handling".to_string(),
                input_schema: obj(&[], vec![id_prop("subject"), id_prop("predicate"), ("object".to_string(), term_schema.clone()), prop("at_ms", "integer")]),
                mutation_class: read,
                required_capability: None,
            },
            Contract {
                op: "neighbors".to_string(),
                description: "neighbors {node, direction?, at_ms?} -> one-hop assertions touching the node (direction out|in|both, default both); strict canonical input handling".to_string(),
                input_schema: obj(&["node"], vec![id_prop("node"), ("direction".to_string(), serde_json::json!({"enum": ["out", "in", "both"]})), prop("at_ms", "integer")]),
                mutation_class: read,
                required_capability: None,
            },
            Contract {
                op: "traverse".to_string(),
                description: "traverse {start, max_depth, direction?, at_ms?} -> {assertions, reached:[{id, depth}]}: bounded multi-hop traversal over node-to-node assertions; the depth bound is exact; every assertion carries state and provenance; strict canonical input handling".to_string(),
                input_schema: obj(&["start", "max_depth"], vec![id_prop("start"), ("max_depth".to_string(), serde_json::json!({"type": "integer", "minimum": 0, "maximum": 4294967295u64})), ("direction".to_string(), serde_json::json!({"enum": ["out", "in", "both"]})), prop("at_ms", "integer")]),
                mutation_class: read,
                required_capability: None,
            },
            Contract {
                op: "stats".to_string(),
                description: "stats {} -> {assertions, nodes, by_state}: counts with the unknown mass as a number; strict canonical input handling".to_string(),
                input_schema: serde_json::json!({"type": "object", "additionalProperties": false, "properties": {}}),
                mutation_class: read,
                required_capability: None,
            },
            Contract {
                op: "list".to_string(),
                description: "list {} -> every assertion in the store, sorted by id; strict canonical input handling".to_string(),
                input_schema: serde_json::json!({"type": "object", "additionalProperties": false, "properties": {}}),
                mutation_class: read,
                required_capability: None,
            },
        ],
        authority: Authority {
            mutation_class: MutationClass::Write,
            declared_valence: Valence::Candidate,
            required_capability: None,
            granted_capabilities: vec![],
        },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy {
            content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(),
            chain: true,
        },
    }
}

#[cfg(feature = "organelle")]
pub struct GraphStoreOrganelle {
    manifest: OrganelleManifest,
    inner: std::sync::Mutex<GraphStore<MemoryStore>>,
}

#[cfg(feature = "organelle")]
pub fn organelle() -> std::sync::Arc<dyn Organelle> {
    std::sync::Arc::new(GraphStoreOrganelle {
        manifest: manifest(),
        inner: std::sync::Mutex::new(GraphStore::new(MemoryStore::new())),
    })
}

#[cfg(feature = "organelle")]
fn bounded_echo(s: &str) -> String {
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
        out.push('…');
    }
    out
}

#[cfg(feature = "organelle")]
fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

#[cfg(feature = "organelle")]
fn rejected<T>(msg: impl Into<String>) -> Result<T, OrganelleError> {
    Err(OrganelleError::new("rejected", msg.into()))
}

#[cfg(feature = "organelle")]
fn req_str(input: &Value, field: &str) -> Result<String, OrganelleError> {
    // Wave128: missing vs mistyped vs empty distinct.
    match input.get(field) {
        None => rejected(format!("missing field {field}")),
        Some(Value::Null) => rejected(format!("null field {field}: null not allowed")),
        Some(v) => match v.as_str() {
            Some(s) if !s.is_empty() => Ok(s.to_string()),
            Some(_) => rejected(format!("empty field {field}")),
            None => rejected(format!(
                "mistyped field {field}: want string, got {}",
                type_name(v)
            )),
        },
    }
}

#[cfg(feature = "organelle")]
fn opt_i64(input: &Value, field: &str) -> Result<Option<i64>, OrganelleError> {
    // Wave60: mistyped optionals were silently dropped — a string
    // valid_from_ms became "unbounded", a string at_ms disabled
    // temporal filtering. Absent/null stays None; integral floats
    // are integers in JSON-schema terms and are accepted exactly.
    match input.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            // Wave93: as_i64() also converts integral f64s, so the
            // float path must be checked first or rounded values
            // beyond 2^53 slip through as exact integers.
            if v.is_f64() {
                match v.as_f64().filter(|f| f.fract() == 0.0 && f.is_finite()) {
                    // Wave93: integral floats beyond 2^53 have already
                    // rounded (9007199254740993.0 == 9007199254740992.0);
                    // accepting one stores a different instant than
                    // the caller wrote. Exact integers only.
                    // Strictly below 2^53: at/above it, adjacent
                    // integers are not all representable, so a
                    // float timestamp cannot be trusted exact.
                    Some(f) if f.abs() < 9_007_199_254_740_992.0 => Ok(Some(f as i64)),
                    Some(_) => rejected(format!("{field} out of exact integer range")),
                    None => rejected(format!("{field} must be an integer, got number")),
                }
            } else if let Some(i) = v.as_i64() {
                Ok(Some(i))
            } else {
                rejected(format!("{field} must be an integer, got {}", type_name(v)))
            }
        }
    }
}

/// A term from surface JSON: a bare string is a node id;
/// `{"node": id}` is a node; `{"literal": v}` is a literal;
/// the Rust serde shape `{"kind": "node", "id": ...}` /
/// `{"kind": "literal", "value": ...}` is also accepted.
#[cfg(feature = "organelle")]
fn term_from_json(v: &Value) -> Result<Term, OrganelleError> {
    // Wave60: ambiguous terms ({"node":..,"literal":..}) silently
    // picked node, unknown term keys were ignored, blank node ids
    // were accepted, and {"literal": null} was refused while the
    // serde shape accepted it.
    if let Some(s) = v.as_str() {
        if s.is_empty() || s.trim() != s || s.chars().any(|c| c.is_control() || is_invisible(c)) {
            return rejected("node id must be non-empty, unpadded, no controls/invisibles");
        }
        return Ok(Term::node(s.to_string()));
    }
    let obj = match v.as_object() {
        Some(o) => o,
        None => {
            return rejected(format!(
                "term must be a node id string or term object, got {}",
                type_name(v)
            ))
        }
    };
    let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
    keys.sort_unstable();
    match keys.as_slice() {
        ["node"] => {
            let id = obj["node"].as_str().ok_or_else(|| {
                OrganelleError::new(
                    "rejected",
                    format!("node id must be string, got {}", type_name(&obj["node"])),
                )
            })?;
            if id.is_empty()
                || id.trim() != id
                || id.chars().any(|c| c.is_control() || is_invisible(c))
            {
                return rejected("node id must be non-empty, unpadded, no controls/invisibles");
            }
            Ok(Term::node(id.to_string()))
        }
        ["literal"] => Ok(Term::literal(obj["literal"].clone())),
        ["id", "kind"] | ["kind", "value"] => serde_json::from_value::<Term>(v.clone())
            .map_err(|e| OrganelleError::new("rejected", format!("term: {e}"))),
        _ => rejected(format!(
            "term keys must be exactly node|literal|kind+id|kind+value, got {}",
            bounded_echo(&format!("{keys:?}"))
        )),
    }
}

#[cfg(feature = "organelle")]
fn direction_from_json(input: &Value) -> Result<Direction, OrganelleError> {
    // Wave60: mistyped direction (42/null) silently defaulted to both.
    match input.get("direction") {
        None => Ok(Direction::Both),
        Some(Value::String(d)) => match d.as_str() {
            "both" => Ok(Direction::Both),
            "out" => Ok(Direction::Out),
            "in" => Ok(Direction::In),
            other => rejected(format!(
                "direction must be out|in|both, got {}",
                bounded_echo(other)
            )),
        },
        Some(Value::Null) => rejected("direction: null not allowed"),
        Some(v) => rejected(format!(
            "direction must be out|in|both, got {}",
            type_name(v)
        )),
    }
}

#[cfg(feature = "organelle")]
impl Organelle for GraphStoreOrganelle {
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
        // Wave93: poisoned lock panicked every subsequent call.
        let mut store = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let fail = |e: GraphError| match e {
            GraphError::Invalid(m) => OrganelleError::new("rejected", m),
            GraphError::Store(m) => OrganelleError::failed(m),
        };
        fn to_json<T: Serialize>(v: &T) -> Result<Value, OrganelleError> {
            serde_json::to_value(v).map_err(|e| OrganelleError::failed(format!("serialize: {e}")))
        }
        // Wave60: unknown/typo'd fields were silently ignored.
        let allowed: &[&str] = match op {
            "declare_node" => &["id", "class", "traits"],
            "assert" => &[
                "subject",
                "predicate",
                "object",
                "state",
                "provenance",
                "valid_from_ms",
                "valid_to_ms",
            ],
            "get" => &["id"],
            "lookup" => &["subject", "predicate", "object", "at_ms"],
            "neighbors" => &["node", "direction", "at_ms"],
            "traverse" => &["start", "max_depth", "direction", "at_ms"],
            "stats" | "list" => &[],
            _ => {
                return Err(OrganelleError::not_found(format!(
                    "unknown op {}",
                    bounded_echo(op)
                )))
            }
        };
        let obj = input.as_object().ok_or_else(|| {
            OrganelleError::new(
                "rejected",
                format!("input must be object, got {}", type_name(&input)),
            )
        })?;
        if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
            return rejected(format!(
                "unknown field {} ({}) for op {}",
                bounded_echo(k),
                type_name(&obj[k]),
                bounded_echo(op)
            ));
        }
        match op {
            "declare_node" => {
                let id = req_str(&input, "id")?;
                let class = req_str(&input, "class")?;
                // Wave60: mistyped traits silently became [].
                let traits: Vec<String> = match input.get("traits") {
                    None => Vec::new(),
                    Some(Value::Null) => {
                        return rejected("traits: null not allowed");
                    }
                    Some(Value::Array(items)) => {
                        let mut out = Vec::with_capacity(items.len());
                        for (i, item) in items.iter().enumerate() {
                            match item.as_str() {
                                Some(s) => out.push(s.to_string()),
                                None => {
                                    return rejected(format!(
                                        "traits[{i}]: string required, got {}",
                                        type_name(item)
                                    ))
                                }
                            }
                        }
                        out
                    }
                    Some(v) => {
                        return rejected(format!("traits: array required, got {}", type_name(v)))
                    }
                };
                let node = store.declare_node(id, class, traits).map_err(fail)?;
                to_json(&node)
            }
            "assert" => {
                let subject = Term::node(req_str(&input, "subject")?);
                let predicate = req_str(&input, "predicate")?;
                let object = match input.get("object") {
                    None => return rejected("missing field object"),
                    Some(Value::Null) => return rejected("null field object: null not allowed"),
                    Some(v) => term_from_json(v)?,
                };
                let state: State = match input.get("state") {
                    None => return rejected("missing field state"),
                    Some(Value::Null) => return rejected("null field state: null not allowed"),
                    Some(v @ Value::String(_)) => {
                        serde_json::from_value(v.clone()).map_err(|e| {
                            OrganelleError::new(
                                "rejected",
                                format!("state: {}", bounded_echo(&e.to_string())),
                            )
                        })?
                    }
                    Some(v) => {
                        return rejected(format!(
                            "mistyped field state: want string, got {}",
                            type_name(v)
                        ))
                    }
                };
                let provenance = req_str(&input, "provenance")?;
                let a = store
                    .assert(
                        subject,
                        predicate,
                        object,
                        state,
                        provenance,
                        opt_i64(&input, "valid_from_ms")?,
                        opt_i64(&input, "valid_to_ms")?,
                    )
                    .map_err(fail)?;
                to_json(&a)
            }
            "get" => {
                let id = req_str(&input, "id")?;
                // Wave128: malformed ids returned null, exactly
                // like a genuine miss.
                if id.len() != 64
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                {
                    return rejected("id must be 64 lowercase hex chars");
                }
                match store.get(&id).map_err(fail)? {
                    Some(a) => to_json(&a),
                    None => Ok(Value::Null),
                }
            }
            "lookup" => {
                // Wave60: mistyped filters silently widened the
                // lookup to match-all.
                let mut q = Query::new();
                if let Some(v) = input.get("subject") {
                    if v.is_null() {
                        return rejected("subject: null not allowed");
                    }
                    let s = v.as_str().ok_or_else(|| {
                        OrganelleError::new(
                            "rejected",
                            format!("subject must be string, got {}", type_name(v)),
                        )
                    })?;
                    q.subject = Some(term_from_json(&Value::String(s.to_string()))?);
                }
                if let Some(v) = input.get("predicate") {
                    if v.is_null() {
                        return rejected("predicate: null not allowed");
                    }
                    let p = v.as_str().ok_or_else(|| {
                        OrganelleError::new(
                            "rejected",
                            format!("predicate must be string, got {}", type_name(v)),
                        )
                    })?;
                    q.predicate = Some(p.to_string());
                }
                if let Some(v) = input.get("object") {
                    q.object = Some(term_from_json(v)?);
                }
                q.at_ms = opt_i64(&input, "at_ms")?;
                let out = store.lookup(&q).map_err(fail)?;
                to_json(&out)
            }
            "neighbors" => {
                let node = req_str(&input, "node")?;
                let dir = direction_from_json(&input)?;
                let out = store
                    .neighbors(&node, dir, opt_i64(&input, "at_ms")?)
                    .map_err(fail)?;
                to_json(&out)
            }
            "traverse" => {
                let start = req_str(&input, "start")?;
                // Wave60: max_depth truncated u64 -> u32 (2^32+1
                // became depth 1); integral floats were refused
                // though the schema admits them.
                let max_depth = match opt_i64(&input, "max_depth")? {
                    Some(n) if (0..=u32::MAX as i64).contains(&n) => n as u32,
                    _ => return rejected("max_depth must be a non-negative integer"),
                };
                let dir = direction_from_json(&input)?;
                let out = store
                    .traverse(&start, max_depth, dir, opt_i64(&input, "at_ms")?)
                    .map_err(fail)?;
                to_json(&out)
            }
            "stats" => {
                let s = store.stats().map_err(fail)?;
                to_json(&s)
            }
            "list" => {
                let out = store.list().map_err(fail)?;
                to_json(&out)
            }
            _ => unreachable!("op checked against allowlist above"),
        }
    }
}

// ---------------------------------------------------------------------
// Tests.  The five required proofs: (a) ternary integrity — an
// Unknown assertion is returned AS unknown by every query shape;
// (b) temporal correctness; (c) traversal respects the caller's
// depth bound exactly; (d) provenance survives every query
// shape; (e) determinism — same store + same query =
// byte-identical result.
// ---------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn n(id: &str) -> Term {
        Term::node(id.to_string())
    }

    /// The Harbour Green shape, straight from typed-traits.json:
    /// proven / claimed / unknown side by side.
    fn harbour_green() -> GraphStore<MemoryStore> {
        let mut g = GraphStore::new(MemoryStore::new());
        g.declare_node("harbour_green", "Place", vec!["Place".into()])
            .unwrap();
        g.declare_node("park_board", "Authority", vec!["Authority".into()])
            .unwrap();
        g.declare_node("cute_city", "Operator", vec!["Operator".into()])
            .unwrap();
        g.assert(
            n("harbour_green"),
            "contains",
            n("splash_pad"),
            State::Proven,
            "osm:way/12345",
            None,
            None,
        )
        .unwrap();
        g.assert(
            n("park_board"),
            "leases",
            n("restaurant_unit_1700sqft"),
            State::Claimed,
            "drive:00_COUNSEL_OVERVIEW_5490_ASH",
            None,
            None,
        )
        .unwrap();
        g.assert(
            n("park_board"),
            "permits",
            n("cute_city"),
            State::Unknown,
            "workflow:osint-location-acquisition step-4",
            None,
            None,
        )
        .unwrap();
        g.assert(
            n("fry"),
            "endorses",
            n("cute_city"),
            State::Unknown,
            "workflow:osint-location-acquisition step-7",
            None,
            None,
        )
        .unwrap();
        g
    }

    // (a) Ternary integrity: the Unknown assertions come back AS
    // unknown from every query shape — point, predicate scan,
    // filtered lookup, neighbors, traversal, list — never
    // dropped, never promoted.
    #[test]
    fn unknown_stays_unknown_in_every_query_shape() {
        let mut g = harbour_green();

        // Point lookup.
        let hits = g
            .point(&n("park_board"), "permits", &n("cute_city"), None)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].state, State::Unknown);

        // Predicate scan.
        let hits = g.by_predicate("endorses", None).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].state, State::Unknown);

        // Filtered lookup (subject only).
        let hits = g.lookup(&Query::new().subject(n("park_board"))).unwrap();
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().any(|a| a.state == State::Unknown));
        assert!(hits.iter().any(|a| a.state == State::Claimed));

        // Neighbors.
        let hits = g.neighbors("cute_city", Direction::In, None).unwrap();
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().all(|a| a.state == State::Unknown));

        // Traversal: unknown edges are traversed and reported
        // as unknown — the traversal does not pretend they are
        // proven, and does not refuse to walk them.
        let t = g.traverse("park_board", 1, Direction::Out, None).unwrap();
        assert_eq!(t.assertions.len(), 2);
        assert!(t.assertions.iter().any(|a| a.state == State::Unknown));

        // List.
        let all = g.list().unwrap();
        assert_eq!(all.len(), 4);
        assert_eq!(all.iter().filter(|a| a.state == State::Unknown).count(), 2);

        // Stats count the unknown mass as a number.
        let stats = g.stats().unwrap();
        assert_eq!(stats.by_state.get("unknown"), Some(&2));
        assert_eq!(stats.by_state.get("proven"), Some(&1));
        assert_eq!(stats.by_state.get("claimed"), Some(&1));
    }

    // (b) Temporal correctness: [100, 200) — outside excluded,
    // inside included, bounds exact.
    #[test]
    fn temporal_filtering_bounds_are_exact() {
        let mut g = GraphStore::new(MemoryStore::new());
        g.assert(
            n("lease_a"),
            "binds",
            n("operator_a"),
            State::Proven,
            "doc:lease-a",
            Some(100),
            Some(200),
        )
        .unwrap();
        // An unbounded assertion alongside.
        g.assert(
            n("lease_a"),
            "binds",
            n("operator_b"),
            State::Claimed,
            "doc:lease-b",
            None,
            None,
        )
        .unwrap();

        let mut at = |t: i64| {
            g.lookup(&Query::new().predicate("binds").at(t))
                .unwrap()
                .len()
        };
        assert_eq!(at(50), 1); // bounded one not yet valid
        assert_eq!(at(99), 1);
        assert_eq!(at(100), 2); // valid_from inclusive
        assert_eq!(at(199), 2);
        assert_eq!(at(200), 1); // valid_to exclusive
        assert_eq!(at(10_000), 1);

        // No temporal filter: everything as asserted.
        assert_eq!(g.by_predicate("binds", None).unwrap().len(), 2);
        // Temporal filter applies to traversal too.
        let t = g.traverse("lease_a", 1, Direction::Out, Some(50)).unwrap();
        assert_eq!(t.assertions.len(), 1);
        let t = g.traverse("lease_a", 1, Direction::Out, Some(150)).unwrap();
        assert_eq!(t.assertions.len(), 2);
    }

    // (c) Traversal depth is exact: a chain A→B→C→D plus a
    // cycle D→B.  Depth 0/1/2/3 return exactly the hops stated;
    // the cycle terminates and B keeps its shallowest depth.
    #[test]
    fn traversal_depth_bound_is_exact() {
        let mut g = GraphStore::new(MemoryStore::new());
        for (s, o) in [("a", "b"), ("b", "c"), ("c", "d"), ("d", "b")] {
            g.assert(
                n(s),
                "touches",
                n(o),
                State::Claimed,
                "test:chain",
                None,
                None,
            )
            .unwrap();
        }
        let t0 = g.traverse("a", 0, Direction::Out, None).unwrap();
        assert_eq!(t0.assertions.len(), 0);
        assert_eq!(
            t0.reached,
            vec![ReachedNode {
                id: "a".into(),
                depth: 0
            }]
        );

        let t1 = g.traverse("a", 1, Direction::Out, None).unwrap();
        assert_eq!(t1.assertions.len(), 1);
        assert_eq!(t1.reached.len(), 2);

        let t2 = g.traverse("a", 2, Direction::Out, None).unwrap();
        assert_eq!(t2.assertions.len(), 2);
        assert_eq!(t2.reached.len(), 3);

        let t3 = g.traverse("a", 3, Direction::Out, None).unwrap();
        assert_eq!(t3.assertions.len(), 3);
        assert_eq!(t3.reached.len(), 4);
        // b was reached at depth 1 and stays there, despite the
        // d→b cycle edge at depth 3 also being included.
        assert_eq!(t3.reached.iter().find(|r| r.id == "b").unwrap().depth, 1);

        // Depth beyond the graph's diameter changes nothing.
        let t9 = g.traverse("a", 9, Direction::Out, None).unwrap();
        assert_eq!(t9.assertions.len(), 4);
        assert_eq!(t9.reached.len(), 4);

        // In-direction: from d, depth 1 reaches c only.
        let ti = g.traverse("d", 1, Direction::In, None).unwrap();
        assert_eq!(ti.assertions.len(), 1);
        assert_eq!(ti.reached.len(), 2);
    }

    // (d) Provenance survives every query shape — checked on the
    // serialized form: every element of every result carries a
    // non-empty "provenance" and a "state".  This is the API's
    // hard rule, tested at the wire shape consumers see.
    #[test]
    fn provenance_and_state_survive_every_query_shape() {
        let mut g = harbour_green();
        let shapes: Vec<Value> = vec![
            serde_json::to_value(
                g.point(&n("park_board"), "permits", &n("cute_city"), None)
                    .unwrap(),
            )
            .unwrap(),
            serde_json::to_value(g.by_predicate("contains", None).unwrap()).unwrap(),
            serde_json::to_value(g.lookup(&Query::new().subject(n("park_board"))).unwrap())
                .unwrap(),
            serde_json::to_value(g.neighbors("cute_city", Direction::Both, None).unwrap()).unwrap(),
            serde_json::to_value(
                g.traverse("park_board", 2, Direction::Both, None)
                    .unwrap()
                    .assertions,
            )
            .unwrap(),
            serde_json::to_value(g.list().unwrap()).unwrap(),
        ];
        for shape in &shapes {
            let arr = shape.as_array().expect("query results are arrays");
            assert!(!arr.is_empty());
            for el in arr {
                assert_eq!(
                    el["provenance"].as_str().map(str::is_empty),
                    Some(false),
                    "every assertion carries a non-empty provenance: {el}"
                );
                assert!(
                    el["state"].is_string(),
                    "every assertion carries its state: {el}"
                );
            }
        }
    }

    // (e) Determinism: same content, different insertion order,
    // same queries → byte-identical serialized results.  (Ids
    // are content hashes and results are id-sorted, so insertion
    // order cannot leak into output.)
    #[test]
    fn determinism_byte_identical() {
        let facts: Vec<(Term, &str, Term, State, &str)> = vec![
            (
                n("harbour_green"),
                "contains",
                n("splash_pad"),
                State::Proven,
                "osm:1",
            ),
            (
                n("park_board"),
                "leases",
                n("unit"),
                State::Claimed,
                "doc:2",
            ),
            (
                n("park_board"),
                "permits",
                n("cute_city"),
                State::Unknown,
                "doc:3",
            ),
            (
                n("cute_city"),
                "touches",
                n("harbour_green"),
                State::Claimed,
                "doc:4",
            ),
            (
                n("cute_city"),
                "operates",
                n("tricycle_base"),
                State::Claimed,
                "doc:5",
            ),
        ];
        let build = |order: &[usize]| {
            let mut g = GraphStore::new(MemoryStore::new());
            for &i in order {
                let (s, p, o, st, prov) = &facts[i];
                g.assert(s.clone(), *p, o.clone(), *st, *prov, None, None)
                    .unwrap();
            }
            g
        };
        let mut g1 = build(&[0, 1, 2, 3, 4]);
        let mut g2 = build(&[4, 2, 0, 3, 1]);
        let run = |g: &mut GraphStore<MemoryStore>| -> Vec<String> {
            vec![
                serde_json::to_string(&g.list().unwrap()).unwrap(),
                serde_json::to_string(&g.by_predicate("leases", None).unwrap()).unwrap(),
                serde_json::to_string(&g.lookup(&Query::new().subject(n("park_board"))).unwrap())
                    .unwrap(),
                serde_json::to_string(&g.neighbors("cute_city", Direction::Both, None).unwrap())
                    .unwrap(),
                serde_json::to_string(&g.traverse("park_board", 3, Direction::Both, None).unwrap())
                    .unwrap(),
                serde_json::to_string(&g.stats().unwrap()).unwrap(),
            ]
        };
        assert_eq!(run(&mut g1), run(&mut g2));
        // And the same store queried twice is trivially stable.
        assert_eq!(run(&mut g1), run(&mut g1));
    }

    // Structural rules: no provenance, no entry; a literal
    // cannot be a subject; an empty interval is refused; a
    // tampered id is refused.
    #[test]
    fn structural_rules_fail_closed() {
        let mut g = GraphStore::new(MemoryStore::new());
        assert!(g
            .assert(n("a"), "touches", n("b"), State::Claimed, "  ", None, None)
            .is_err());
        assert!(g
            .assert(
                Term::literal(serde_json::json!(3)),
                "touches",
                n("b"),
                State::Claimed,
                "src",
                None,
                None
            )
            .is_err());
        assert!(g
            .assert(
                n("a"),
                "touches",
                n("b"),
                State::Claimed,
                "src",
                Some(200),
                Some(200)
            )
            .is_err());
        // Replay of identical content returns the same record
        // and stores nothing new.
        let a1 = g
            .assert(n("a"), "touches", n("b"), State::Claimed, "src", None, None)
            .unwrap();
        let a2 = g
            .assert(n("a"), "touches", n("b"), State::Claimed, "src", None, None)
            .unwrap();
        assert_eq!(a1.id, a2.id);
        assert_eq!(g.list().unwrap().len(), 1);
        // Same triple, different state = a different assertion;
        // both are kept, neither overwrites the other.
        g.assert(n("a"), "touches", n("b"), State::Unknown, "src", None, None)
            .unwrap();
        assert_eq!(g.list().unwrap().len(), 2);
        // A forged id is refused.
        let mut forged = a1.clone();
        forged.id = "0".repeat(64);
        assert!(g.assert_raw(forged).is_err());
    }

    // The id rule: sha256 of canonical content — stable across
    // constructions, and thing_id follows typed-traits-v1.
    #[test]
    fn ids_are_content_hashes() {
        let a = Assertion::new(n("x"), "funds", n("y"), State::Unknown, "p", None, None).unwrap();
        let b = Assertion::new(n("x"), "funds", n("y"), State::Unknown, "p", None, None).unwrap();
        assert_eq!(a.id, b.id);
        assert_eq!(a.id.len(), 64);
        let thing = serde_json::json!({"id": "cute_city", "type": "Operator"});
        assert_eq!(thing_id(&thing).unwrap(), thing_id(&thing.clone()).unwrap());
        // Wave6 negative control: float thing refused, not hashed.
        assert!(thing_id(&serde_json::json!({"x": 1.5})).is_err());
    }

    #[cfg(feature = "organelle")]
    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }

    // The organelle surface keeps the same guarantees: an
    // Unknown assertion asserted and read back through handle()
    // is still Unknown, provenance attached.
    #[cfg(feature = "organelle")]
    #[test]
    fn organelle_surface_keeps_ternary_state() {
        use organelle_host::{CallContext, Host};
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["graph.store".to_string()]);
        let call = |op: &str, input: Value| h.call(&ctx, "gs", op, input).unwrap().output;
        let out = call(
            "assert",
            serde_json::json!({
                "subject": "park_board",
                "predicate": "permits",
                "object": {"node": "cute_city"},
                "state": "unknown",
                "provenance": "workflow:step-4",
            }),
        );
        assert_eq!(out["state"], "unknown");
        assert_eq!(out["provenance"], "workflow:step-4");
        let hits = call("lookup", serde_json::json!({"predicate": "permits"}));
        assert_eq!(hits.as_array().unwrap().len(), 1);
        assert_eq!(hits[0]["state"], "unknown");
        // Missing provenance is rejected at the surface too.
        assert!(h
            .call(
                &ctx,
                "gs",
                "assert",
                serde_json::json!({
                    "subject": "a", "predicate": "touches",
                    "object": "b", "state": "proven",
                }),
            )
            .is_err());
    }

    // Cross-backend determinism: the SQLite backend answers the
    // same queries byte-identically to the memory backend.
    #[cfg(all(feature = "sqlite", not(target_arch = "wasm32")))]
    #[test]
    fn sqlite_backend_matches_memory_backend() {
        let mut mem = harbour_green();
        let mut sql = GraphStore::new(SqliteStore::in_memory().unwrap());
        for a in mem.list().unwrap() {
            sql.assert_raw(a).unwrap();
        }
        for node in mem.nodes().unwrap() {
            sql.declare_node(node.id, node.class, node.traits).unwrap();
        }
        let run = |g: &mut GraphStore<MemoryStore>| -> Vec<String> {
            vec![
                serde_json::to_string(&g.list().unwrap()).unwrap(),
                serde_json::to_string(&g.traverse("park_board", 2, Direction::Both, None).unwrap())
                    .unwrap(),
                serde_json::to_string(&g.stats().unwrap()).unwrap(),
            ]
        };
        let sql_run = {
            let mut out = Vec::new();
            out.push(serde_json::to_string(&sql.list().unwrap()).unwrap());
            out.push(
                serde_json::to_string(
                    &sql.traverse("park_board", 2, Direction::Both, None)
                        .unwrap(),
                )
                .unwrap(),
            );
            out.push(serde_json::to_string(&sql.stats().unwrap()).unwrap());
            out
        };
        assert_eq!(run(&mut mem), sql_run);
    }
}
