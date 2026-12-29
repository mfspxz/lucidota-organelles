//! Unified Dual-Recall Documentation Engine (`DocForge`).
//!
//! Combines `lucidota-manualforge`'s zero-dependency Law-of-Root numbered section
//! graph (`# 1.2 Title`, `→ 2.1` xref verification) with Dosu / `llms.txt`
//! separation of concerns:
//!
//! 1. **Human Recall (`manual.html` + `README.md`)**: clean, approachable, zero-jargon
//!    navigation and hierarchy.
//! 2. **Machine Recall (`llms.txt` + `graph.json` + MCP `docs_lookup`)**: compact,
//!    BLAKE3-hashed, token-minimal graph nodes with exact section IDs and verified
//!    cross-reference edges so agents recall exact facts in ~100 tokens.

use luci2ota_core::ContentDigest;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocSection {
    pub id: String,
    pub title: String,
    pub level: u8,
    pub body: String,
    pub parent: Option<String>,
    pub children: Vec<String>,
    pub xrefs: Vec<String>,
    pub body_digest: ContentDigest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledManual {
    pub title: String,
    pub version: String,
    pub sections: Vec<DocSection>,
    pub manual_digest: ContentDigest,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DocError {
    #[error("duplicate section address `{0}`")]
    DuplicateSection(String),
    #[error("orphan section `{section}` references missing parent `{parent}`")]
    MissingParent { section: String, parent: String },
    #[error("dangling cross-reference in section `{from}` -> `{target}`")]
    DanglingXref { from: String, target: String },
    #[error("manual contains zero numbered sections")]
    EmptyManual,
}

/// Parse Law-of-Root numbered markdown (`# 1 Overview`, `## 1.1 Quickstart`, `→ 2.1`)
/// and fail closed on duplicate addresses, orphan subsections, or dangling xrefs.
pub fn compile_manual(
    title: &str,
    version: &str,
    markdown: &str,
) -> Result<CompiledManual, DocError> {
    let mut raw_sections: Vec<(String, String, u8, String)> = Vec::new();
    let mut current: Option<(String, String, u8, String)> = None;

    for line in markdown.lines() {
        if let Some((level, id, heading)) = parse_numbered_heading(line) {
            if let Some(prev) = current.take() {
                raw_sections.push(prev);
            }
            current = Some((id, heading, level, String::new()));
        } else if let Some((_, _, _, ref mut body)) = current {
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str(line);
        }
    }
    if let Some(last) = current {
        raw_sections.push(last);
    }
    if raw_sections.is_empty() {
        return Err(DocError::EmptyManual);
    }

    let mut ids = BTreeSet::new();
    let mut children_map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, _, _, _) in &raw_sections {
        if !ids.insert(id.clone()) {
            return Err(DocError::DuplicateSection(id.clone()));
        }
    }

    let mut sections = Vec::with_capacity(raw_sections.len());
    for (id, heading, level, body_raw) in raw_sections {
        let body = body_raw.trim().to_string();
        let parent = id.rsplit_once('.').map(|(p, _)| p.to_string());
        if let Some(ref p) = parent {
            if !ids.contains(p) {
                return Err(DocError::MissingParent {
                    section: id,
                    parent: p.clone(),
                });
            }
            children_map.entry(p.clone()).or_default().push(id.clone());
        }
        let xrefs = extract_xrefs(&body);
        for target in &xrefs {
            if !ids.contains(target) {
                return Err(DocError::DanglingXref {
                    from: id,
                    target: target.clone(),
                });
            }
        }
        let body_digest = ContentDigest::hash_bytes(body.as_bytes());
        sections.push(DocSection {
            id,
            title: heading,
            level,
            body,
            parent,
            children: Vec::new(),
            xrefs,
            body_digest,
        });
    }

    for sec in &mut sections {
        if let Some(ch) = children_map.remove(&sec.id) {
            sec.children = ch;
        }
    }

    let manual_digest = ContentDigest::hash_bytes(markdown.as_bytes());
    Ok(CompiledManual {
        title: title.to_string(),
        version: version.to_string(),
        sections,
        manual_digest,
    })
}

impl CompiledManual {
    /// **Machine Recall View 1 (`llms.txt`):** compact, token-efficient index for AI agents.
    pub fn render_llms_txt(&self) -> String {
        let mut out = format!(
            "# {} (v{})\n# digest: {}\n# format: machine-recall-index/v1\n\n",
            self.title, self.version, self.manual_digest
        );
        for s in &self.sections {
            let xrefs = if s.xrefs.is_empty() {
                String::new()
            } else {
                format!(" [xrefs: {}]", s.xrefs.join(", "))
            };
            let summary = s.body.lines().next().unwrap_or("").trim();
            out.push_str(&format!(
                "- §{} {}: {} ({}){}\n",
                s.id,
                s.title,
                summary,
                &s.body_digest.to_hex()[..12],
                xrefs
            ));
        }
        out
    }

    /// **Machine Recall View 2 (`graph.json`):** exact typed node/edge JSON for MCP `docs_lookup`.
    pub fn render_machine_graph_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// **Human Recall View (`manual.html`):** clean standalone HTML with clickable § cross-refs.
    pub fn render_human_html(&self) -> String {
        let mut toc = String::new();
        let mut body = String::new();
        for s in &self.sections {
            toc.push_str(&format!(
                "<li><a href=\"#sec-{id}\">§{id} {title}</a></li>\n",
                id = escape_html(&s.id),
                title = escape_html(&s.title)
            ));
            let xrefs_html = if s.xrefs.is_empty() {
                String::new()
            } else {
                let links: Vec<String> = s
                    .xrefs
                    .iter()
                    .map(|x| format!("<a href=\"#sec-{x}\">§{x}</a>"))
                    .collect();
                format!("<p class=\"xrefs\">See also: {}</p>", links.join(" · "))
            };
            body.push_str(&format!(
                "<section id=\"sec-{id}\"><h2>§{id} {title}</h2><pre>{body}</pre>{xrefs}</section>\n",
                id = escape_html(&s.id),
                title = escape_html(&s.title),
                body = escape_html(&s.body),
                xrefs = xrefs_html
            ));
        }
        format!(
            "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>{t}</title>\
             <style>body{{font-family:system-ui,sans-serif;max-width:56rem;margin:2rem auto;padding:0 1rem;line-height:1.5}}\
             pre{{white-space:pre-wrap;background:#f4f4f5;padding:.75rem;border-radius:6px}}.xrefs{{font-size:.9rem;color:#555}}</style>\
             </head><body><h1>{t} <small>v{v}</small></h1><nav><ul>{toc}</ul></nav>{body}</body></html>",
            t = escape_html(&self.title),
            v = escape_html(&self.version),
            toc = toc,
            body = body
        )
    }

    /// Deterministic exact lookup for MCP `docs_lookup(id)`.
    pub fn lookup(&self, id: &str) -> Option<&DocSection> {
        self.sections.iter().find(|s| s.id == id)
    }

    /// Deterministic case-insensitive keyword search for MCP `docs_search(q)`.
    pub fn search(&self, query: &str) -> Vec<&DocSection> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        self.sections
            .iter()
            .filter(|s| {
                s.title.to_ascii_lowercase().contains(&q)
                    || s.body.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }
}

fn parse_numbered_heading(line: &str) -> Option<(u8, String, String)> {
    let t = line.trim_start();
    let hashes = t.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = t[hashes..].trim_start();
    let id_len = rest
        .bytes()
        .take_while(|b| b.is_ascii_digit() || *b == b'.')
        .count();
    if id_len == 0 {
        return None;
    }
    let id = rest[..id_len].trim_end_matches('.');
    if id.is_empty() || !id.as_bytes()[0].is_ascii_digit() {
        return None;
    }
    let title = rest[id_len..].trim();
    if title.is_empty() {
        return None;
    }
    let level = (id.bytes().filter(|&b| b == b'.').count() + 1) as u8;
    Some((level, id.to_string(), title.to_string()))
}

fn extract_xrefs(body: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    let chars: Vec<char> = body.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let step = if chars[i] == '→' || chars[i] == '§' {
            Some(1)
        } else if chars[i] == '-' && i + 1 < chars.len() && chars[i + 1] == '>' {
            Some(2)
        } else {
            None
        };
        if let Some(advance) = step {
            let mut j = i + advance;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            let start = j;
            while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '.') {
                j += 1;
            }
            if j > start {
                let addr: String = chars[start..j].iter().collect();
                let trimmed = addr.trim_end_matches('.');
                if !trimmed.is_empty() && trimmed.as_bytes()[0].is_ascii_digit() {
                    out.insert(trimmed.to_string());
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out.into_iter().collect()
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
