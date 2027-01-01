//! `luci2ota-layer4` — Pluggable Capability Contract, Deterministic Algorithms,
//! and Unified Dual-Recall DocForge.

pub mod docforge;
/// Membrane adapter (feature `membrane`): registry-row wiring over this library.
#[cfg(feature = "membrane")]
pub mod organelle;

pub use docforge::{compile_manual, CompiledManual, DocError, DocSection};

use luci2ota_core::{ContentDigest, TernaryVerdict};
use luci2ota_layer3::{AllowlistedMcpTool, DefaultDenyPolicy, PolicyError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Metadata declared by every pluggable Layer 4 capability (native Rust or WASMI).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityManifest {
    pub id: String,
    pub version: String,
    /// True if purely deterministic (no external LLM/probabilistic calls).
    pub deterministic: bool,
    pub required_tools: Vec<AllowlistedMcpTool>,
    pub description: String,
}

/// Result returned by a capability execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityOutput {
    pub verdict: TernaryVerdict,
    pub output_digest: ContentDigest,
    pub payload: serde_json::Value,
}

/// Unified pluggable capability trait (identical across native Rust and WASMI).
pub trait Capability {
    fn manifest(&self) -> CapabilityManifest;
    fn execute(
        &self,
        policy: &DefaultDenyPolicy,
        input: &serde_json::Value,
    ) -> Result<CapabilityOutput, PolicyError>;
}

/// Deterministic built-in set diff algorithm (prevents LLM hallucination on list diffs).
pub fn deterministic_set_diff(before: &[String], after: &[String]) -> (Vec<String>, Vec<String>) {
    let a: BTreeSet<&String> = before.iter().collect();
    let b: BTreeSet<&String> = after.iter().collect();
    let added: Vec<String> = b.difference(&a).map(|s| (*s).clone()).collect();
    let removed: Vec<String> = a.difference(&b).map(|s| (*s).clone()).collect();
    (added, removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docforge_separates_human_and_machine_recall_and_fails_on_dangling_xref() {
        let md = "# 1 Overview\nSystem 1 captures evidence losslessly. See → 1.1.\n\n## 1.1 Quickstart\nRun `luci2ota init --preset just-works`.\n";
        let manual = compile_manual("luci2ota Manual", "0.1.0", md).unwrap();
        assert_eq!(manual.sections.len(), 2);
        assert_eq!(manual.sections[0].xrefs, vec!["1.1"]);
        assert_eq!(manual.sections[0].children, vec!["1.1"]);

        let llms = manual.render_llms_txt();
        assert!(llms.contains("format: machine-recall-index/v1"));
        assert!(llms.contains("§1.1 Quickstart"));

        let html = manual.render_human_html();
        assert!(html.contains("<a href=\"#sec-1.1\">§1.1</a>"));
        assert_eq!(manual.search("quickstart").len(), 1);

        // Dangling xref fails closed!
        let bad = "# 1 Overview\nBroken link → 9.9.\n";
        assert!(matches!(
            compile_manual("Bad", "0.1.0", bad),
            Err(DocError::DanglingXref { .. })
        ));
    }

    #[test]
    fn deterministic_diff_is_exact() {
        let (added, removed) =
            deterministic_set_diff(&["a".into(), "b".into()], &["b".into(), "c".into()]);
        assert_eq!(added, vec!["c"]);
        assert_eq!(removed, vec!["a"]);
    }
}
