//! Pure judge core, ported from the fixed judge in
//! `~/workspace/ontology-fixes-bench/main.rs` (pointer resolution +
//! typed denominator + interval endorsement). The bench's old judge,
//! benches, and roster code are deliberately not ported.
//!
//! Semantics, unchanged from the bench:
//! - Denominator provenance is typed; absence/incompleteness is
//!   `Malformed`, never a default.
//! - Every pointer (artifact, probe) must resolve through the
//!   evidence resolver with kind + scope + subject + witness binding
//!   and unexpired evidence, else `Withheld`.
//! - Endorsement is an interval of width exactly `e_permille`, never
//!   a point score; the lower bound must clear the threshold.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// One resolved evidence record. `kind` is the pointer class the
/// record vouches for ("artifact" / "probe").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub kind: String,
    pub scope: String,
    pub subject: String,
    pub witness: String,
    pub expires: u64,
}

/// Typed denominator provenance. Every field is load-bearing: an
/// incomplete denominator is malformed, not assumed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Denominator {
    pub population: u64,
    pub selection: String,
    pub start: u64,
    pub end: u64,
    pub dedup: bool,
    pub excluded_strata: String,
    pub leavers_recorded: bool,
    /// Excluded-fraction bound, permille.
    pub e_permille: u32,
    pub expiry: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub artifact: String,
    pub probe: String,
    pub witness: String,
    pub scope: String,
    pub subject: String,
    pub now: u64,
    pub satisfied_permille: u32,
    #[serde(default)]
    pub denominator: Option<Denominator>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Endorsed { lo_permille: u32, hi_permille: u32 },
    Withheld(&'static str),
    Malformed(&'static str),
}

impl Verdict {
    pub fn is_endorsed(&self) -> bool {
        matches!(self, Verdict::Endorsed { .. })
    }
}

/// The evidence-store seam. The judge is useless without a resolver,
/// and who may write evidence, persistence, and revocation are not
/// settled here — this trait makes that boundary explicit instead of
/// hiding a fixture map in production. The default organelle ships
/// an empty store (fail-closed: every pointer withheld
/// `unresolved-pointer`); a provisioned store is supplied by the
/// composing host via `organelle_with_store`.
pub trait EvidenceResolver: Send + Sync {
    fn resolve(&self, pointer: &str) -> Option<Evidence>;
}

/// In-memory resolver for fixtures and tests. Not a production
/// evidence store: no persistence, no write authority, no revocation.
#[derive(Debug, Default, Clone)]
pub struct InMemoryEvidenceStore {
    entries: HashMap<String, Evidence>,
}

impl InMemoryEvidenceStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, pointer: impl Into<String>, evidence: Evidence) -> Option<Evidence> {
        self.entries.insert(pointer.into(), evidence)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl EvidenceResolver for InMemoryEvidenceStore {
    fn resolve(&self, pointer: &str) -> Option<Evidence> {
        self.entries.get(pointer).cloned()
    }
}

fn resolve(
    store: &dyn EvidenceResolver,
    pointer: &str,
    kind: &str,
    c: &Claim,
) -> Result<Evidence, Verdict> {
    let ev = store
        .resolve(pointer)
        .ok_or(Verdict::Withheld("unresolved-pointer"))?;
    if !ids_equal(&ev.kind, kind) {
        return Err(Verdict::Withheld("pointer-kind-mismatch"));
    }
    if !ids_equal(&ev.scope, &c.scope) {
        return Err(Verdict::Withheld("scope-mismatch"));
    }
    if !ids_equal(&ev.subject, &c.subject) {
        return Err(Verdict::Withheld("subject-mismatch"));
    }
    if !ids_equal(&ev.witness, &c.witness) {
        return Err(Verdict::Withheld("witness-mismatch"));
    }
    if ev.expires <= c.now {
        return Err(Verdict::Withheld("evidence-expired"));
    }
    Ok(ev)
}

pub const THRESHOLD_PERMILLE: u32 = 800;

/// The fixed judge. Pure: same store contents + same claim = same
/// verdict, on every transport.
pub fn fixed_judge(store: &dyn EvidenceResolver, c: &Claim) -> Verdict {
    // Denominator provenance is typed; absence/incompleteness is malformed.
    let d = match &c.denominator {
        None => return Verdict::Malformed("denominator-missing"),
        Some(d) => d,
    };
    if d.population == 0 {
        return Verdict::Malformed("denominator-population-zero");
    }
    if normalize_id(&d.selection).is_empty() {
        return Verdict::Malformed("denominator-selection-missing");
    }
    if d.end <= d.start {
        return Verdict::Malformed("denominator-interval-invalid");
    }
    if !d.dedup {
        return Verdict::Malformed("denominator-dedup-missing");
    }
    if normalize_id(&d.excluded_strata).is_empty() {
        return Verdict::Malformed("denominator-excluded-strata-missing");
    }
    if !d.leavers_recorded {
        return Verdict::Malformed("denominator-leavers-missing");
    }
    if d.e_permille > 1000 {
        return Verdict::Malformed("denominator-e-out-of-range");
    }
    if d.expiry <= c.now {
        return Verdict::Malformed("denominator-expired");
    }
    if c.satisfied_permille > 1000 {
        return Verdict::Malformed("satisfaction-out-of-range");
    }
    // Every pointer class resolves with scope+subject+witness binding.
    if let Err(v) = resolve(store, &c.artifact, "artifact", c) {
        return v;
    }
    if let Err(v) = resolve(store, &c.probe, "probe", c) {
        return v;
    }
    // True satisfaction interval: width exactly e. No point score.
    // Both operands are range-checked above, so this cannot overflow.
    let included = 1000 - d.e_permille;
    let lo = c.satisfied_permille * included / 1000;
    let hi = lo + d.e_permille;
    if lo >= THRESHOLD_PERMILLE {
        Verdict::Endorsed {
            lo_permille: lo,
            hi_permille: hi,
        }
    } else {
        Verdict::Withheld("interval-below-threshold-or-unknown")
    }
}

/// Resolve both evidence pointers of a claim against the store
/// (kind + scope + subject + witness binding, unexpired). This is
/// the shell seam the `judge_v2` op composes with the lane-B core:
/// pointer binding first, denominator judgement second, so a v2
/// endorsement can never be minted on unresolved evidence. The
/// claim's denominator/satisfaction fields are not read here.
pub fn resolve_claim_pointers(store: &dyn EvidenceResolver, c: &Claim) -> Result<(), Verdict> {
    resolve(store, &c.artifact, "artifact", c)?;
    resolve(store, &c.probe, "probe", c)?;
    Ok(())
}

/// Consumer mapping onto `ontology-core` epistemic states. An
/// endorsement is an interval over a denominator, not a promotion:
/// it stays `Claimed` at most from this judge alone (`Proven`
/// remains the epistemic gate's quorum job). Withheld/malformed is
/// `Unknown`, never `Disproven` — absence of endorsement is not
/// refutation.
pub fn epistemic_state(verdict: &Verdict) -> ontology_core::EpistemicState {
    match verdict {
        Verdict::Endorsed { .. } => ontology_core::EpistemicState::Claimed,
        Verdict::Withheld(_) | Verdict::Malformed(_) => ontology_core::EpistemicState::Unknown,
    }
}

// ===========================================================================
// Lane-B denominator core (ported 2026-12-24, MUSE-40 lane 9)
// Source semantics: ~/workspace/ontology-wiring/lane-b-denominator/main.rs
// (968 LOC, ALL_CHECKS_PASS pass=59 mutants=29/29 enumerated=128).
// Governance: lane-B computational core, ref-ontology-judge production
// interface (EvidenceResolver shell above retained unchanged).
//
// Differences from lane-B, deliberate:
// - Identity comparison is normalization-aware (see `normalize_id`):
//   lane-B compared raw strings, so "op:Team" vs "op:team\u{200b}" were
//   distinct operators and operator-overlap could be evaded by respelling.
//   Here every id equality / duplicate check / graph lookup goes through
//   normalization. False-merge risk is accepted for operator/source/
//   audience/mechanism ids (they are minted identifiers, not prose);
//   witness/scope/subject binding in `resolve` uses the same rule.
// - Asserted-e compatibility is an explicit mode (`EMode::AssertedCompat`),
//   never inferred. In Derived mode an asserted e must match derived e
//   exactly (lane-B rule). Compat mode exists only for legacy records that
//   carry asserted e without counts; it still derives e when counts are
//   present and refuses when asserted and derived disagree by more than
//   the outward-rounding slack of 1 permille, and the returned
//   `DerivedVerdict.e_source` records which path produced e so compat use
//   is auditable, never silent.
// ===========================================================================

use std::collections::{HashMap as StdHashMap, HashSet};

/// Normalize an identifier for equality: trim, drop zero-width / BOM /
/// soft-hyphen / bidi-control chars, strip combining marks (U+0300..036F,
/// so NFD and NFC spellings collide), fold fullwidth ASCII to ASCII,
/// collapse internal whitespace runs to one space, Unicode-lowercase.
/// Not full NFKC (no new dependency); compatibility characters outside
/// fullwidth (ligatures, superscripts) remain distinct — documented limit.
pub fn normalize_id(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut last_space = true; // trims leading whitespace
    for ch in raw.chars() {
        let cp = ch as u32;
        // Wave163: extended invisibles (variation selectors
        // supplement, tag chars, word joiners, blank glyphs)
        // respelled identities past the overlap checks.
        if matches!(cp, 0x200B..=0x200F | 0x2028..=0x202E | 0x2060..=0x206F
            | 0xFE00..=0xFE0F | 0xFEFF | 0x00AD | 0x034F | 0x061C | 0x115F
            | 0x1160 | 0x17B4 | 0x17B5 | 0x180E | 0x2800 | 0x3164 | 0xFFA0
            | 0xE0001 | 0xE0020..=0xE007F | 0xE0100..=0xE01EF)
        {
            continue;
        }
        if (0x0300..=0x036F).contains(&cp) {
            continue;
        }
        let ch = if (0xFF01..=0xFF5E).contains(&cp) {
            char::from_u32(cp - 0xFEE0).unwrap_or(ch)
        } else if cp == 0x3000 {
            ' '
        } else {
            ch
        };
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
            continue;
        }
        last_space = false;
        // Confusable skeleton (issued-identity): Cyrillic/Greek
        // homoglyphs fold to their Latin lookalikes so a respelled
        // operator/source/witness cannot evade overlap or duplicate
        // checks (lane1b: homoglyph bypassed NFKC+casefold).
        let ch = match ch {
            '\u{0430}' | '\u{03B1}' => 'a', // Cyrillic/Greek a
            '\u{0435}' | '\u{03B5}' => 'e',
            '\u{043E}' | '\u{03BF}' => 'o',
            '\u{0440}' | '\u{03C1}' => 'p',
            '\u{0441}' => 'c',
            '\u{0445}' | '\u{03C7}' => 'x',
            '\u{0443}' => 'y',
            '\u{0456}' | '\u{0458}' => 'i',
            '\u{0455}' => 's',
            '\u{04BB}' => 'h',
            '\u{0410}' | '\u{0391}' => 'A',
            '\u{0412}' | '\u{0392}' => 'B',
            '\u{0415}' | '\u{0395}' => 'E',
            '\u{041A}' | '\u{039A}' => 'K',
            '\u{041C}' | '\u{039C}' => 'M',
            '\u{041D}' | '\u{0397}' => 'H',
            '\u{041E}' | '\u{039F}' => 'O',
            '\u{0420}' | '\u{03A1}' => 'P',
            '\u{0421}' => 'C',
            '\u{0422}' | '\u{03A4}' => 'T',
            '\u{0425}' | '\u{03A7}' => 'X',
            '\u{0406}' => 'I',
            '\u{0405}' => 'S',
            // Latin-1 accented letters fold to base so NFC and NFD
            // spellings collide (combining marks stripped above).
            '\u{00C0}'..='\u{00C5}' | '\u{00E0}'..='\u{00E5}' => 'a',
            '\u{00C8}'..='\u{00CB}' | '\u{00E8}'..='\u{00EB}' => 'e',
            '\u{00CC}'..='\u{00CF}' | '\u{00EC}'..='\u{00EF}' => 'i',
            '\u{00D2}'..='\u{00D6}' | '\u{00F2}'..='\u{00F6}' => 'o',
            '\u{00D9}'..='\u{00DC}' | '\u{00F9}'..='\u{00FC}' => 'u',
            '\u{00C7}' | '\u{00E7}' => 'c',
            '\u{00D1}' | '\u{00F1}' => 'n',
            '\u{00DD}' | '\u{00FD}' | '\u{00FF}' => 'y',
            _ => ch,
        };
        out.extend(ch.to_lowercase());
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn ids_equal(a: &str, b: &str) -> bool {
    normalize_id(a) == normalize_id(b)
}

fn has_dup_normalized(v: &[String]) -> bool {
    let mut seen: HashSet<String> = HashSet::with_capacity(v.len());
    v.iter().any(|x| !seen.insert(normalize_id(x)))
}

fn any_empty_normalized(v: &[String]) -> bool {
    v.iter().any(|x| normalize_id(x).is_empty())
}

fn contains_normalized(v: &[String], needle: &str) -> bool {
    let n = normalize_id(needle);
    v.iter().any(|x| normalize_id(x) == n)
}

/// Provenance DAG: node -> parents it was derived from. A denominator
/// source is downstream of the gate iff the gate is among its ancestors.
/// Node ids are stored normalized; two spellings of one id are a
/// duplicate-node error at build, not two nodes.
#[derive(Debug, Clone)]
pub struct ProvenanceGraph {
    index: StdHashMap<String, usize>,
    parents: Vec<Vec<usize>>,
    acyclic: bool,
}

impl ProvenanceGraph {
    pub fn build(entries: &[(String, Vec<String>)]) -> Result<Self, &'static str> {
        let mut index = StdHashMap::new();
        for (i, (id, _)) in entries.iter().enumerate() {
            let key = normalize_id(id);
            if key.is_empty() {
                return Err("provenance-empty-node-id");
            }
            if index.insert(key, i).is_some() {
                return Err("provenance-duplicate-node");
            }
        }
        let mut parents = Vec::with_capacity(entries.len());
        for (_, ps) in entries {
            let mut row = Vec::with_capacity(ps.len());
            for p in ps {
                match index.get(&normalize_id(p)) {
                    Some(&i) => row.push(i),
                    None => return Err("provenance-unknown-parent"),
                }
            }
            parents.push(row);
        }
        let acyclic = !detect_cycle(&parents);
        Ok(Self {
            index,
            parents,
            acyclic,
        })
    }

    fn node(&self, id: &str) -> Option<usize> {
        self.index.get(&normalize_id(id)).copied()
    }

    pub fn has_cycle(&self) -> bool {
        !self.acyclic
    }

    fn ancestors(&self, start: usize) -> Vec<usize> {
        let mut seen: Vec<usize> = Vec::new();
        let mut big: Option<HashSet<usize>> = None;
        let mut stack = vec![start];
        while let Some(n) = stack.pop() {
            let fresh = match &mut big {
                Some(set) => set.insert(n),
                None if seen.len() >= 128 => {
                    let mut set: HashSet<usize> = seen.iter().copied().collect();
                    let fresh = set.insert(n);
                    big = Some(set);
                    fresh
                }
                None => {
                    if seen.contains(&n) {
                        false
                    } else {
                        seen.push(n);
                        true
                    }
                }
            };
            if fresh {
                if big.is_some() {
                    seen.push(n);
                }
                stack.extend_from_slice(&self.parents[n]);
            }
        }
        seen
    }
}

fn detect_cycle(parents: &[Vec<usize>]) -> bool {
    #[derive(Clone, Copy, PartialEq)]
    enum Colour {
        White,
        Grey,
        Black,
    }
    let mut colour = vec![Colour::White; parents.len()];
    for start in 0..parents.len() {
        if colour[start] != Colour::White {
            continue;
        }
        let mut stack: Vec<(usize, usize)> = vec![(start, 0)];
        colour[start] = Colour::Grey;
        while let Some(&(n, pos)) = stack.last() {
            if pos < parents[n].len() {
                let par = parents[n][pos];
                stack.last_mut().unwrap().1 += 1;
                match colour[par] {
                    Colour::Grey => return true,
                    Colour::White => {
                        colour[par] = Colour::Grey;
                        stack.push((par, 0));
                    }
                    Colour::Black => {}
                }
            } else {
                colour[n] = Colour::Black;
                stack.pop();
            }
        }
    }
    false
}

/// One excluded stratum: count excluded from the observed population,
/// outcome unknown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stratum {
    pub name: String,
    pub count: u64,
}

/// Count-based denominator (lane-B record). e is derived from counts,
/// never trusted from prose; `selection_label` is asserted prose and is
/// never read by the predicate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DenominatorV2 {
    pub included: u64,
    pub excluded_strata: Vec<Stratum>,
    pub leavers: u64,
    pub leavers_recorded: bool,
    pub dedup: bool,
    pub satisfied_permille: u32,
    #[serde(default)]
    pub asserted_e_permille: Option<u32>,
    pub selection_mechanism: String,
    #[serde(default)]
    pub selection_label: String,
    pub gate_id: String,
    pub gate_mechanism: String,
    pub denominator_operators: Vec<String>,
    pub gate_operators: Vec<String>,
    pub denominator_sources: Vec<String>,
    pub audience: Vec<String>,
    pub start: u64,
    pub end: u64,
    pub expiry: u64,
}

/// Claim binding for the v2 judge: which gate, which affected audience,
/// which window. Pointer/evidence binding stays with the shell
/// (`fixed_judge` / `EvidenceResolver`); compose both for production.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimBinding {
    pub gate_id: String,
    pub affected_audience: Vec<String>,
    pub window_start: u64,
    pub window_end: u64,
    pub now: u64,
}

/// How e may be obtained. `Derived` is the lane-B rule and the default
/// for new records. `AssertedCompat` is an explicit, auditable escape
/// for legacy records carrying asserted e without counts; it is never
/// inferred from record shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EMode {
    Derived,
    AssertedCompat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ESource {
    Derived,
    AssertedCompat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedVerdict {
    pub verdict: Verdict,
    /// Derived (or compat-asserted) e when it could be established.
    pub e_permille: Option<u32>,
    pub e_source: Option<ESource>,
}

impl DerivedVerdict {
    fn plain(verdict: Verdict) -> Self {
        Self {
            verdict,
            e_permille: None,
            e_source: None,
        }
    }
}

/// Derived e: ceil(1000 * unknown / total), unknown = excluded strata
///   + leavers. Ceil so the bound is never understated by rounding.
///
/// Returns (e_permille, unknown, total).
pub fn derive_e(d: &DenominatorV2) -> Result<(u32, u64, u64), &'static str> {
    let mut unknown: u64 = d.leavers;
    for s in &d.excluded_strata {
        unknown = unknown
            .checked_add(s.count)
            .ok_or("denominator-count-overflow")?;
    }
    let total = d
        .included
        .checked_add(unknown)
        .ok_or("denominator-count-overflow")?;
    if total == 0 {
        return Err("denominator-population-zero");
    }
    let e = ((unknown as u128 * 1000).div_ceil(total as u128)) as u32;
    Ok((e, unknown, total))
}

/// Exact outward-rounded interval: lo = floor(sat*included/total);
/// hi = ceil((sat*included + 1000*unknown)/total), capped at 1000.
pub fn interval_v2(d: &DenominatorV2, unknown: u64, total: u64) -> (u32, u32) {
    // Wave163: total=0 panicked (division by zero); an unknown
    // denominator is the full interval, never a point.
    if total == 0 {
        return (0, 1000);
    }
    let sat = d.satisfied_permille.min(1000) as u128;
    let lo = (sat * d.included as u128 / total as u128) as u32;
    let hi = ((sat * d.included as u128 + 1000 * unknown as u128).div_ceil(total as u128)) as u32;
    (lo.min(1000), hi.min(1000).max(lo.min(1000)))
}

/// Independence predicate: Ok only when every leg is positively
/// established; unknown provenance withholds rather than passing.
/// All id comparisons are normalization-aware.
pub fn independence(g: &ProvenanceGraph, d: &DenominatorV2) -> Result<(), Verdict> {
    if g.has_cycle() {
        return Err(Verdict::Malformed("provenance-cycle"));
    }
    if ids_equal(&d.selection_mechanism, &d.gate_mechanism)
        || ids_equal(&d.selection_mechanism, &d.gate_id)
    {
        return Err(Verdict::Withheld("shared-gate-selection-mechanism"));
    }
    if d.gate_operators
        .iter()
        .any(|o| contains_normalized(&d.denominator_operators, o))
    {
        return Err(Verdict::Withheld("operator-overlap-denominator-gate"));
    }
    let gate_node = match g.node(&d.gate_id) {
        Some(n) => n,
        None => return Err(Verdict::Withheld("gate-not-in-provenance-graph")),
    };
    for src in &d.denominator_sources {
        let node = match g.node(src) {
            Some(n) => n,
            None => {
                return Err(Verdict::Withheld(
                    "denominator-source-not-in-provenance-graph",
                ))
            }
        };
        if g.ancestors(node).contains(&gate_node) {
            return Err(Verdict::Withheld("denominator-source-downstream-of-gate"));
        }
    }
    Ok(())
}

/// Lane-B judge over a count-based denominator. Structural
/// completeness is Malformed; binding/independence failures Withheld;
/// endorsement is the exact interval clearing the threshold.
pub fn judge_v2(
    g: &ProvenanceGraph,
    c: &ClaimBinding,
    d: &DenominatorV2,
    mode: EMode,
) -> DerivedVerdict {
    macro_rules! malformed {
        ($r:expr) => {
            return DerivedVerdict::plain(Verdict::Malformed($r))
        };
    }
    if d.included == 0 {
        malformed!("denominator-included-zero");
    }
    if normalize_id(&d.selection_mechanism).is_empty()
        || normalize_id(&d.gate_mechanism).is_empty()
        || normalize_id(&d.gate_id).is_empty()
    {
        malformed!("denominator-mechanism-or-gate-id-missing");
    }
    if d.denominator_operators.is_empty() || d.gate_operators.is_empty() {
        malformed!("operator-set-empty-unknown-is-not-disjoint");
    }
    if d.denominator_sources.is_empty() {
        malformed!("denominator-source-missing");
    }
    if any_empty_normalized(&d.denominator_operators)
        || any_empty_normalized(&d.gate_operators)
        || any_empty_normalized(&d.denominator_sources)
        || any_empty_normalized(&d.audience)
    {
        malformed!("empty-id-in-denominator-record");
    }
    // Wave163: empty audience / empty or duplicate affected
    // audience endorsed vacuously.
    if d.audience.is_empty()
        || c.affected_audience.is_empty()
        || any_empty_normalized(&c.affected_audience)
        || has_dup_normalized(&c.affected_audience)
    {
        malformed!("audience-empty-or-duplicate");
    }
    if has_dup_normalized(&d.denominator_operators)
        || has_dup_normalized(&d.gate_operators)
        || has_dup_normalized(&d.denominator_sources)
        || has_dup_normalized(&d.audience)
    {
        malformed!("duplicate-id-in-denominator-record");
    }
    if d.excluded_strata
        .iter()
        .any(|s| normalize_id(&s.name).is_empty())
        || has_dup_normalized(
            &d.excluded_strata
                .iter()
                .map(|s| s.name.clone())
                .collect::<Vec<_>>(),
        )
    {
        malformed!("excluded-strata-name-empty-or-duplicate");
    }
    if !d.dedup {
        malformed!("denominator-dedup-missing");
    }
    if !d.leavers_recorded {
        malformed!("denominator-leavers-not-recorded");
    }
    if d.satisfied_permille > 1000 {
        malformed!("satisfaction-out-of-range");
    }
    if d.end <= d.start || c.window_end <= c.window_start {
        malformed!("temporal-interval-invalid");
    }
    if d.expiry <= c.now {
        malformed!("denominator-expired");
    }
    // e: derived from counts. Asserted e must match exactly in Derived
    // mode. Compat mode: counts absent (included==0 and no strata and
    // leavers==0) may use asserted e, recorded as AssertedCompat;
    // counts present still derive, and asserted may differ by at most
    // the 1-permille outward-rounding slack.
    let counts_present = d.included > 0 || !d.excluded_strata.is_empty() || d.leavers > 0;
    let (e, unknown, total, e_source) = if counts_present {
        let (e, unknown, total) = match derive_e(d) {
            Ok(v) => v,
            Err(r) => malformed!(r),
        };
        if let Some(asserted) = d.asserted_e_permille {
            let ok = match mode {
                EMode::Derived => asserted == e,
                EMode::AssertedCompat => asserted.abs_diff(e) <= 1,
            };
            if !ok {
                malformed!("asserted-e-inconsistent-with-derived-e");
            }
        }
        (e, unknown, total, ESource::Derived)
    } else {
        match (mode, d.asserted_e_permille) {
            (EMode::AssertedCompat, Some(asserted)) if asserted <= 1000 => {
                // No counts: interval from asserted e exactly as the
                // legacy fixed_judge computes it.
                let included = 1000 - asserted;
                let lo = d.satisfied_permille * included / 1000;
                let hi = (lo + asserted).min(1000);
                // Asserted-e compat NEVER endorses (lane1b parity:
                // asserted e=0 endorsed [950,950] against honest
                // [760,960]). Derived e only can endorse; compat
                // records the would-be interval in e_source audit
                // and withholds.
                let _ = (lo, hi);
                let verdict = Verdict::Withheld("asserted-e-compat-not-endorsable");
                // Binding + independence still apply in compat mode.
                if let Err(v) = binding_and_independence(g, c, d) {
                    return DerivedVerdict {
                        verdict: v,
                        e_permille: Some(asserted),
                        e_source: Some(ESource::AssertedCompat),
                    };
                }
                return DerivedVerdict {
                    verdict,
                    e_permille: Some(asserted),
                    e_source: Some(ESource::AssertedCompat),
                };
            }
            _ => malformed!("denominator-counts-missing"),
        }
    };
    if let Err(v) = binding_and_independence(g, c, d) {
        return DerivedVerdict {
            verdict: v,
            e_permille: Some(e),
            e_source: Some(e_source),
        };
    }
    let (lo, hi) = interval_v2(d, unknown, total);
    let verdict = if lo >= THRESHOLD_PERMILLE {
        Verdict::Endorsed {
            lo_permille: lo,
            hi_permille: hi,
        }
    } else {
        Verdict::Withheld("interval-below-threshold-or-unknown")
    };
    DerivedVerdict {
        verdict,
        e_permille: Some(e),
        e_source: Some(e_source),
    }
}

fn binding_and_independence(
    g: &ProvenanceGraph,
    c: &ClaimBinding,
    d: &DenominatorV2,
) -> Result<(), Verdict> {
    if !ids_equal(&d.gate_id, &c.gate_id) {
        return Err(Verdict::Withheld("denominator-judges-a-different-gate"));
    }
    if d.start > c.window_start || d.end < c.window_end {
        return Err(Verdict::Withheld(
            "denominator-window-does-not-cover-claim-window",
        ));
    }
    if c.affected_audience
        .iter()
        .any(|a| !contains_normalized(&d.audience, a))
    {
        return Err(Verdict::Withheld(
            "affected-audience-excluded-from-denominator",
        ));
    }
    independence(g, d)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombinedVerdict {
    pub verdict: Verdict,
    pub e_permille: Option<u32>,
    pub tightened: bool,
    pub warning: Option<&'static str>,
}

fn correlation(g: &ProvenanceGraph, a: &DenominatorV2, b: &DenominatorV2) -> Option<&'static str> {
    if b.denominator_sources
        .iter()
        .any(|s| contains_normalized(&a.denominator_sources, s))
    {
        return Some("correlated-shared-source-no-tightening");
    }
    if b.denominator_operators
        .iter()
        .any(|o| contains_normalized(&a.denominator_operators, o))
    {
        return Some("correlated-shared-operator-no-tightening");
    }
    if ids_equal(&a.selection_mechanism, &b.selection_mechanism) {
        return Some("correlated-shared-selection-mechanism-no-tightening");
    }
    let ancestors_of = |d: &DenominatorV2| -> Vec<usize> {
        let mut all: Vec<usize> = Vec::new();
        for s in &d.denominator_sources {
            if let Some(n) = g.node(s) {
                for anc in g.ancestors(n) {
                    if !all.contains(&anc) {
                        all.push(anc);
                    }
                }
            }
        }
        all
    };
    let (aa, bb) = (ancestors_of(a), ancestors_of(b));
    let common = if aa.len() > 128 {
        let set: HashSet<usize> = aa.iter().copied().collect();
        bb.iter().any(|x| set.contains(x))
    } else {
        bb.iter().any(|x| aa.contains(x))
    };
    if common {
        return Some("correlated-common-provenance-ancestor-no-tightening");
    }
    None
}

/// Two denominators: correlated => union, no tightening, warning;
/// independent => intersection, empty intersection withholds.
pub fn combine_v2(
    g: &ProvenanceGraph,
    c: &ClaimBinding,
    a: &DenominatorV2,
    b: &DenominatorV2,
    mode: EMode,
) -> CombinedVerdict {
    let va = judge_v2(g, c, a, mode);
    let (lo_a, hi_a, e_a) = match va.verdict {
        Verdict::Endorsed {
            lo_permille,
            hi_permille,
        } => (
            lo_permille,
            hi_permille,
            va.e_permille.unwrap_or(hi_permille - lo_permille),
        ),
        other => {
            return CombinedVerdict {
                verdict: other,
                e_permille: va.e_permille,
                tightened: false,
                warning: Some("first-denominator-not-endorsable"),
            }
        }
    };
    let vb = judge_v2(g, c, b, mode);
    let (lo_b, hi_b, e_b) = match vb.verdict {
        Verdict::Endorsed {
            lo_permille,
            hi_permille,
        } => (
            lo_permille,
            hi_permille,
            vb.e_permille.unwrap_or(hi_permille - lo_permille),
        ),
        other => {
            return CombinedVerdict {
                verdict: other,
                e_permille: vb.e_permille,
                tightened: false,
                warning: Some("second-denominator-not-endorsable"),
            }
        }
    };
    if let Some(w) = correlation(g, a, b) {
        let (lo, hi) = (lo_a.min(lo_b), hi_a.max(hi_b));
        let verdict = if lo >= THRESHOLD_PERMILLE {
            Verdict::Endorsed {
                lo_permille: lo,
                hi_permille: hi,
            }
        } else {
            Verdict::Withheld("correlated-union-below-threshold")
        };
        return CombinedVerdict {
            verdict,
            e_permille: Some(e_a.max(e_b)),
            tightened: false,
            warning: Some(w),
        };
    }
    let (lo, hi) = (lo_a.max(lo_b), hi_a.min(hi_b));
    if lo > hi {
        return CombinedVerdict {
            verdict: Verdict::Withheld("independent-denominators-disjoint-intervals"),
            e_permille: None,
            tightened: false,
            warning: Some("inconsistent-denominators"),
        };
    }
    CombinedVerdict {
        verdict: Verdict::Endorsed {
            lo_permille: lo,
            hi_permille: hi,
        },
        e_permille: Some(hi - lo),
        tightened: (hi - lo) < (hi_a - lo_a).min(hi_b - lo_b),
        warning: None,
    }
}

#[cfg(test)]
mod lane_b_differential_tests {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }
    fn graph() -> ProvenanceGraph {
        ProvenanceGraph::build(&[
            ("census-registry".into(), vec![]),
            ("access-log".into(), ids(&["census-registry"])),
            ("postal-frame".into(), vec![]),
            ("survey-returns".into(), ids(&["postal-frame"])),
            ("registry-extract".into(), ids(&["census-registry"])),
            ("gate-input-telemetry".into(), vec![]),
            ("gate:transit-access".into(), ids(&["gate-input-telemetry"])),
            ("gate-pass-list".into(), ids(&["gate:transit-access"])),
            ("pass-list-export".into(), ids(&["gate-pass-list"])),
        ])
        .unwrap()
    }
    fn claim() -> ClaimBinding {
        ClaimBinding {
            gate_id: "gate:transit-access".into(),
            affected_audience: ids(&["riders", "wheelchair-users", "night-shift-workers"]),
            window_start: 10,
            window_end: 90,
            now: 100,
        }
    }
    // Lane-B denom_a: e=50, interval [855,905].
    fn denom_a() -> DenominatorV2 {
        DenominatorV2 {
            included: 9500,
            excluded_strata: vec![
                Stratum {
                    name: "non-attempters".into(),
                    count: 300,
                },
                Stratum {
                    name: "unreachable".into(),
                    count: 200,
                },
            ],
            leavers: 0,
            leavers_recorded: true,
            dedup: true,
            satisfied_permille: 900,
            asserted_e_permille: Some(50),
            selection_mechanism: "mech:access-record-sample".into(),
            selection_label: "independent-access-records".into(),
            gate_id: "gate:transit-access".into(),
            gate_mechanism: "mech:gate-check".into(),
            denominator_operators: ids(&["op:denom-team", "op:denom-analyst"]),
            gate_operators: ids(&["op:gate-team"]),
            denominator_sources: ids(&["access-log"]),
            audience: ids(&[
                "riders",
                "wheelchair-users",
                "night-shift-workers",
                "visitors",
            ]),
            start: 10,
            end: 90,
            expiry: 200,
        }
    }
    // Lane-B denom_b: e=80, interval [883,964], disjoint provenance.
    fn denom_b() -> DenominatorV2 {
        let mut d = denom_a();
        d.included = 9200;
        d.excluded_strata = vec![Stratum {
            name: "non-respondents".into(),
            count: 600,
        }];
        d.leavers = 200;
        d.satisfied_permille = 960;
        d.asserted_e_permille = Some(80);
        d.selection_mechanism = "mech:survey-sample".into();
        d.denominator_operators = ids(&["op:survey-team"]);
        d.denominator_sources = ids(&["survey-returns"]);
        d
    }
    fn endorsed(v: &DerivedVerdict) -> bool {
        v.verdict.is_endorsed()
    }

    #[test]
    fn differential_valid_a_and_b() {
        let g = graph();
        let v = judge_v2(&g, &claim(), &denom_a(), EMode::Derived);
        assert_eq!(
            v.verdict,
            Verdict::Endorsed {
                lo_permille: 855,
                hi_permille: 905
            }
        );
        assert_eq!(v.e_permille, Some(50));
        assert_eq!(v.e_source, Some(ESource::Derived));
        let v = judge_v2(&g, &claim(), &denom_b(), EMode::Derived);
        assert_eq!(
            v.verdict,
            Verdict::Endorsed {
                lo_permille: 883,
                hi_permille: 964
            }
        );
        assert_eq!(v.e_permille, Some(80));
    }

    #[test]
    fn differential_anchor_95_20_withheld_exact_interval() {
        // 95% observed, 20% excluded: [760,960], withheld at 800.
        let mut d = denom_a();
        d.included = 8000;
        d.excluded_strata = vec![Stratum {
            name: "excluded".into(),
            count: 2000,
        }];
        d.satisfied_permille = 950;
        d.asserted_e_permille = Some(200);
        let v = judge_v2(&graph(), &claim(), &d, EMode::Derived);
        assert_eq!(
            v.verdict,
            Verdict::Withheld("interval-below-threshold-or-unknown")
        );
        assert_eq!(interval_v2(&d, 2000, 10000), (760, 960));
    }

    #[test]
    fn regression_asserted_e_attack_never_endorses() {
        // Lane1b PROVEN: asserted e=0 endorsed [950,950] in legacy judge.
        let mut d = denom_a();
        d.included = 8000;
        d.excluded_strata = vec![Stratum {
            name: "excluded".into(),
            count: 2000,
        }];
        d.satisfied_permille = 950;
        d.asserted_e_permille = Some(0);
        for mode in [EMode::Derived, EMode::AssertedCompat] {
            assert!(
                !endorsed(&judge_v2(&graph(), &claim(), &d, mode)),
                "{mode:?}"
            );
        }
        // Counts absent + compat + asserted e=0: still never endorses.
        let mut d = denom_a();
        d.included = 0;
        d.excluded_strata = vec![];
        d.leavers = 0;
        d.satisfied_permille = 950;
        d.asserted_e_permille = Some(0);
        assert!(!endorsed(&judge_v2(
            &graph(),
            &claim(),
            &d,
            EMode::AssertedCompat
        )));
    }

    #[test]
    fn regression_included_zero_pinned_malformed_all_modes() {
        let mut d = denom_a();
        d.included = 0;
        for mode in [EMode::Derived, EMode::AssertedCompat] {
            assert_eq!(
                judge_v2(&graph(), &claim(), &d, mode).verdict,
                Verdict::Malformed("denominator-included-zero")
            );
        }
    }

    #[test]
    fn regression_duplicate_ids_rejected() {
        for mutate in [
            |d: &mut DenominatorV2| d.denominator_operators = ids(&["op:x", "op:x"]),
            |d: &mut DenominatorV2| d.denominator_sources = ids(&["access-log", "access-log"]),
            |d: &mut DenominatorV2| d.audience.push("riders".into()),
            |d: &mut DenominatorV2| {
                d.excluded_strata.push(Stratum {
                    name: "unreachable".into(),
                    count: 1,
                })
            },
        ] {
            let mut d = denom_a();
            mutate(&mut d);
            assert!(!endorsed(&judge_v2(&graph(), &claim(), &d, EMode::Derived)));
        }
    }

    #[test]
    fn regression_identity_aliasing_cannot_evade() {
        // Case / zero-width / whitespace / fullwidth / homoglyph respellings
        // of a gate operator must still register as operator overlap.
        for alias in [
            "OP:GATE-TEAM",
            "op:gate-team\u{200b}",
            " op:gate-team ",
            "\u{ff4f}\u{ff50}:gate-team", // fullwidth op
            "\u{043e}p:gate-team",        // Cyrillic o homoglyph
            "op:g\u{0430}te-team",        // Cyrillic a homoglyph
            "op:gate-te\u{0430}m",
        ] {
            let mut d = denom_a();
            d.denominator_operators = vec![alias.to_string()];
            assert_eq!(
                judge_v2(&graph(), &claim(), &d, EMode::Derived).verdict,
                Verdict::Withheld("operator-overlap-denominator-gate"),
                "alias {alias:?}"
            );
        }
        // Duplicate under respelling is a duplicate.
        let mut d = denom_a();
        d.denominator_operators = ids(&["op:denom-team", "OP:DENOM-TEAM\u{200d}"]);
        assert_eq!(
            judge_v2(&graph(), &claim(), &d, EMode::Derived).verdict,
            Verdict::Malformed("duplicate-id-in-denominator-record")
        );
        // Graph node respelling: duplicate node at build; source lookup
        // by respelled id still finds downstream-of-gate.
        assert!(ProvenanceGraph::build(&[
            ("access-log".into(), vec![]),
            ("ACCESS-LOG\u{200b}".into(), vec![]),
        ])
        .is_err());
        let mut d = denom_a();
        d.denominator_sources = ids(&["PASS-LIST-EXPORT"]);
        assert_eq!(
            judge_v2(&graph(), &claim(), &d, EMode::Derived).verdict,
            Verdict::Withheld("denominator-source-downstream-of-gate")
        );
        // Normalize unit checks.
        assert_eq!(normalize_id("  Op:\u{0430}  B\u{200b} "), "op:a b");
        assert_eq!(normalize_id("cafe\u{0301}"), normalize_id("caf\u{00e9}"));
    }

    #[test]
    fn differential_enumerated_128_exactly_one_endorsed() {
        let g = graph();
        let mut endorsed_count = 0;
        for bits in 0..128u32 {
            let mut d = denom_a();
            if bits & 1 != 0 {
                d.selection_mechanism = d.gate_mechanism.clone();
            }
            if bits & 2 != 0 {
                d.gate_operators.push("op:denom-team".into());
            }
            if bits & 4 != 0 {
                d.denominator_sources = ids(&["pass-list-export"]);
            }
            if bits & 8 != 0 {
                d.audience.retain(|a| a != "wheelchair-users");
            }
            if bits & 16 != 0 {
                d.asserted_e_permille = Some(10);
            }
            if bits & 32 != 0 {
                d.leavers_recorded = false;
            }
            if bits & 64 != 0 {
                d.start = 100;
                d.end = 180;
            }
            if endorsed(&judge_v2(&g, &claim(), &d, EMode::Derived)) {
                endorsed_count += 1;
            }
        }
        assert_eq!(endorsed_count, 1);
    }

    #[test]
    fn differential_combine_correlation_and_intersection() {
        let g = graph();
        let c = combine_v2(&g, &claim(), &denom_a(), &denom_b(), EMode::Derived);
        assert_eq!(
            c.verdict,
            Verdict::Endorsed {
                lo_permille: 883,
                hi_permille: 905
            }
        );
        assert!(c.tightened && c.warning.is_none());
        // Shared source: union, no tightening.
        let mut b = denom_b();
        b.denominator_sources = ids(&["access-log"]);
        let c = combine_v2(&g, &claim(), &denom_a(), &b, EMode::Derived);
        assert_eq!(
            c.verdict,
            Verdict::Endorsed {
                lo_permille: 855,
                hi_permille: 964
            }
        );
        assert!(!c.tightened);
        assert_eq!(c.warning, Some("correlated-shared-source-no-tightening"));
        // Common provenance ancestor, distinct sources.
        let mut b = denom_b();
        b.denominator_sources = ids(&["registry-extract"]);
        let c = combine_v2(&g, &claim(), &denom_a(), &b, EMode::Derived);
        assert!(!c.tightened);
        assert_eq!(
            c.warning,
            Some("correlated-common-provenance-ancestor-no-tightening")
        );
        // Correlated via respelled operator (alias stuffing).
        let mut b = denom_b();
        b.denominator_operators = ids(&["OP:DENOM-TEAM\u{200b}"]);
        let c = combine_v2(&g, &claim(), &denom_a(), &b, EMode::Derived);
        assert!(!c.tightened);
        assert_eq!(c.warning, Some("correlated-shared-operator-no-tightening"));
    }

    #[test]
    fn differential_exact_interval_outward_rounding() {
        // hi must never understate: exact rational containment sweep.
        for included in [1u64, 7, 100, 999, 5000, 9500, 12345] {
            for unknown in [0u64, 1, 3, 50, 333, 1000, 9999] {
                for sat in [0u32, 1, 500, 900, 999, 1000] {
                    let mut d = denom_a();
                    d.included = included;
                    d.excluded_strata = vec![Stratum {
                        name: "x".into(),
                        count: unknown,
                    }];
                    d.leavers = 0;
                    d.satisfied_permille = sat;
                    let (e, unk, total) = derive_e(&d).unwrap();
                    let (lo, hi) = interval_v2(&d, unk, total);
                    assert!(lo as u128 * total as u128 <= sat as u128 * included as u128);
                    assert!(
                        hi as u128 * total as u128
                            >= sat as u128 * included as u128 + 1000 * unk as u128
                    );
                    assert!(lo <= hi && hi <= 1000 && hi - lo <= e + 1);
                }
            }
        }
    }
}
