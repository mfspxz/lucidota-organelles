//! ref-domain-pack (codon `do`) — port of remote-migrations/diogenes/scripts/groq_domain_pack_dispatch.py (A72)
//! (batch9 lane AA). ReadOnly, Proven.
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

/// Wave133: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes;
/// truncation is now marked with U+2026.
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
/// Wave133: name the actual JSON shape; non-object inputs and
/// mistyped fields were masked behind a generic "required".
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
/// Wave133: missing vs null vs mistyped are distinct error classes.
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
#[allow(dead_code)]
fn req_str<'a>(input: &'a Value, key: &str) -> Result<&'a str, OrganelleError> {
    let v = field(input, key)?;
    v.as_str()
        .ok_or_else(|| err(format!("{key}: expected string, got {}", shape(v))))
}
#[allow(dead_code)]
fn req_array<'a>(input: &'a Value, key: &str) -> Result<&'a Vec<Value>, OrganelleError> {
    let v = field(input, key)?;
    v.as_array()
        .ok_or_else(|| err(format!("{key}: expected array, got {}", shape(v))))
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
    input[key]
        .as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} required (finite number)")))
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

fn check_keys(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {}", echo(k))));
    }
    Ok(())
}

#[allow(dead_code)]
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("string array required"))?
        .iter()
        .map(|x| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err("string array required"))
        })
        .collect()
}
#[allow(dead_code)]
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    req_str(input, key).map(String::from)
}
#[allow(dead_code)]
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// WO table extracted by AST from groq_domain_pack_dispatch.py.
const WO: [(&str, &str, &str); 9] = [
    ("investigative_journalism", "Write ORNAMENT YAML signal pack for investigative journalism.\nORNAMENT YAML pack format:\nmeta:\n  id: <id>\n  version: \"1.0.0\"\n  name: \"<name>\"\n  description: >\n    <one paragraph>\nsignals:\n  - id: <signal_id>\n    display: \"<display text>\"\n    default_dimensions: [dim1, dim2]\n    default_weight: strong|moderate|weak\n    ownership_hint: person_linked|company_linked|system_linked\n    intentionality_hint: intentional_display|functional|accidental\nclusters:\n  - id: <cluster_id>\n    name: \"<name>\"\n    signal_ids: [sig1, sig2]\n    min_signals: 2\nhypotheses:\n  - id: <hyp_id>\n    statement: \"<statement>\"\n    required_clusters: [cluster_id]\n    min_cluster_strength: 0.5\n    category: legal|financial|behavioral|operational\nquestions:\n  - id: <q_id>\n    target_hypothesis: <hyp_id>\n    text: \"<question>\"\n    rationale: \"<why>\"\n    expected_information_gain: 0.85\n\nid: investigative_journalist, name: Investigative Journalist Profile\n18+ signals: source protection, leaked documents, FOIA requests, whistleblower contact, document authentication, corporate registry research, offshore structures, encrypted comms, counter-surveillance, legal threat response, publication timing, financial paper trails, anonymous tips, source vetting, press freedom monitoring, defamation risk, shadow banning detection, metadata hygiene.\n5 clusters: source_protection, document_forensics, financial_investigation, publication_strategy, legal_defense\n5 hypotheses targeting investigative activity, source exposure risk, financial crime investigation, legal pressure, undercover operation\n8 questions. Output ONLY the YAML.", "BOOKS/ontology_packs/ornament/profession/investigative_journalist_pack.yaml"),
    ("intelligence_osint", "Write ORNAMENT YAML signal pack for intelligence analysis and OSINT.\nORNAMENT YAML pack format:\nmeta:\n  id: <id>\n  version: \"1.0.0\"\n  name: \"<name>\"\n  description: >\n    <one paragraph>\nsignals:\n  - id: <signal_id>\n    display: \"<display text>\"\n    default_dimensions: [dim1, dim2]\n    default_weight: strong|moderate|weak\n    ownership_hint: person_linked|company_linked|system_linked\n    intentionality_hint: intentional_display|functional|accidental\nclusters:\n  - id: <cluster_id>\n    name: \"<name>\"\n    signal_ids: [sig1, sig2]\n    min_signals: 2\nhypotheses:\n  - id: <hyp_id>\n    statement: \"<statement>\"\n    required_clusters: [cluster_id]\n    min_cluster_strength: 0.5\n    category: legal|financial|behavioral|operational\nquestions:\n  - id: <q_id>\n    target_hypothesis: <hyp_id>\n    text: \"<question>\"\n    rationale: \"<why>\"\n    expected_information_gain: 0.85\n\nid: intelligence_analyst, name: Intelligence Analyst OSINT Operator\n20+ signals: open source collection, social media pivot, corporate registry pivot, geolocation from imagery, alias detection, entity disambiguation, communication metadata, dark web monitoring, pattern of life analysis, financial network mapping, adversary profiling, counter-intelligence indicators, travel pattern analysis, data broker exposure, operational security gaps, network graph analysis, satellite imagery analysis, vessel/aircraft tracking.\n5 clusters: osint_collection, network_analysis, identity_resolution, opsec_gaps, adversary_profiling\n5 hypotheses. 8 questions. Output ONLY the YAML.", "BOOKS/ontology_packs/ornament/profession/intelligence_analyst_pack.yaml"),
    ("creator_opsec", "Write ORNAMENT YAML signal pack for content creator OPSEC — adult creators, fan platforms.\nORNAMENT YAML pack format:\nmeta:\n  id: <id>\n  version: \"1.0.0\"\n  name: \"<name>\"\n  description: >\n    <one paragraph>\nsignals:\n  - id: <signal_id>\n    display: \"<display text>\"\n    default_dimensions: [dim1, dim2]\n    default_weight: strong|moderate|weak\n    ownership_hint: person_linked|company_linked|system_linked\n    intentionality_hint: intentional_display|functional|accidental\nclusters:\n  - id: <cluster_id>\n    name: \"<name>\"\n    signal_ids: [sig1, sig2]\n    min_signals: 2\nhypotheses:\n  - id: <hyp_id>\n    statement: \"<statement>\"\n    required_clusters: [cluster_id]\n    min_cluster_strength: 0.5\n    category: legal|financial|behavioral|operational\nquestions:\n  - id: <q_id>\n    target_hypothesis: <hyp_id>\n    text: \"<question>\"\n    rationale: \"<why>\"\n    expected_information_gain: 0.85\n\nid: creator_opsec, name: Content Creator Fan Platform OPSEC\n18+ signals: real name exposure, home address leakage, payment processor trail, fan doxxing attempts, screenshot leaks, watermarking gaps, VPN usage, alternate identity, payment anonymization, DMCA patterns, platform account separation, device hygiene, metadata in content, geolocation exposure, chargeback fraud, subscription data exposure, stalker escalation, legal threat from fans.\n5 clusters: identity_protection, payment_privacy, content_security, fan_threat_detection, operational_separation\n5 hypotheses. 8 questions. Output ONLY the YAML.", "BOOKS/ontology_packs/ornament/opsec/creator_opsec_pack.yaml"),
    ("activist_support", "Write ORNAMENT YAML signal pack for activist and organizer support.\nORNAMENT YAML pack format:\nmeta:\n  id: <id>\n  version: \"1.0.0\"\n  name: \"<name>\"\n  description: >\n    <one paragraph>\nsignals:\n  - id: <signal_id>\n    display: \"<display text>\"\n    default_dimensions: [dim1, dim2]\n    default_weight: strong|moderate|weak\n    ownership_hint: person_linked|company_linked|system_linked\n    intentionality_hint: intentional_display|functional|accidental\nclusters:\n  - id: <cluster_id>\n    name: \"<name>\"\n    signal_ids: [sig1, sig2]\n    min_signals: 2\nhypotheses:\n  - id: <hyp_id>\n    statement: \"<statement>\"\n    required_clusters: [cluster_id]\n    min_cluster_strength: 0.5\n    category: legal|financial|behavioral|operational\nquestions:\n  - id: <q_id>\n    target_hypothesis: <hyp_id>\n    text: \"<question>\"\n    rationale: \"<why>\"\n    expected_information_gain: 0.85\n\nid: activist_profile, name: Activist Organizer Support Profile\n18+ signals: protest attendance, coalition affiliations, legal observer access, encrypted comms, police contact history, civil disobedience record, surveillance awareness, solidarity network, bail fund knowledge, infiltration detection, secure drop usage, press relationships, government watchlist indicators, doxxing exposure, device seizure risk, social media scraping exposure, funding source visibility, foreign agent designation risk.\n5 clusters: organizing_activity, security_culture, legal_preparedness, coalition_infrastructure, surveillance_exposure\n5 hypotheses. 8 questions. Output ONLY the YAML.", "BOOKS/ontology_packs/ornament/profession/activist_organizer_pack.yaml"),
    ("publishing_house", "Write ORNAMENT YAML signal pack for publishing house operations.\nORNAMENT YAML pack format:\nmeta:\n  id: <id>\n  version: \"1.0.0\"\n  name: \"<name>\"\n  description: >\n    <one paragraph>\nsignals:\n  - id: <signal_id>\n    display: \"<display text>\"\n    default_dimensions: [dim1, dim2]\n    default_weight: strong|moderate|weak\n    ownership_hint: person_linked|company_linked|system_linked\n    intentionality_hint: intentional_display|functional|accidental\nclusters:\n  - id: <cluster_id>\n    name: \"<name>\"\n    signal_ids: [sig1, sig2]\n    min_signals: 2\nhypotheses:\n  - id: <hyp_id>\n    statement: \"<statement>\"\n    required_clusters: [cluster_id]\n    min_cluster_strength: 0.5\n    category: legal|financial|behavioral|operational\nquestions:\n  - id: <q_id>\n    target_hypothesis: <hyp_id>\n    text: \"<question>\"\n    rationale: \"<why>\"\n    expected_information_gain: 0.85\n\nid: publishing_operations, name: Publishing House Operations Intelligence\n16+ signals: manuscript acquisition pipeline, author advance structure, foreign rights deals, distribution channel relationships, literary agent network, editorial calendar pressure, printing lead times, bookstore relationships, AI content detection policy, backlist revenue dependence, digital pivot signals, review copy strategy, award submission patterns, author platform requirements, self-publishing competition, subscription model adoption.\n4 clusters: acquisition_pipeline, author_relations, distribution_network, market_positioning\n4 hypotheses. 6 questions. Output ONLY the YAML.", "BOOKS/ontology_packs/ornament/industry/publishing_house_pack.yaml"),
    ("therapy_support", "Write ORNAMENT YAML signal pack for therapeutic support and mental health professional profiling.\nORNAMENT YAML pack format:\nmeta:\n  id: <id>\n  version: \"1.0.0\"\n  name: \"<name>\"\n  description: >\n    <one paragraph>\nsignals:\n  - id: <signal_id>\n    display: \"<display text>\"\n    default_dimensions: [dim1, dim2]\n    default_weight: strong|moderate|weak\n    ownership_hint: person_linked|company_linked|system_linked\n    intentionality_hint: intentional_display|functional|accidental\nclusters:\n  - id: <cluster_id>\n    name: \"<name>\"\n    signal_ids: [sig1, sig2]\n    min_signals: 2\nhypotheses:\n  - id: <hyp_id>\n    statement: \"<statement>\"\n    required_clusters: [cluster_id]\n    min_cluster_strength: 0.5\n    category: legal|financial|behavioral|operational\nquestions:\n  - id: <q_id>\n    target_hypothesis: <hyp_id>\n    text: \"<question>\"\n    rationale: \"<why>\"\n    expected_information_gain: 0.85\n\nid: therapy_profile, name: Therapeutic Relationship and Mental Health Support\n16+ signals: therapeutic alliance signals, trauma disclosure patterns, crisis escalation indicators, medication adherence, social support network, self-harm risk factors, substance use patterns, help-seeking behavior, stigma internalization, treatment compliance, care gap indicators, family system stress, economic stressor exposure, sleep disruption signals, occupational functioning, digital mental health tool usage.\n4 clusters: crisis_indicators, therapeutic_engagement, social_support, functional_assessment\n4 hypotheses. 6 questions. Output ONLY the YAML.", "BOOKS/ontology_packs/ornament/mental_health/therapy_support_pack.yaml"),
    ("lever_ledger", "Write scripts/lever_ledger.py for LUCIDOTA. No fences.\nReads staging_packet from lucidota_storage (psycopg2, LUCIDOTA_GO_STORAGE_DSN env default postgresql:///lucidota_storage).\nComputes per-entity-cluster leverage score from 6 levers:\n1. RTB_VIOLATION: count GRIP+SNARE terms * 200\n2. UNLICENSED_OP: count LIE terms * 250\n3. FINANCIAL_EXPOSURE: sum confidence_bps for EVIDENCE terms / 100\n4. DISPLACEMENT_PATTERN: count SNARE terms * 150\n5. REGULATORY_ATTENTION: count rows where parser_name contains 'regulatory' or 'ornament' * 100\n6. NETWORK_CENTRALITY: count distinct source_id prefix segments * 50\nEntity cluster = group by first 40 chars of source_id.\nRisk bands: Watch<25, Investigate<50, High<75, Priority>=75.\nWrites 05_OUTPUTS/risk/lever_ledger_<ts>.json with full results.\nPrints summary table. mutation_class: read_only + receipt_only.\nsys.path.insert for ROOT. Uses ROOT/05_OUTPUTS. Output ONLY the script.", "scripts/lever_ledger.py"),
    ("pivot_search", "Write scripts/pivot_search.py for LUCIDOTA. No fences.\nCLI: --entity TEXT --depth 1|2 (default 1). psycopg2, LUCIDOTA_GO_STORAGE_DSN.\n1. Find matching staging_packet rows WHERE claim ILIKE %entity% OR raw_anchor ILIKE %entity%\n2. For each match, find all staging_packets sharing same source_id[:40] prefix (co-document entities)\n3. Depth 2: repeat for each co-document entity\n4. Build network dict: {entity_term: {co_occurring_terms: [list], degree: int, source_ids: [list]}}\n5. Sort by degree descending\n6. Write 05_OUTPUTS/network/pivot_<slug>_<ts>.json\n7. Print top-15 network table\nmutation_class: read_only + receipt_only. Output ONLY the script.", "scripts/pivot_search.py"),
    ("pressure_dossier", "Write scripts/pressure_dossier.py for LUCIDOTA. No fences.\nCLI: --entity TEXT. psycopg2, LUCIDOTA_GO_STORAGE_DSN.\n1. Collect all staging_packet rows WHERE claim ILIKE %entity% OR raw_anchor ILIKE %entity%\n2. Group by proposed_term: GRIP, SNARE, LIE, CLAIM, EVIDENCE, GROUP, ENTITY\n3. Build dossier: {entity, collected_at, total_signals, risk_band, evidence_groups: {}, top_claims: [top5 by confidence_bps], source_diversity: count(distinct source prefixes), recommended_actions: []}\n4. recommended_actions: GRIP>3 -> 'File regulatory complaint'; LIE>2 -> 'Request disclosure'; SNARE>2 -> 'Document displacement pattern'; source_diversity>5 -> 'Expand network pivot'\n5. risk_band from total_signals: <5=Watch, <15=Investigate, <30=High, >=30=Priority\n6. Write 05_OUTPUTS/dossiers/dossier_<slug>_<ts>.json. Print summary.\nmutation_class: read_only + receipt_only. Output ONLY the script.", "scripts/pressure_dossier.py")
];
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "workorders" => {
            check_keys(input, &[])?;
            Ok(serde_json::json!({"workorders": WO.iter().map(|w|
            serde_json::json!({"name": w.0, "prompt": w.1, "out_file": w.2,
                "prompt_chars": w.1.chars().count()})).collect::<Vec<_>>() }))
        }
        "payload" => {
            check_keys(input, &["prompt", "max_tokens"])?;
            // Optional max_tokens parsed first (wave66): mistyped value
            // must not be masked by prompt errors. Absent default 2500.
            let max_tokens = match input.get("max_tokens") {
                None => 2500,
                Some(v) => v
                    .as_u64()
                    .filter(|n| (1..=1_000_000).contains(n))
                    .ok_or_else(|| {
                        err(format!(
                            "max_tokens must be an integer in 1..=1000000, got {}",
                            shape(v)
                        ))
                    })?,
            };
            let prompt = text_of(input, "prompt")?;
            if prompt
                .chars()
                .all(|c| c.is_whitespace() || c.is_control() || is_invisible(c))
                || prompt.chars().count() > 100_000
            {
                return Err(err("prompt must be non-blank, capped at 100000 chars"));
            }
            Ok(serde_json::json!({"model": "llama-3.3-70b-versatile",
                "temperature": 0.15,
                "max_tokens": max_tokens,
                "messages": [{"role": "user", "content": prompt}]}))
        }
        "strip_fences" => {
            check_keys(input, &["content"])?;
            // groq_call fence extraction, exact.
            let raw = text_of(input, "content")?;
            if raw.chars().count() > 1_000_000 {
                return Err(err("content capped at 1000000 chars"));
            }
            let mut code = raw.trim().to_string();
            if code.contains("```") {
                code = code.split_once("```").unwrap().1.to_string();
                if code.contains('\n') {
                    code = code.split_once('\n').unwrap().1.to_string();
                }
                if let Some(i) = code.rfind("```") {
                    code.truncate(i);
                }
                code = code.trim().to_string();
            }
            if code
                .chars()
                .all(|c| c.is_whitespace() || c.is_control() || is_invisible(c))
            {
                return Err(err("no code content after fence stripping"));
            }
            Ok(serde_json::json!({"code": code, "bytes": code.len()}))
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
        name: "domain-pack".to_string(),
        codon: "do".to_string(),
        version: "1.0.0".to_string(),
        description:
            "Reference Groq domain-pack dispatch table (scripts/groq_domain_pack_dispatch.py port)"
                .to_string(),
        contracts: vec![
            Contract {
                op: "workorders".to_string(),
                description: "Dispatch table: name, prompt, out_file".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "payload".to_string(),
                description: "Chat payload for a workorder prompt".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["prompt"],"properties":{"prompt":{"type":"string","minLength":1,"maxLength":100000,"description":"non-blank: whitespace/control/invisible-only prompts rejected (handler-enforced)"},"max_tokens":{"type":"integer","minimum":1,"maximum":1000000}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "strip_fences".to_string(),
                description: "Strip markdown fences from model output".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["content"],"properties":{"content":{"type":"string","minLength":1,"maxLength":1000000,"description":"must contain non-blank code after fence stripping (handler-enforced)"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
        ],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven,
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
