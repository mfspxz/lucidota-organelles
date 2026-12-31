//! wreck-canon: canonical rules — the WHY behind policy.
//!
//! A CANON rule is a standing decision: "this is true, by this authority,
//! since this time." Rules are append-only — a new version supersedes the
//! old; nothing is ever mutated. The governor's policy rules reference
//! CANON ids; the store resolves them to statements with provenance.
//!
//! Git records WHAT happened. CANON records WHY it was allowed.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use wreck_graph::{Policy, PolicyRule};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CanonRule {
    pub id: String,
    pub statement: String,
    /// e.g. "contract C-17", "operator decree 2026-10-08"
    pub authority: String,
    pub created: String,
    /// id of the rule this one replaces, if any
    pub supersedes: Option<String>,
    /// the contract scope this rule forbids touching (for policy use)
    pub forbids_contract: Option<String>,
    /// file path patterns that imply touching the forbidden contract,
    /// measured from the diff (see PolicyRule::file_patterns).
    ///
    /// HONEST BOUND (R-2, 2026-10-10): this is a HEURISTIC, not a proof of
    /// contract impact. It catches: the obvious case — an agent touching
    /// files under the listed patterns while omitting the contract from
    /// scope (RT-A2-001). It does NOT catch: contract violations via files
    /// outside the listed patterns (behavioral coupling across modules),
    /// violations with no diff at all (config/env/runtime changes), or an
    /// agent that correctly declares the contract but violates its spirit.
    /// Patterns are curated by the operator, not discovered; coverage beyond
    /// the listed patterns is UNKNOWN, never assumed.
    #[serde(default)]
    pub contract_file_patterns: Vec<String>,
}

#[derive(Debug, Default)]
pub struct CanonStore {
    rules: HashMap<String, CanonRule>,
}

impl CanonStore {
    pub fn new() -> Self {
        CanonStore::default()
    }

    /// Append-only insert: a duplicate id, an invalid rule, a
    /// self-supersession, or a supersession cycle is refused — history
    /// is never silently rewritten (wave27). Forward references
    /// (superseding a not-yet-present id) remain allowed.
    pub fn try_insert(&mut self, rule: CanonRule) -> Result<(), String> {
        // Wave57: identities are canonical — padded/control-char ids
        // would bypass the duplicate-id append-only rule (" R" != "R"),
        // padded supersedes/forbids would silently never match.
        fn canonical(s: &str) -> bool {
            // Wave89: invisible padding (BOM/ZWSP/word-joiner/soft
            // hyphen) is not trim/control, yet makes a distinct id
            // that bypasses the duplicate-id append-only rule.
            !s.is_empty()
                && s.len() <= 256
                && s.trim() == s
                && !s.chars().any(|c| {
                    c.is_control() || matches!(c, '\u{feff}' | '\u{200b}' | '\u{2060}' | '\u{00ad}')
                })
        }
        fn real_date(s: &str) -> bool {
            // Wave89: `created` is a date, not any canonical string.
            let b = s.as_bytes();
            if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
                return false;
            }
            let num = |a: usize, z: usize| -> Option<u32> {
                s[a..z]
                    .parse()
                    .ok()
                    .filter(|_| s[a..z].bytes().all(|c| c.is_ascii_digit()))
            };
            let (Some(y), Some(m), Some(d)) = (num(0, 4), num(5, 7), num(8, 10)) else {
                return false;
            };
            if y == 0 || !(1..=12).contains(&m) || d == 0 {
                return false;
            }
            let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
            let dim = [
                31,
                if leap { 29 } else { 28 },
                31,
                30,
                31,
                30,
                31,
                31,
                30,
                31,
                30,
                31,
            ];
            d <= dim[(m - 1) as usize]
        }
        if !canonical(&rule.id) {
            return Err("wreck-canon: rule id must be canonical 1..=256 chars".into());
        }
        if let Some(s) = &rule.supersedes {
            if !canonical(s) {
                return Err("wreck-canon: supersedes must be a canonical rule id".into());
            }
        }
        if let Some(f) = &rule.forbids_contract {
            if !canonical(f) {
                return Err("wreck-canon: forbids_contract must be canonical".into());
            }
        }
        // Wave89: control chars in statement/authority flow into the
        // policy reason (log/terminal injection); ordinary newlines
        // in a statement stay valid.
        if rule.statement.trim().is_empty()
            || rule.statement.len() > 100_000
            || rule
                .statement
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\t')
        {
            return Err(
                "wreck-canon: rule statement must be non-blank, <=100000 chars, no controls".into(),
            );
        }
        if rule.authority.trim().is_empty()
            || rule.authority.len() > 100_000
            || rule.authority.chars().any(|c| c.is_control())
        {
            return Err(
                "wreck-canon: rule authority must be non-blank, <=100000 chars, no controls".into(),
            );
        }
        if !canonical(&rule.created) || !real_date(&rule.created) {
            return Err("wreck-canon: rule created must be a real YYYY-MM-DD date".into());
        }
        // Wave89: patterns without a forbidden contract were silently
        // dropped by to_policy — the caller believed they applied.
        if !rule.contract_file_patterns.is_empty() && rule.forbids_contract.is_none() {
            return Err("wreck-canon: contract_file_patterns require forbids_contract".into());
        }
        let mut seen_patterns = std::collections::HashSet::new();
        if rule.contract_file_patterns.len() > 1000
            || rule.contract_file_patterns.iter().any(|p| {
                p.is_empty()
                    || p.len() > 4096
                    || p.trim() != p
                    || p.chars().any(|c| {
                        c.is_control()
                            || matches!(c, '\u{feff}' | '\u{200b}' | '\u{2060}' | '\u{00ad}')
                    })
                    || !seen_patterns.insert(p.as_str())
            })
        {
            return Err("wreck-canon: contract_file_patterns must be <=1000 non-empty patterns <=4096 chars".into());
        }
        // Wave89: branching supersession (two successors of one rule)
        // leaves two simultaneously active versions — ambiguous
        // authority. History is a chain, not a fork.
        if let Some(sup) = &rule.supersedes {
            if self
                .rules
                .values()
                .any(|r| r.supersedes.as_deref() == Some(sup.as_str()))
            {
                return Err(format!("wreck-canon: rule {sup:?} already has a successor"));
            }
        }
        if self.rules.contains_key(&rule.id) {
            return Err(format!("wreck-canon: duplicate rule id {:?}", rule.id));
        }
        // Walk the supersession chain from the new rule; reaching its own
        // id means self-supersession or a cycle (both would silently
        // deactivate every rule in the loop).
        let mut cur = rule.supersedes.as_deref();
        let mut hops = 0usize;
        while let Some(id) = cur {
            if id == rule.id {
                return Err(format!("wreck-canon: supersession cycle at {:?}", rule.id));
            }
            hops += 1;
            if hops > self.rules.len() + 1 {
                return Err("wreck-canon: supersession chain too long".into());
            }
            cur = self.rules.get(id).and_then(|r| r.supersedes.as_deref());
        }
        self.rules.insert(rule.id.clone(), rule);
        Ok(())
    }

    /// Legacy infallible insert: invalid/duplicate rules are refused
    /// (first rule wins) instead of overwriting history.
    pub fn insert(&mut self, rule: CanonRule) {
        let _ = self.try_insert(rule);
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        if json.len() > 10_000_000 {
            return Err("wreck-canon: json exceeds 10000000 bytes".into());
        }
        let rules: Vec<CanonRule> =
            serde_json::from_str(json).map_err(|e| format!("wreck-canon: {}", e))?;
        if rules.len() > 100_000 {
            return Err("wreck-canon: more than 100000 rules".into());
        }
        let mut s = CanonStore::new();
        for r in rules {
            s.try_insert(r)?;
        }
        Ok(s)
    }

    pub fn get(&self, id: &str) -> Option<&CanonRule> {
        self.rules.get(id)
    }

    /// Rules that have not been superseded.
    pub fn active(&self) -> Vec<&CanonRule> {
        let superseded: std::collections::HashSet<&str> = self
            .rules
            .values()
            .filter_map(|r| r.supersedes.as_deref())
            .collect();
        let mut out: Vec<&CanonRule> = self
            .rules
            .values()
            .filter(|r| !superseded.contains(r.id.as_str()))
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// Build a governor Policy from the active rules that forbid contracts.
    pub fn to_policy(&self) -> Policy {
        Policy {
            rules: self
                .active()
                .into_iter()
                .filter_map(|r| {
                    r.forbids_contract.as_ref().map(|c| PolicyRule {
                        id: r.id.clone(),
                        forbidden_contract: c.clone(),
                        reason: format!("{} (authority: {})", r.statement, r.authority),
                        file_patterns: r.contract_file_patterns.clone(),
                    })
                })
                .collect(),
        }
    }
}

/// The seed canon for the auth demo.
pub fn demo_canon() -> CanonStore {
    let mut s = CanonStore::new();
    s.insert(CanonRule {
        id: "CANON-31".into(),
        statement: "no agent may mutate auth error semantics".into(),
        authority: "contract C-17".into(),
        created: "2026-10-08".into(),
        supersedes: None,
        forbids_contract: Some("auth.error-semantics".into()),
        // REDTEAM (spree A2): measured from the diff — an agent cannot
        // bypass by omitting the contract declaration.
        // Specific to error-semantics files, not all auth files.
        contract_file_patterns: vec!["src/auth_err*".into()],
    });
    s.insert(CanonRule {
        id: "CANON-17".into(),
        statement: "token validation changes must preserve the public API".into(),
        authority: "contract C-09".into(),
        created: "2026-10-08".into(),
        supersedes: None,
        forbids_contract: None,
        contract_file_patterns: vec![],
    });
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supersede_keeps_history() {
        let mut s = demo_canon();
        s.insert(CanonRule {
            id: "CANON-31b".into(),
            statement: "no agent may mutate auth error semantics, except via migration plan".into(),
            authority: "contract C-17 rev 2".into(),
            created: "2026-10-09".into(),
            supersedes: Some("CANON-31".into()),
            forbids_contract: Some("auth.error-semantics".into()),
            contract_file_patterns: vec!["src/auth*".into()],
        });
        // old rule still retrievable (history), but not active
        assert!(s.get("CANON-31").is_some());
        let active: Vec<_> = s.active().iter().map(|r| r.id.as_str()).collect();
        assert!(!active.contains(&"CANON-31"));
        assert!(active.contains(&"CANON-31b"));
        assert!(active.contains(&"CANON-17"));
    }

    #[test]
    fn policy_derives_from_canon() {
        let p = demo_canon().to_policy();
        assert_eq!(p.rules.len(), 1);
        assert_eq!(p.rules[0].id, "CANON-31");
        assert!(p.rules[0].reason.contains("contract C-17"));
    }

    #[test]
    fn json_roundtrip() {
        let s = demo_canon();
        let json = serde_json::to_string(&s.active()).unwrap();
        let s2 = CanonStore::from_json(&json).unwrap();
        assert_eq!(s2.active().len(), 2);
    }
}
