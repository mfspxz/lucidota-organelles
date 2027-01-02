//! wreck-graph: the change graph and conflict classifier.
//!
//! Nodes: changes, files, symbols, contracts, invariants.
//! Edges: modifies, affects, depends-on.
//!
//! The product thesis in one function: TEXTUAL CONFLICT != SEMANTIC CONFLICT.
//! Two agents editing the same file in disjoint regions are compatible;
//! two agents touching the same invariant from different files are not.
//! Classification is a deterministic approximation with explicit evidence —
//! never an LLM oracle.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use wreck_protocol::{ConflictKind, ConflictRef, ScopeItem};

/// Wave93: format/bidi/separator characters that mint lookalike
/// identities without being `char::is_control`.
fn is_invisible(c: char) -> bool {
    // Wave127: extended invisible set (variation selectors, tag
    // chars, Hangul fillers, grapheme joiner, braille blank, ...).
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}

/// Wave93: identity comparison key — padded or invisible-padded
/// variants of a contract/invariant/symbol/dependency are the
/// same identity, not an evasion.
fn canonical_key(s: &str) -> String {
    s.trim().chars().filter(|c| !is_invisible(*c)).collect()
}

/// Wave93: conflict details echoed rule reasons/paths/invariants
/// unbounded with control/bidi verbatim.
fn bounded_detail(s: String) -> String {
    let mut out: String = s
        .chars()
        .take(384)
        .map(|c| {
            if c.is_control() || is_invisible(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 384 {
        out.push('…');
    }
    out
}

/// Wave93: lexical path normalization for policy measurement and
/// textual overlap — `./src/x`, `src//x`, `src/a/../x` and
/// `src\x` are the same file as `src/x`; measuring the raw
/// string let every spelling bypass file patterns.
fn normalize_path(path: &str) -> String {
    // Wave164: absolute and drive-prefixed spellings of the same
    // repo file measured as different files. Strip the root/drive
    // prefix so every spelling normalizes to the repo-relative path.
    let replaced: String = path
        .replace('\\', "/")
        .chars()
        .filter(|c| !is_invisible(*c))
        .collect();
    let replaced = match replaced.as_bytes() {
        [drive, b':', b'/', ..] if drive.is_ascii_alphabetic() => replaced[2..].to_string(),
        _ => replaced,
    };
    let absolute = replaced.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in replaced.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|p| *p != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            _ => parts.push(part),
        }
    }
    let _ = absolute;
    parts.join("/")
}

/// One file's changed line ranges, in the *new* (head) revision numbering
/// for added lines and the *base* numbering for removed lines.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileChange {
    pub path: String,
    pub added: Vec<(u32, u32)>,   // inclusive ranges, head numbering
    pub removed: Vec<(u32, u32)>, // inclusive ranges, base numbering
}

impl FileChange {
    fn overlaps(&self, other: &FileChange) -> bool {
        if normalize_path(&self.path) != normalize_path(&other.path) {
            return false;
        }
        // Conservative: any range intersection on either side counts.
        // Removed-vs-removed overlap = both deleted the same base lines.
        // Added-vs-added overlap = both wrote the same head region.
        // Cross overlap (added vs removed) = one rewrote what the other deleted.
        ranges_overlap(&self.added, &other.added)
            || ranges_overlap(&self.removed, &other.removed)
            || ranges_overlap(&self.added, &other.removed)
            || ranges_overlap(&self.removed, &other.added)
    }
}

fn ranges_overlap(a: &[(u32, u32)], b: &[(u32, u32)]) -> bool {
    // Wave60: line ranges are 1-indexed inclusive; inverted (40,10)
    // or zero-based (0,0) ranges are empty and overlap nothing —
    // the raw interval test phantom-overlapped them.
    // Wave93: the pairwise test was O(n*m) — 300k disjoint ranges
    // per side hung classify. Merge each side and sweep.
    fn merged(ranges: &[(u32, u32)]) -> Vec<(u32, u32)> {
        let mut valid: Vec<(u32, u32)> = ranges
            .iter()
            .copied()
            .filter(|(s, e)| *s >= 1 && s <= e)
            .collect();
        valid.sort_unstable();
        let mut out: Vec<(u32, u32)> = Vec::with_capacity(valid.len());
        for (s, e) in valid {
            match out.last_mut() {
                Some((_, last_e)) if s <= last_e.saturating_add(1) => {
                    *last_e = (*last_e).max(e);
                }
                _ => out.push((s, e)),
            }
        }
        out
    }
    let (a, b) = (merged(a), merged(b));
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].0 <= b[j].1 && b[j].0 <= a[i].1 {
            return true;
        }
        if a[i].1 < b[j].1 {
            i += 1;
        } else {
            j += 1;
        }
    }
    false
}

/// The adapter-facing view of one change: what it touches, what it claims,
/// what it needs. Built by the substrate adapter from (base, head).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeView {
    pub change_id: String,
    pub files: Vec<FileChange>,
    pub symbols: Vec<String>,
    pub invariants: Vec<String>,
    pub contracts: Vec<String>,
    pub dependencies: Vec<String>,
    /// Files deliberately not measured, with the reason.
    /// Cycle-15 (OS artifact-sync pattern): oversized *content* is skipped
    /// with a warn; oversized *envelopes* are rejected. The skip travels
    /// with the view so the governor can record it in provenance instead
    /// of silently dropping evidence.
    #[serde(default)]
    pub skipped: Vec<SkippedFile>,
    /// Blob provenance emitted by the fetch layer at read time
    /// (cycle-19, observation-log pattern): one entry per blob whose bytes
    /// were actually read to build this view — old and new sides each get
    /// an entry, absent sides and cap-rejected sides get none. The hash
    /// binds the exact bytes read, never a claimed digest. The governor
    /// consumes these entries into the decision's provenance; it never
    /// synthesizes Blob entries itself. Empty when the view was built
    /// without blob fetches (e.g. local git plumbing) — honest absence,
    /// not a gap to fill with guesses.
    #[serde(default)]
    pub blob_provenance: Vec<wreck_protocol::ProvenanceEntry>,
}

/// One file the adapter skipped measuring.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkippedFile {
    pub path: String,
    pub reason: String,
}

impl ChangeView {
    /// Derive the mechanical parts from a protocol ChangeClaim's scope.
    pub fn from_scope(change_id: &str, scope: &[ScopeItem]) -> Self {
        let mut v = ChangeView {
            change_id: change_id.to_string(),
            ..Default::default()
        };
        // Wave93: dedup membership was a linear scan per item.
        let mut seen_files: HashSet<String> = HashSet::new();
        let mut seen_symbols: HashSet<String> = HashSet::new();
        let mut seen_contracts: HashSet<String> = HashSet::new();
        for s in scope {
            match s {
                ScopeItem::File { path } => {
                    if seen_files.insert(normalize_path(path)) {
                        v.files.push(FileChange {
                            path: path.clone(),
                            added: vec![],
                            removed: vec![],
                        });
                    }
                }
                // Wave60: dedup symbols/contracts like files already
                // were; duplicates duplicated downstream conflicts.
                // Wave127: padded/invisible variants duplicated.
                ScopeItem::Symbol { name } => {
                    let key = canonical_key(name);
                    if !key.is_empty() && seen_symbols.insert(key.clone()) {
                        v.symbols.push(key);
                    }
                }
                ScopeItem::Contract { id } => {
                    let key = canonical_key(id);
                    if !key.is_empty() && seen_contracts.insert(key.clone()) {
                        v.contracts.push(key);
                    }
                }
            }
        }
        v
    }
}

/// A policy rule: a scope pattern no change may touch.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyRule {
    pub id: String,
    pub forbidden_contract: String,
    pub reason: String,
    /// File path patterns that IMPLY touching this contract, measured from
    /// the diff — not agent-declared. Supports `*` suffix for prefix match
    /// (e.g. "src/auth*") and exact match otherwise. Empty = no measurement
    /// (relies on honest declaration; documented limitation).
    /// REDTEAM (spree A2): without this, a malicious agent bypasses the
    /// policy by omitting the contract from scope — the governor never
    /// measured contracts from the diff.
    #[serde(default)]
    pub file_patterns: Vec<String>,
}

/// Does `path` match any of `patterns`? `*` suffix = prefix match.
pub fn file_matches_patterns(path: &str, patterns: &[String]) -> bool {
    let path = normalize_path(path);
    patterns.iter().any(|p| {
        // Wave127: padded/invisible-spelled patterns never matched;
        // a blank pattern matched a blank path.
        let p = canonical_key(p);
        if p.is_empty() {
            return false;
        }
        if let Some(prefix) = p.strip_suffix('*') {
            path.starts_with(&normalize_path(prefix))
        } else {
            path == normalize_path(&p)
        }
    })
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub rules: Vec<PolicyRule>,
}

/// Classify the relationship between two changes. Returns conflicts found
/// (empty = compatible pair). Deterministic; order-independent.
pub fn classify(
    a: &ChangeView,
    b: &ChangeView,
    merged: &HashSet<String>,
    policy: &Policy,
) -> Vec<ConflictRef> {
    let mut out = vec![];

    // 1. Policy violations are self-conflicts: a change that touches a
    //    forbidden contract is rejected regardless of the other change.
    //    Only the SUBJECT's contracts are checked — never attribute b's
    //    violation to a (that was a real bug: E got rejected for D's sin).
    //    REDTEAM (spree A2): also measure from the diff — a file matching
    //    the rule's patterns implies the contract, even if undeclared.
    // Wave93: duplicate rules duplicated the conflict; padded /
    // invisible-padded contract declarations evaded the check.
    let a_contracts: HashSet<String> = a.contracts.iter().map(|c| canonical_key(c)).collect();
    // Wave164: rules differing only in reason/pattern spelling
    // duplicated the same policy conflict.
    let mut seen_rules: HashSet<(String, String)> = HashSet::new();
    for rule in &policy.rules {
        if !seen_rules.insert((
            canonical_key(&rule.id),
            canonical_key(&rule.forbidden_contract),
        )) {
            continue;
        }
        // Wave127: blank canonical identities phantom-matched.
        let forbidden_key = canonical_key(&rule.forbidden_contract);
        let declared = !forbidden_key.is_empty() && a_contracts.contains(&forbidden_key);
        // Wave60: a skipped (unmeasured) file is still touched;
        // measuring only `files` let oversized forbidden files
        // bypass policy by being skipped.
        let measured = a
            .files
            .iter()
            .any(|f| file_matches_patterns(&f.path, &rule.file_patterns))
            || a.skipped
                .iter()
                .any(|f| file_matches_patterns(&f.path, &rule.file_patterns));
        if declared || measured {
            out.push(ConflictRef {
                with_change: "POLICY".to_string(),
                kind: ConflictKind::Policy,
                detail: bounded_detail(format!(
                    "rule {} forbids touching contract {}: {}",
                    rule.id, rule.forbidden_contract, rule.reason
                )),
            });
        }
    }

    // 2. Dependency: a declares it needs b, but b is not merged.
    //    (Checked symmetrically.)
    let merged_keys: HashSet<String> = merged.iter().map(|m| canonical_key(m)).collect();
    for (x, y) in [(a, b), (b, a)] {
        let y_key = canonical_key(&y.change_id);
        if !y_key.is_empty()
            && x.dependencies
                .iter()
                .any(|d| !canonical_key(d).is_empty() && canonical_key(d) == y_key)
            && !merged_keys.contains(&y_key)
        {
            out.push(ConflictRef {
                with_change: y.change_id.clone(),
                kind: ConflictKind::Dependency,
                detail: bounded_detail(format!(
                    "{} depends on unmerged {}",
                    x.change_id, y.change_id
                )),
            });
        }
    }

    // 3. Textual: overlapping edits to the same file.
    // Wave60: duplicate file entries must not duplicate the conflict.
    // Wave93: only same-path pairs can overlap; grouping avoids
    // the files_a x files_b cross product.
    let mut b_by_path: HashMap<String, Vec<&FileChange>> = HashMap::new();
    for fb in &b.files {
        b_by_path
            .entry(normalize_path(&fb.path))
            .or_default()
            .push(fb);
    }
    let mut textual_paths: HashSet<String> = HashSet::new();
    for fa in &a.files {
        let key = normalize_path(&fa.path);
        if textual_paths.contains(&key) {
            continue;
        }
        if let Some(candidates) = b_by_path.get(&key) {
            if candidates.iter().any(|fb| fa.overlaps(fb)) {
                textual_paths.insert(key);
                out.push(ConflictRef {
                    with_change: b.change_id.clone(),
                    kind: ConflictKind::Textual,
                    detail: bounded_detail(format!("overlapping edits in {}", fa.path)),
                });
            }
        }
    }

    // 4. Semantic: same invariant claimed from different changes, or same
    //    symbol touched without textual overlap (e.g. different files
    //    implementing the two sides of one invariant).
    // Wave60: duplicate invariant/symbol entries must not
    // duplicate the semantic conflict.
    let b_invariants: HashSet<String> = b.invariants.iter().map(|i| canonical_key(i)).collect();
    let mut seen_inv: HashSet<String> = HashSet::new();
    for inv in &a.invariants {
        let key = canonical_key(inv);
        if !key.is_empty() && seen_inv.insert(key.clone()) && b_invariants.contains(&key) {
            out.push(ConflictRef {
                with_change: b.change_id.clone(),
                kind: ConflictKind::Semantic,
                detail: bounded_detail(format!("both affect invariant {}", inv)),
            });
        }
    }
    let b_symbols: HashSet<String> = b.symbols.iter().map(|i| canonical_key(i)).collect();
    let mut seen_sym: HashSet<String> = HashSet::new();
    for sym in &a.symbols {
        let key = canonical_key(sym);
        if !key.is_empty() && seen_sym.insert(key.clone()) && b_symbols.contains(&key) {
            // Only a semantic conflict if there is no textual conflict on it
            // already (avoid double counting the same underlying collision).
            let already_textual = out
                .iter()
                .any(|c| c.kind == ConflictKind::Textual && c.with_change == b.change_id);
            if !already_textual {
                out.push(ConflictRef {
                    with_change: b.change_id.clone(),
                    kind: ConflictKind::Semantic,
                    detail: bounded_detail(format!("both modify symbol {}", sym)),
                });
            }
        }
    }

    out
}

/// Greedy candidate builder: walk changes in a deterministic order,
/// accept each one that has no conflict with the already-accepted set and
/// whose dependencies are satisfied. Returns (accepted, rejected_with_reasons).
pub fn build_candidate(
    mut views: Vec<ChangeView>,
    merged: &HashSet<String>,
    policy: &Policy,
) -> (Vec<String>, Vec<(String, Vec<ConflictRef>)>) {
    views.sort_by(|a, b| a.change_id.cmp(&b.change_id));
    let mut accepted: Vec<ChangeView> = vec![];
    let mut rejected: Vec<(String, Vec<ConflictRef>)> = vec![];
    let mut merged_now: HashSet<String> = merged.clone();

    // Wave164: dependency on a later-sorting candidate in the same
    // set was rejected in a single greedy pass. Evaluate to a
    // fixpoint: hard conflicts (identity/policy/pairwise) reject
    // immediately, dependency-only conflicts defer while their
    // dependency is still pending; no progress = cycle/missing.
    struct Pending {
        view: ChangeView,
        id_conflicts: Vec<ConflictRef>,
        policy_conflicts: Vec<ConflictRef>,
    }
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut pending: Vec<Pending> = Vec::new();
    for v in views {
        let mut id_conflicts = vec![];
        if v.change_id.trim().is_empty()
            || v.change_id.trim() != v.change_id
            || v.change_id
                .chars()
                .any(|c| c.is_control() || is_invisible(c))
        {
            id_conflicts.push(ConflictRef {
                with_change: "POLICY".to_string(),
                kind: ConflictKind::Policy,
                detail: bounded_detail(format!("blank or padded change_id {:?}", v.change_id)),
            });
        } else if !seen_ids.insert(canonical_key(&v.change_id)) {
            id_conflicts.push(ConflictRef {
                with_change: "POLICY".to_string(),
                kind: ConflictKind::Policy,
                detail: bounded_detail(format!("duplicate change_id {}", v.change_id)),
            });
        }
        let mut policy_conflicts = vec![];
        let mut seen_rules: HashSet<(String, String)> = HashSet::new();
        for rule in &policy.rules {
            if !seen_rules.insert((
                canonical_key(&rule.id),
                canonical_key(&rule.forbidden_contract),
            )) {
                continue;
            }
            let measured = v
                .files
                .iter()
                .any(|f| file_matches_patterns(&f.path, &rule.file_patterns))
                || v.skipped
                    .iter()
                    .any(|f| file_matches_patterns(&f.path, &rule.file_patterns));
            if (!canonical_key(&rule.forbidden_contract).is_empty()
                && v.contracts
                    .iter()
                    .any(|c| canonical_key(c) == canonical_key(&rule.forbidden_contract)))
                || measured
            {
                policy_conflicts.push(ConflictRef {
                    with_change: "POLICY".to_string(),
                    kind: ConflictKind::Policy,
                    detail: bounded_detail(format!(
                        "rule {} forbids touching contract {}: {}",
                        rule.id, rule.forbidden_contract, rule.reason
                    )),
                });
            }
        }
        pending.push(Pending {
            view: v,
            id_conflicts,
            policy_conflicts,
        });
    }

    loop {
        if pending.is_empty() {
            break;
        }
        let pending_ids: HashSet<String> = pending
            .iter()
            .map(|p| canonical_key(&p.view.change_id))
            .collect();
        let mut progress = false;
        let mut next: Vec<Pending> = Vec::new();
        for item in pending {
            let v = &item.view;
            let mut conflicts = item.id_conflicts.clone();
            conflicts.extend(item.policy_conflicts.iter().cloned());
            let merged_keys: HashSet<String> =
                merged_now.iter().map(|m| canonical_key(m)).collect();
            let mut dep_conflicts = vec![];
            let mut deferrable = true;
            for dep in &v.dependencies {
                let dep_key = canonical_key(dep);
                if dep_key.is_empty() {
                    continue;
                }
                if !merged_keys.contains(&dep_key) {
                    if !pending_ids.contains(&dep_key) || dep_key == canonical_key(&v.change_id) {
                        deferrable = false;
                    }
                    dep_conflicts.push(ConflictRef {
                        with_change: dep.clone(),
                        kind: ConflictKind::Dependency,
                        detail: bounded_detail(format!(
                            "{} depends on unmerged {}",
                            v.change_id, dep
                        )),
                    });
                }
            }
            for a in &accepted {
                for c in classify(v, a, &merged_now, &Policy::default()) {
                    if c.kind != ConflictKind::Policy {
                        conflicts.push(c);
                    }
                }
            }
            if conflicts.is_empty() && dep_conflicts.is_empty() {
                merged_now.insert(v.change_id.clone());
                accepted.push(item.view);
                progress = true;
            } else if conflicts.is_empty() && deferrable {
                next.push(item);
            } else {
                conflicts.extend(dep_conflicts);
                conflicts.sort_by(|a, b| {
                    (&a.kind_str(), &a.with_change, &a.detail).cmp(&(
                        &b.kind_str(),
                        &b.with_change,
                        &b.detail,
                    ))
                });
                conflicts.dedup_by(|a, b| {
                    a.kind_str() == b.kind_str()
                        && a.with_change == b.with_change
                        && a.detail == b.detail
                });
                rejected.push((item.view.change_id.clone(), conflicts));
                progress = true;
            }
        }
        pending = next;
        if !progress {
            // Remaining pending form dependency cycles (or depend
            // on rejected changes): reject with dependency reasons.
            for item in pending.drain(..) {
                let v = &item.view;
                let merged_keys: HashSet<String> =
                    merged_now.iter().map(|m| canonical_key(m)).collect();
                let mut conflicts = vec![];
                for dep in &v.dependencies {
                    let dep_key = canonical_key(dep);
                    if !dep_key.is_empty() && !merged_keys.contains(&dep_key) {
                        conflicts.push(ConflictRef {
                            with_change: dep.clone(),
                            kind: ConflictKind::Dependency,
                            detail: bounded_detail(format!(
                                "{} depends on unmerged {}",
                                v.change_id, dep
                            )),
                        });
                    }
                }
                conflicts.sort_by(|a, b| {
                    (&a.kind_str(), &a.with_change, &a.detail).cmp(&(
                        &b.kind_str(),
                        &b.with_change,
                        &b.detail,
                    ))
                });
                conflicts.dedup_by(|a, b| {
                    a.kind_str() == b.kind_str()
                        && a.with_change == b.with_change
                        && a.detail == b.detail
                });
                rejected.push((item.view.change_id.clone(), conflicts));
            }
            break;
        }
    }
    let mut accepted_ids: Vec<String> = accepted.into_iter().map(|v| v.change_id).collect();
    accepted_ids.sort();
    rejected.sort_by(|a, b| a.0.cmp(&b.0));
    (accepted_ids, rejected)
}

trait KindStr {
    fn kind_str(&self) -> &'static str;
}

impl KindStr for ConflictRef {
    fn kind_str(&self) -> &'static str {
        match self.kind {
            ConflictKind::Textual => "textual",
            ConflictKind::Semantic => "semantic",
            ConflictKind::Dependency => "dependency",
            ConflictKind::Policy => "policy",
        }
    }
}

/// Index helpers for the dashboard: who touches what.
#[derive(Debug, Default)]
pub struct ChangeIndex {
    pub by_file: HashMap<String, Vec<String>>,
    pub by_symbol: HashMap<String, Vec<String>>,
    pub by_invariant: HashMap<String, Vec<String>>,
}

impl ChangeIndex {
    pub fn build(views: &[ChangeView]) -> Self {
        let mut idx = ChangeIndex::default();
        for v in views {
            for f in &v.files {
                // Wave164: blank paths indexed under "".
                let key = normalize_path(&f.path);
                if !key.is_empty() {
                    idx.by_file
                        .entry(key)
                        .or_default()
                        .push(v.change_id.clone());
                }
            }
            // Wave127: index keys were raw spellings, splitting one
            // identity across padded/invisible variants.
            for s in &v.symbols {
                let key = canonical_key(s);
                if !key.is_empty() {
                    idx.by_symbol
                        .entry(key)
                        .or_default()
                        .push(v.change_id.clone());
                }
            }
            for i in &v.invariants {
                let key = canonical_key(i);
                if !key.is_empty() {
                    idx.by_invariant
                        .entry(key)
                        .or_default()
                        .push(v.change_id.clone());
                }
            }
        }
        for v in idx
            .by_file
            .values_mut()
            .chain(idx.by_symbol.values_mut())
            .chain(idx.by_invariant.values_mut())
        {
            v.sort();
            v.dedup();
        }
        idx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fc(path: &str, added: Vec<(u32, u32)>, removed: Vec<(u32, u32)>) -> FileChange {
        FileChange {
            path: path.into(),
            added,
            removed,
        }
    }

    /// The nasty demo: five agents on the auth subsystem.
    fn demo_views() -> Vec<ChangeView> {
        vec![
            ChangeView {
                // A: token validation, lines 10-40
                change_id: "change-a".into(),
                files: vec![fc("src/auth.rs", vec![(10, 40)], vec![])],
                symbols: vec!["validate_token".into()],
                invariants: vec!["AUTH-03".into()],
                ..Default::default()
            },
            ChangeView {
                // B: token expiration, lines 50-80 — same file, disjoint
                change_id: "change-b".into(),
                files: vec![fc("src/auth.rs", vec![(50, 80)], vec![])],
                symbols: vec!["token_expiry".into()],
                invariants: vec!["AUTH-07".into()],
                ..Default::default()
            },
            ChangeView {
                // C: retry behavior, lines 30-45 — overlaps A textually
                change_id: "change-c".into(),
                files: vec![fc("src/auth.rs", vec![(30, 45)], vec![])],
                symbols: vec!["retry_policy".into()],
                invariants: vec!["AUTH-03".into()], // same invariant as A: semantic too
                ..Default::default()
            },
            ChangeView {
                // D: error handling, touches forbidden contract
                change_id: "change-d".into(),
                files: vec![fc("src/auth_err.rs", vec![(1, 20)], vec![])],
                contracts: vec!["auth.error-semantics".into()],
                ..Default::default()
            },
            ChangeView {
                // E: tests, depends on A
                change_id: "change-e".into(),
                files: vec![fc("tests/auth_test.rs", vec![(1, 60)], vec![])],
                dependencies: vec!["change-a".into()],
                ..Default::default()
            },
        ]
    }

    fn demo_policy() -> Policy {
        Policy {
            rules: vec![PolicyRule {
                id: "CANON-31".into(),
                forbidden_contract: "auth.error-semantics".into(),
                reason: "contract C-17 prohibits mutation of auth error semantics".into(),
                // Specific to error-semantics files, not all auth files.
                // src/auth.rs (token validation) is legitimate; src/auth_err.rs is not.
                file_patterns: vec!["src/auth_err*".into()],
            }],
        }
    }

    #[test]
    fn disjoint_same_file_is_compatible() {
        let v = demo_views();
        let c = classify(&v[0], &v[1], &HashSet::new(), &demo_policy());
        assert!(c.is_empty(), "A and B should be compatible, got {:?}", c);
    }

    #[test]
    fn overlapping_edits_are_textual() {
        let v = demo_views();
        let c = classify(&v[0], &v[2], &HashSet::new(), &demo_policy());
        assert!(
            c.iter().any(|x| x.kind == ConflictKind::Textual),
            "A vs C: {:?}",
            c
        );
    }

    #[test]
    fn shared_invariant_is_semantic() {
        // A and C share AUTH-03: semantic conflict on top of the textual one.
        let v = demo_views();
        let c = classify(&v[0], &v[2], &HashSet::new(), &demo_policy());
        assert!(
            c.iter().any(|x| x.kind == ConflictKind::Semantic),
            "A vs C: {:?}",
            c
        );
    }

    #[test]
    fn forbidden_contract_is_policy_violation() {
        let v = demo_views();
        let c = classify(&v[3], &v[0], &HashSet::new(), &demo_policy());
        assert!(
            c.iter().any(|x| x.kind == ConflictKind::Policy),
            "D: {:?}",
            c
        );
    }

    #[test]
    fn dependency_blocks_until_merged() {
        let v = demo_views();
        let empty = HashSet::new();
        let c = classify(&v[4], &v[0], &empty, &demo_policy());
        assert!(
            c.iter().any(|x| x.kind == ConflictKind::Dependency),
            "E vs A: {:?}",
            c
        );
        let mut merged = HashSet::new();
        merged.insert("change-a".into());
        let c2 = classify(&v[4], &v[0], &merged, &demo_policy());
        assert!(!c2.iter().any(|x| x.kind == ConflictKind::Dependency));
    }

    #[test]
    fn candidate_builder_matches_demo_script() {
        // Greedy order: a, b, c, d, e.
        // a: accept. b: accept (disjoint). c: textual+semantic vs a -> reject.
        // d: policy -> reject. e: depends on a (accepted this round) -> accept.
        let (accepted, rejected) = build_candidate(demo_views(), &HashSet::new(), &demo_policy());
        assert_eq!(accepted, vec!["change-a", "change-b", "change-e"]);
        let rids: Vec<_> = rejected.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(rids, vec!["change-c", "change-d"]);
        let c_reasons: Vec<_> = rejected[0].1.iter().map(|c| c.kind_str()).collect();
        assert!(c_reasons.contains(&"textual"));
        assert!(c_reasons.contains(&"semantic"));
        assert!(rejected[1].1.iter().any(|c| c.kind_str() == "policy"));
    }

    #[test]
    fn index_maps_who_touches_what() {
        let idx = ChangeIndex::build(&demo_views());
        assert_eq!(
            idx.by_file["src/auth.rs"],
            vec!["change-a", "change-b", "change-c"]
        );
        assert_eq!(idx.by_invariant["AUTH-03"], vec!["change-a", "change-c"]);
    }
}

/// Measured symbol extraction: parse Rust source and return the
/// names of functions whose line span intersects any changed
/// range. This makes symbols MEASURED instead of agent-declared —
/// the foundation for structural (not textual) conflict
/// classification.
///
/// Implementation: org-038 `ref-code-graph-parse` (pure-Rust `syn`
/// parser), adopted 2026-11-23 under WO-09. The previous
/// tree-sitter implementation carried a C build script (cc-rs)
/// that blocked this crate and five dependents on wasm32; the
/// public signature and semantics (sorted, deduplicated,
/// 1-indexed inclusive spans, empty on unparseable source) are
/// unchanged and pinned by the structural tests below.
pub fn enclosing_functions(source: &str, ranges: &[(u32, u32)]) -> Vec<String> {
    ref_code_graph_parse::enclosing_functions(source, ranges)
}

#[cfg(test)]
mod structural_tests {
    use super::enclosing_functions;

    const SRC: &str = r#"fn alpha() {
    let x = 1;
}

fn beta() {
    let y = 2;
}

fn gamma() {
    let z = 3;
}
"#;

    #[test]
    fn finds_enclosing_function() {
        // lines 5-7 are beta (1-indexed)
        let syms = enclosing_functions(SRC, &[(5, 7)]);
        assert_eq!(syms, vec!["beta"]);
    }

    #[test]
    fn multiple_ranges() {
        let syms = enclosing_functions(SRC, &[(1, 3), (9, 11)]);
        assert_eq!(syms, vec!["alpha", "gamma"]);
    }

    #[test]
    fn no_overlap_no_symbols() {
        let syms = enclosing_functions(SRC, &[(4, 4)]);
        assert!(syms.is_empty());
    }

    #[test]
    fn invalid_source_is_empty() {
        let syms = enclosing_functions("fn broken((", &[(1, 1)]);
        assert!(syms.is_empty());
    }
}
