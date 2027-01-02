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
#[serde(deny_unknown_fields)]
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
#[serde(deny_unknown_fields)]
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
    #[error("invalid manual input: {0}")]
    InvalidInput(String),
}

pub const MAX_MARKDOWN_BYTES: usize = 16_777_216;
const MAX_TITLE_BYTES: usize = 4096;
const MAX_SECTION_DEPTH: usize = 6;
/// Wave58: section count was unbounded within the markdown byte cap.
pub const MAX_SECTIONS: usize = 10_000;

/// Wave92/126: format/bidi/separator chars are not char::is_control
/// but render as invisible padding in llms.txt/HTML. Prose set:
/// legitimate emoji ZWJ / variation selectors stay allowed; tag
/// chars, Hangul fillers, U+206A.. and friends do not.
pub(crate) fn is_format_char(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
        | '\u{200b}' | '\u{200c}' | '\u{200e}' | '\u{200f}'
        | '\u{202a}'..='\u{202e}' | '\u{2028}' | '\u{2029}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{feff}' | '\u{ffa0}' | '\u{e0001}' | '\u{e0020}'..='\u{e007f}'
        | '\u{e0100}'..='\u{e01ef}')
}
/// Identity set: prose set plus ZWJ and variation selectors.
pub(crate) fn is_identity_format_char(c: char) -> bool {
    is_format_char(c) || c == '\u{200d}' || matches!(c, '\u{fe00}'..='\u{fe0f}')
}

/// Fence state: (marker byte, run length). Wave92: a ~~~ line inside a
/// ``` fence (or ``` inside ````) closed it, leaking example headings.
fn fence_marker(line: &str) -> Option<(u8, usize)> {
    let t = line.trim_start();
    let b = *t.as_bytes().first()?;
    if b != b'`' && b != b'~' {
        return None;
    }
    let n = t.bytes().take_while(|&x| x == b).count();
    (n >= 3).then_some((b, n))
}
fn fence_toggle(state: &mut Option<(u8, usize)>, line: &str) -> bool {
    match (*state, fence_marker(line)) {
        (None, Some(m)) => {
            *state = Some(m);
            true
        }
        (Some((c, n)), Some((c2, n2))) if c == c2 && n2 >= n => {
            *state = None;
            true
        }
        _ => false,
    }
}

fn valid_id_components(id: &str) -> bool {
    let parts: Vec<&str> = id.split('.').collect();
    !parts.is_empty()
        && parts.len() <= MAX_SECTION_DEPTH
        && parts.iter().all(|c| {
            !c.is_empty()
                && c.len() <= 9
                && c.bytes().all(|b| b.is_ascii_digit())
                && !c.starts_with('0')
        })
}

/// Numeric ordering key: 1.2 sorts before 1.10 (lexicographic does not).
fn id_key(id: &str) -> Vec<u64> {
    id.split('.')
        .map(|c| c.parse::<u64>().unwrap_or(u64::MAX))
        .collect()
}

/// Parse Law-of-Root numbered markdown (`# 1 Overview`, `## 1.1 Quickstart`, `→ 2.1`)
/// and fail closed on duplicate addresses, orphan subsections, or dangling xrefs.
pub fn compile_manual(
    title: &str,
    version: &str,
    markdown: &str,
) -> Result<CompiledManual, DocError> {
    // Wave28: empty/control-char title or version previously rendered
    // verbatim (llms.txt line injection); markdown was unbounded direct.
    for (name, v) in [("title", title), ("version", version)] {
        if v.trim().is_empty()
            || v.trim() != v
            // Wave126: cap is bytes (name + message); chars let a
            // 4096-char multibyte title reach 16KiB.
            || v.len() > MAX_TITLE_BYTES
            || v.chars().any(|c| c.is_control() || is_format_char(c))
        {
            return Err(DocError::InvalidInput(format!(
                "{name} must be 1..={MAX_TITLE_BYTES} bytes, no control chars"
            )));
        }
    }
    if markdown.len() > MAX_MARKDOWN_BYTES {
        return Err(DocError::InvalidInput(format!(
            "markdown exceeds {MAX_MARKDOWN_BYTES} bytes"
        )));
    }
    let mut raw_sections: Vec<(String, String, u8, String)> = Vec::new();
    let mut current: Option<(String, String, u8, String)> = None;

    // Wave58: fenced code blocks are body text — example headings/xrefs
    // inside them must not become sections or dangling references.
    let mut fence: Option<(u8, usize)> = None;
    for line in markdown.lines() {
        if fence_toggle(&mut fence, line) {
            // fence delimiter line is body text
        } else if fence.is_none() {
            if let Some((level, id, heading)) = parse_numbered_heading(line)? {
                if let Some(prev) = current.take() {
                    raw_sections.push(prev);
                }
                current = Some((id, heading, level, String::new()));
                // Wave126: cap during parse, not after materializing
                // every section of a 16MiB manual.
                if raw_sections.len() >= MAX_SECTIONS {
                    return Err(DocError::InvalidInput(format!(
                        "manual exceeds {MAX_SECTIONS} sections"
                    )));
                }
                continue;
            }
        }
        if let Some((_, _, _, ref mut body)) = current {
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str(line);
        } else if !line.trim().is_empty() {
            // Preamble was silently dropped; fail closed instead.
            return Err(DocError::InvalidInput(
                "non-blank preamble before first numbered section".to_string(),
            ));
        }
    }
    if let Some(last) = current {
        raw_sections.push(last);
    }
    if raw_sections.is_empty() {
        return Err(DocError::EmptyManual);
    }
    if raw_sections.len() > MAX_SECTIONS {
        return Err(DocError::InvalidInput(format!(
            "manual exceeds {MAX_SECTIONS} sections"
        )));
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
        // Wave162: body text renders verbatim into llms.txt/HTML;
        // bidi/tag/filler invisibles in a body were never checked
        // (emoji ZWJ / variation selector stay prose content).
        if body_raw
            .chars()
            .any(|c| is_format_char(c) || (c.is_control() && c != '\n' && c != '\t'))
        {
            return Err(DocError::InvalidInput(format!(
                "section {id} body contains format/control chars"
            )));
        }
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
        if let Some(mut ch) = children_map.remove(&sec.id) {
            ch.sort_by_key(|id| id_key(id));
            sec.children = ch;
        }
        sec.xrefs.sort_by_key(|id| id_key(id));
    }

    // Wave92: digest bound only the markdown, so retitling/reversioning
    // a manual kept its identity.
    let mut digest_input = Vec::with_capacity(title.len() + version.len() + markdown.len() + 2);
    digest_input.extend_from_slice(title.as_bytes());
    digest_input.push(0);
    digest_input.extend_from_slice(version.as_bytes());
    digest_input.push(0);
    digest_input.extend_from_slice(markdown.as_bytes());
    let manual_digest = ContentDigest::hash_bytes(&digest_input);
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
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        self.sections
            .iter()
            .filter(|s| s.title.to_lowercase().contains(&q) || s.body.to_lowercase().contains(&q))
            .collect()
    }
}

fn parse_numbered_heading(line: &str) -> Result<Option<(u8, String, String)>, DocError> {
    let t = line.trim_start();
    let hashes = t.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return Ok(None);
    }
    let rest = t[hashes..].trim_start();
    // Only a digit-led heading is a numbered-section attempt; other
    // headings are body text (or preamble, rejected by the caller).
    if !rest.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        return Ok(None);
    }
    let id_len = rest
        .bytes()
        .take_while(|b| b.is_ascii_digit() || *b == b'.')
        .count();
    let id = &rest[..id_len];
    let after = &rest[id_len..];
    // Wave28: "1..2", "01", "0", "1." and hash/depth mismatches were
    // silently accepted or misparsed; a numbered attempt must be exact.
    if !valid_id_components(id) {
        return Err(DocError::InvalidInput(format!(
            "malformed section id `{id}`"
        )));
    }
    let depth = id.split('.').count();
    if hashes != depth {
        return Err(DocError::InvalidInput(format!(
            "section {id} depth {depth} but {hashes} heading hashes"
        )));
    }
    if after
        .trim()
        .chars()
        .any(|c| is_format_char(c) || (c.is_control() && c != '\t'))
    {
        return Err(DocError::InvalidInput(format!(
            "section {id} heading contains format/control chars"
        )));
    }
    if !after.starts_with(char::is_whitespace) || after.trim().is_empty() {
        return Err(DocError::InvalidInput(format!(
            "section {id} heading needs a title after whitespace"
        )));
    }
    Ok(Some((
        depth as u8,
        id.to_string(),
        after.trim().to_string(),
    )))
}

fn extract_xrefs(body: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    // Wave58: xrefs inside fenced code are examples, not references.
    let mut fence: Option<(u8, usize)> = None;
    let mut kept = String::new();
    for line in body.lines() {
        if fence_toggle(&mut fence, line) {
            continue;
        }
        if fence.is_none() {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    // Wave126: inline code spans are examples, like fenced blocks:
    // `→ 9.9` in backticks minted a dangling reference.
    let kept = strip_inline_code(&kept);
    let chars: Vec<char> = kept.chars().collect();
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

fn strip_inline_code(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find('`') {
        let ticks = rest[start..].bytes().take_while(|&b| b == b'`').count();
        let after = &rest[start + ticks..];
        // Find a closing run of exactly the same length.
        let mut close = None;
        let mut i = 0;
        let bytes = after.as_bytes();
        while i < bytes.len() {
            if bytes[i] == b'`' {
                let run = bytes[i..].iter().take_while(|&&b| b == b'`').count();
                if run == ticks {
                    close = Some((i, run));
                    break;
                }
                i += run;
            } else {
                i += 1;
            }
        }
        match close {
            Some((i, run)) => {
                out.push_str(&rest[..start]);
                out.push(' ');
                rest = &after[i + run..];
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
