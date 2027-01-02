//! The v1 → v2 converter (TYPED-DAG-DESIGN §11.2): a deterministic
//! tool, not a model. It migrates a v1 spec **iff** the spec carries an
//! `x-louisiana` extension — the extension is where the wiring lives.
//! Bare v1 specs have nothing to convert *from* (§11.4) and are
//! rejected, not guessed at.
//!
//! Typing discipline (rule 6, honestly applied): workflow-boundary
//! values take the extension's declared types; a step output that is a
//! workflow output's source inherits that boundary type; every other
//! interior artifact is typed by a **nominal record schema named for
//! the artifact itself** (zero fields — the steps pass these artifacts
//! whole and inspect nothing in the wiring; §12's rule is that an
//! unclassifiable value gets a named schema, not an escape hatch). No
//! type is ever inferred from prose descriptions.
//!
//! Known-shape conversions only (rule 5): `verifies` pairs become
//! subject edges (rule 3); obligations become `Obligation` nodes, with
//! an explicitly inserted verdict-extraction node wherever the probe
//! step has no Verdict output (rule 4 + §13.2 — the insertion is
//! marked in the node's `doc` and named in the conversion report);
//! `gates[]` prose matches none of the three known shapes in a way
//! these files can express without inventing verdict ports, so gates
//! are **reported, not converted** (rule 5) and listed in the report.

use crate::workflow2::*;
use serde_json::Value;
use std::collections::BTreeMap;
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConvertError {
    #[error("not a v1 spec object with an `x-louisiana` extension: {0}")]
    NotConvertible(String),
    #[error("conversion failure at {where_}: {detail}")]
    Failure { where_: String, detail: String },
}

/// What the converter did, per file — including everything it did NOT
/// do (rule 5 reports, rule 4 insertions).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConversionReport {
    pub inserted_verdict_nodes: Vec<String>,
    pub unconverted_gates: Vec<String>,
    pub nominal_schemas: Vec<String>,
    /// Outputs nothing consumes: marked `terminal` (kept for the
    /// record) rather than wired to an invented consumer.
    pub terminal_outputs: Vec<String>,
}

fn bounded(s: &str) -> String {
    // Wave160: extended invisibles masked, U+2026 truncation marker.
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control()
                || matches!(c, '\u{ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                    | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                    | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
                    | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                    | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
            {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().nth(64).is_some() {
        out.push('\u{2026}');
    }
    out
}

fn fail<T>(where_: impl Into<String>, detail: impl Into<String>) -> Result<T, ConvertError> {
    // Wave125: caller strings in error echoes bounded/masked.
    Err(ConvertError::Failure {
        where_: bounded(&where_.into()),
        detail: bounded(&detail.into()),
    })
}

fn pascal(name: &str) -> String {
    name.split(|c: char| c == '-' || c == '_')
        .filter(|s| !s.is_empty())
        .map(|s| {
            let mut chars = s.chars();
            match chars.next() {
                Some(f) => f.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

fn extension_type(s: &str, where_: &str) -> Result<ValueType, ConvertError> {
    Ok(match s {
        "Directory" => ValueType::Directory,
        "File" => ValueType::File,
        "string" => ValueType::String,
        "digest" => ValueType::Digest,
        "receipt" => ValueType::Receipt,
        "int" => ValueType::Int,
        "float" => ValueType::Float,
        "bool" => ValueType::Bool,
        "receipt[]" => ValueType::Array(Box::new(ValueType::Receipt)),
        other => {
            return fail(
                where_,
                format!("unknown extension type `{other}` — no guessed type"),
            )
        }
    })
}

fn parse_source(raw: &str) -> PortSource {
    if let Some(name) = raw.strip_prefix("workflow-input:") {
        PortSource::WorkflowInput(name.to_string())
    } else if let Some((node, port)) = raw.split_once('/') {
        PortSource::NodeOutput {
            node: node.to_string(),
            port: port.to_string(),
        }
    } else {
        // A bare name in these extensions is a workflow input.
        PortSource::WorkflowInput(raw.to_string())
    }
}

/// Convert one v1 spec JSON (with extension) to a v2 spec.
/// `proposal_token_budget` is a migration-supplied constant: the
/// extensions state proposal budgets in prose ("one bounded model call
/// set") and §5.3 requires a number; the number is a policy decision
/// recorded in the migrated spec's `doc`, never derived from prose.
pub fn convert_v1(
    spec_json: &Value,
    proposal_token_budget: u64,
) -> Result<(WorkflowSpecV2, ConversionReport), ConvertError> {
    let obj = spec_json
        .as_object()
        .ok_or_else(|| ConvertError::NotConvertible("spec is not a JSON object".into()))?;
    let ext = obj
        .get("x-louisiana")
        .ok_or_else(|| {
            ConvertError::NotConvertible(
                "no x-louisiana extension: bare v1 specs carry no wiring to convert (§11.4)".into(),
            )
        })?
        .clone();
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| ConvertError::NotConvertible("spec has no id".into()))?
        .to_string();
    let steps = obj
        .get("steps")
        .and_then(Value::as_array)
        .ok_or_else(|| ConvertError::NotConvertible("spec has no steps array".into()))?;
    // Mistyped extension shapes were silently ignored/defaulted (wave32).
    if id.trim().is_empty() {
        return Err(ConvertError::NotConvertible("spec id is blank".into()));
    }
    if steps.len() > 1024 {
        return fail("steps", "steps capped at 1024");
    }
    if !ext.is_object() {
        return Err(ConvertError::NotConvertible(
            "x-louisiana extension is not an object".into(),
        ));
    }
    for key in ["inputs", "outputs", "steps", "composition"] {
        if let Some(v) = ext.get(key) {
            if !v.is_object() {
                return fail("x-louisiana", format!("`{key}` must be an object"));
            }
        }
    }
    if let Some(v) = ext.get("verification_obligations") {
        if !v.is_array() {
            return fail("x-louisiana", "`verification_obligations` must be an array");
        }
    }
    if let Some(v) = ext.get("gates") {
        if !v.is_array() {
            return fail("x-louisiana", "`gates` must be an array");
        }
    }

    let mut report = ConversionReport::default();

    // Workflow inputs/outputs (typed boundary).
    let mut inputs: Vec<WorkflowInput> = Vec::new();
    let mut input_types: BTreeMap<String, ValueType> = BTreeMap::new();
    if let Some(ins) = ext.get("inputs").and_then(Value::as_object) {
        for (name, def) in ins {
            if !def.is_object() {
                return fail(
                    format!("workflow input {name}"),
                    "input definition must be an object",
                );
            }
            let ty = extension_type(
                def.get("type").and_then(Value::as_str).unwrap_or(""),
                &format!("workflow input {name}"),
            )?;
            input_types.insert(name.clone(), ty.clone());
            inputs.push(WorkflowInput {
                name: name.clone(),
                ty,
                default: None,
            });
        }
    }
    let mut outputs: Vec<WorkflowOutput> = Vec::new();
    // artifact (step/output) -> boundary type, from workflow outputs.
    let mut boundary_types: BTreeMap<(String, String), ValueType> = BTreeMap::new();
    if let Some(outs) = ext.get("outputs").and_then(Value::as_object) {
        for (name, def) in outs {
            if !def.is_object() {
                return fail(
                    format!("workflow output {name}"),
                    "output definition must be an object",
                );
            }
            let ty = extension_type(
                def.get("type").and_then(Value::as_str).unwrap_or(""),
                &format!("workflow output {name}"),
            )?;
            // Wave125: missing/mistyped outputSource defaulted to input "".
            let raw_source = def
                .get("outputSource")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| ConvertError::Failure {
                    where_: bounded(&format!("workflow output {name}")),
                    detail: "outputSource must be a non-blank string".into(),
                })?;
            let source = parse_source(raw_source);
            if let PortSource::NodeOutput { node, port } = &source {
                boundary_types.insert((node.clone(), port.clone()), ty.clone());
            }
            outputs.push(WorkflowOutput {
                name: name.clone(),
                ty,
                output_source: source,
            });
        }
    }

    // Composition (subworkflow) map: run-<stage> -> spec id.
    let mut subworkflows: BTreeMap<String, String> = BTreeMap::new();
    if let Some(comp) = ext.get("composition") {
        if let Some(stages_v) = comp.get("stages") {
            let stages = stages_v.as_array().ok_or_else(|| ConvertError::Failure {
                where_: "composition".into(),
                detail: "`stages` must be an array".into(),
            })?;
            for st in stages {
                match (
                    st.get("stage").and_then(Value::as_str),
                    st.get("spec_id").and_then(Value::as_str),
                ) {
                    (Some(stage), Some(spec_id))
                        if !stage.trim().is_empty() && !spec_id.trim().is_empty() =>
                    {
                        subworkflows.insert(format!("run-{stage}"), spec_id.to_string());
                    }
                    _ => {
                        return fail(
                            "composition",
                            "stage entries need non-blank stage + spec_id",
                        )
                    }
                }
            }
        }
    }

    // Wave125: a proposal step with a zero token budget converted to an
    // invalid v2 budget instead of failing at conversion time.
    if proposal_token_budget == 0
        && steps
            .iter()
            .any(|s| s.get("kind").and_then(Value::as_str) == Some("model_proposal"))
    {
        return fail(
            "proposal_token_budget",
            "proposal steps require a non-zero token budget",
        );
    }
    let ext_steps = ext.get("steps").cloned().unwrap_or(Value::Null);

    // First pass: determine every step output's type.
    // (step, artifact) -> type.
    let mut output_types: BTreeMap<(String, String), ValueType> = BTreeMap::new();
    let mut schemas: BTreeMap<String, RecordSchema> = BTreeMap::new();
    let mut step_kind: BTreeMap<String, String> = BTreeMap::new();
    let mut step_verifies: BTreeMap<String, String> = BTreeMap::new();
    for s in steps {
        // Missing id/kind defaulted to "" and duplicate ids overwrote
        // each other in these maps (wave32).
        let sid = s
            .get("id")
            .and_then(Value::as_str)
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| ConvertError::Failure {
                where_: "steps".into(),
                detail: "every step needs a non-blank id".into(),
            })?
            .to_string();
        let kind = s
            .get("kind")
            .and_then(Value::as_str)
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| ConvertError::Failure {
                where_: sid.clone(),
                detail: "every step needs a non-blank kind".into(),
            })?
            .to_string();
        if step_kind.contains_key(&sid) {
            return fail(&sid, "duplicate step id");
        }
        if let Some(v) = s.get("verifies") {
            let v = v.as_str().ok_or_else(|| ConvertError::Failure {
                where_: sid.clone(),
                detail: "`verifies` must be a string".into(),
            })?;
            step_verifies.insert(sid.clone(), v.to_string());
        }
        step_kind.insert(sid.clone(), kind);
    }
    for s in steps {
        let sid = s
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let kind = step_kind[&sid].clone();
        let outs = ext_steps
            .get(&sid)
            .and_then(|e| e.get("out"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for out in outs {
            let artifact = match out.as_str().filter(|s| !s.trim().is_empty()) {
                Some(a) => a.to_string(),
                None => return fail(&sid, "step outputs must be non-blank strings"),
            };
            let key = (sid.clone(), artifact.clone());
            if let Some(bt) = boundary_types.get(&key) {
                output_types.insert(key, bt.clone());
                continue;
            }
            // Nominal schema for the artifact.
            let schema_name = pascal(&artifact);
            schemas.entry(schema_name.clone()).or_insert_with(|| {
                report.nominal_schemas.push(schema_name.clone());
                RecordSchema {
                    name: schema_name.clone(),
                    def: SchemaDef::Record { fields: vec![] },
                }
            });
            let base = ValueType::Record(schema_name);
            let ty = match kind.as_str() {
                "model_proposal" => ValueType::Proposal(Box::new(base)),
                "verification_check" => {
                    // The check's named output is its Verified<T> port;
                    // T is the subject proposal's payload type.
                    let proposal_step = step_verifies.get(&sid).cloned().unwrap_or_default();
                    let subject_artifact = ext_steps
                        .get(&sid)
                        .and_then(|e| e.get("in"))
                        .and_then(Value::as_object)
                        .and_then(|ins| {
                            ins.values().find_map(|v| {
                                let raw = v.as_str()?;
                                if raw.starts_with(&format!("{proposal_step}/")) {
                                    Some(raw.split('/').nth(1).unwrap_or_default().to_string())
                                } else {
                                    None
                                }
                            })
                        })
                        .unwrap_or_default();
                    let inner = output_types
                        .get(&(proposal_step.clone(), subject_artifact.clone()))
                        .and_then(|t| t.taint_inner().cloned())
                        .unwrap_or(base);
                    ValueType::Verified(Box::new(inner))
                }
                _ => base,
            };
            output_types.insert(key, ty);
        }
    }

    // Second pass: build nodes in v1 step order.
    let mut nodes: Vec<Node> = Vec::new();
    for s in steps {
        let sid = s
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let kind_str = step_kind[&sid].clone();
        let kind = match kind_str.as_str() {
            "deterministic_op" => NodeKind::Op,
            "model_proposal" => NodeKind::Proposal,
            "verification_check" => NodeKind::Check,
            other => return fail(&sid, format!("unknown v1 step kind `{other}`")),
        };
        let wiring = ext_steps.get(&sid).cloned().unwrap_or(Value::Null);
        let mut in_ports: Vec<InputPort> = Vec::new();
        if let Some(ins) = wiring.get("in").and_then(Value::as_object) {
            for (pname, raw) in ins {
                let raw = match raw.as_str().filter(|s| !s.trim().is_empty()) {
                    Some(r) => r,
                    None => {
                        return fail(
                            &sid,
                            format!("input port `{pname}` source must be a non-blank string"),
                        )
                    }
                };
                let source = parse_source(raw);
                let is_subject = kind == NodeKind::Check
                    && matches!(&source, PortSource::NodeOutput { node, .. }
                        if step_verifies.get(&sid).map(|v| v == node).unwrap_or(false));
                let ty = match &source {
                    PortSource::WorkflowInput(n) => input_types
                        .get(n)
                        .cloned()
                        .ok_or_else(|| ConvertError::Failure {
                            where_: sid.clone(),
                            detail: format!("input port `{pname}` sources unknown workflow input `{n}`"),
                        })?,
                    PortSource::NodeOutput { node, port } => output_types
                        .get(&(node.clone(), port.clone()))
                        .cloned()
                        .ok_or_else(|| ConvertError::Failure {
                            where_: sid.clone(),
                            detail: format!(
                                "input port `{pname}` sources untyped output `{node}/{port}` — conversion failure naming the port (§11.2 rule 6)"
                            ),
                        })?,
                    _ => {
                        return fail(
                            &sid,
                            format!("input port `{pname}` has a non-port source in the extension"),
                        )
                    }
                };
                in_ports.push(InputPort {
                    name: if is_subject {
                        "subject".to_string()
                    } else {
                        pname.clone()
                    },
                    ty,
                    default: None,
                    sources: vec![source],
                    merge: None,
                    pick: None,
                });
            }
        }
        let mut out_ports: Vec<OutputPort> = Vec::new();
        if let Some(outs) = wiring.get("out").and_then(Value::as_array) {
            for out in outs {
                let artifact = match out.as_str().filter(|s| !s.trim().is_empty()) {
                    Some(a) => a.to_string(),
                    None => return fail(&sid, "step outputs must be non-blank strings"),
                };
                let ty = output_types[&(sid.clone(), artifact.clone())].clone();
                out_ports.push(OutputPort {
                    name: artifact,
                    ty,
                    terminal: false,
                });
            }
        }
        if kind == NodeKind::Check {
            out_ports.push(OutputPort {
                name: "verdict".to_string(),
                ty: ValueType::Verdict,
                // A check's verdict is kept for the record (and wired
                // to obligations where they probe this check).
                terminal: true,
            });
        }
        // depends_on: drop entries duplicating a direct data edge;
        // the rest become `after` (rule 2).
        let data_sources: std::collections::HashSet<String> = in_ports
            .iter()
            .flat_map(|p| p.sources.iter())
            .filter_map(|s| match s {
                PortSource::NodeOutput { node, .. } => Some(node.clone()),
                _ => None,
            })
            .collect();
        let mut after: Vec<String> = Vec::new();
        if let Some(deps) = wiring.get("depends_on").and_then(Value::as_array) {
            for d in deps {
                let d = match d.as_str().filter(|s| !s.trim().is_empty()) {
                    Some(d) => d.to_string(),
                    None => return fail(&sid, "depends_on entries must be non-blank strings"),
                };
                if !data_sources.contains(&d) && !after.contains(&d) {
                    after.push(d);
                }
            }
        }
        let budget = if kind == NodeKind::Proposal {
            Budget {
                max_wall_ms: None,
                max_tokens: Some(proposal_token_budget),
                max_output_bytes: None,
            }
        } else {
            Budget::default()
        };
        nodes.push(Node {
            id: sid.clone(),
            kind,
            // The extension names no per-step registry capability id;
            // none is invented here.
            capability: None,
            subworkflow: subworkflows.get(&sid).cloned(),
            inputs: in_ports,
            outputs: out_ports,
            after,
            when: None,
            requires: vec![],
            ensures: vec![],
            budget,
            retry: vec![],
            catch: vec![],
            obligation: None,
            loop_spec: None,
            doc: s
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        });
    }

    // Obligations (rule 4): Obligation nodes + verdict extraction
    // where the probe has no Verdict output.
    let mut extra_nodes: Vec<Node> = Vec::new();
    if let Some(obs) = ext
        .get("verification_obligations")
        .and_then(Value::as_array)
    {
        for o in obs {
            // Wave125: mistyped obligation fields defaulted silently
            // (mandatory "yes" became optional; invariant truncated).
            let oid = match o
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                Some(v) => v.to_string(),
                None => {
                    return fail(
                        "verification_obligations",
                        "obligation id must be a non-blank string",
                    )
                }
            };
            let probe = match o
                .get("probe_step")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                Some(v) => v.to_string(),
                None => return fail(&oid, "probe_step must be a non-blank string"),
            };
            let mandatory = match o.get("mandatory") {
                None => false,
                Some(v) => match v.as_bool() {
                    Some(b) => b,
                    None => return fail(&oid, "mandatory must be a boolean"),
                },
            };
            let invariant = match o.get("invariant") {
                None => None,
                Some(v) => match v.as_u64().and_then(|n| u32::try_from(n).ok()) {
                    Some(n) => Some(n),
                    None => return fail(&oid, "invariant must be a u32 integer"),
                },
            };
            let statement = match o.get("text") {
                None => String::new(),
                Some(v) => match v.as_str() {
                    Some(s) => s.to_string(),
                    None => return fail(&oid, "text must be a string"),
                },
            };
            let probe_node = nodes
                .iter()
                .find(|n| n.id == probe)
                .ok_or_else(|| ConvertError::Failure {
                    where_: oid.clone(),
                    detail: format!("obligation probe step `{probe}` does not exist"),
                })?
                .clone();
            // verdict_in source.
            let verdict_source = if probe_node.kind == NodeKind::Check {
                PortSource::NodeOutput {
                    node: probe.clone(),
                    port: "verdict".to_string(),
                }
            } else {
                let extract_id = format!("{probe}-verdict");
                if !extra_nodes.iter().any(|n| n.id == extract_id) {
                    let probe_out =
                        probe_node
                            .outputs
                            .first()
                            .ok_or_else(|| ConvertError::Failure {
                                where_: oid.clone(),
                                detail: format!(
                                    "probe step `{probe}` has no output to extract a verdict from"
                                ),
                            })?;
                    extra_nodes.push(Node {
                        id: extract_id.clone(),
                        kind: NodeKind::Op,
                        capability: None,
                        subworkflow: None,
                        inputs: vec![InputPort {
                            name: "subject".to_string(),
                            ty: probe_out.ty.clone(),
                            default: None,
                            sources: vec![PortSource::NodeOutput {
                                node: probe.clone(),
                                port: probe_out.name.clone(),
                            }],
                            merge: None,
                            pick: None,
                        }],
                        outputs: vec![OutputPort {
                            name: "verdict".to_string(),
                            ty: ValueType::Verdict,
                            terminal: false,
                        }],
                        after: vec![],
                        when: None,
                        requires: vec![],
                        ensures: vec![],
                        budget: Budget::default(),
                        retry: vec![],
                        catch: vec![],
                        obligation: None,
                        loop_spec: None,
                        doc: format!(
                            "Inserted by converter (TYPED-DAG-DESIGN §11.2 rule 4 / §13.2): probe step `{probe}` emits artifacts, not a Verdict; this node is the designated verdict-extraction point for obligations probing it."
                        ),
                    });
                    report.inserted_verdict_nodes.push(extract_id.clone());
                }
                PortSource::NodeOutput {
                    node: extract_id,
                    port: "verdict".to_string(),
                }
            };
            // Subject: the probe's own primary input, rewired.
            let mut obl_inputs: Vec<InputPort> = Vec::new();
            if let Some(primary) = probe_node.inputs.first() {
                obl_inputs.push(InputPort {
                    name: "subject".to_string(),
                    ty: primary.ty.clone(),
                    default: None,
                    sources: primary.sources.clone(),
                    merge: None,
                    pick: None,
                });
            }
            obl_inputs.push(InputPort {
                name: "verdict_in".to_string(),
                ty: ValueType::Verdict,
                default: None,
                sources: vec![verdict_source],
                merge: None,
                pick: None,
            });
            extra_nodes.push(Node {
                id: oid.clone(),
                kind: NodeKind::Obligation,
                capability: None,
                subworkflow: None,
                inputs: obl_inputs,
                outputs: vec![OutputPort {
                    name: "verdict".to_string(),
                    ty: ValueType::Verdict,
                    terminal: true,
                }],
                after: vec![],
                when: None,
                requires: vec![],
                ensures: vec![],
                budget: Budget::default(),
                retry: vec![],
                catch: vec![],
                obligation: Some(ObligationDecl {
                    obligation_id: oid.clone(),
                    invariant,
                    statement,
                    mandatory,
                }),
                loop_spec: None,
                doc: String::new(),
            });
        }
    }
    nodes.extend(extra_nodes);

    // Terminal pass: any output with no consumer anywhere (node inputs,
    // workflow outputs) is an artifact kept for the record. Marking it
    // `terminal` is the honest v2 annotation for what v1 left implicit;
    // every such output is named in the report.
    {
        let mut consumed: std::collections::HashSet<(String, String)> = Default::default();
        for n in &nodes {
            for p in &n.inputs {
                for s in &p.sources {
                    if let PortSource::NodeOutput { node, port } = s {
                        consumed.insert((node.clone(), port.clone()));
                    }
                }
            }
        }
        for o in &outputs {
            if let PortSource::NodeOutput { node, port } = &o.output_source {
                consumed.insert((node.clone(), port.clone()));
            }
        }
        for n in &mut nodes {
            for o in &mut n.outputs {
                if !o.terminal && !consumed.contains(&(n.id.clone(), o.name.clone())) {
                    o.terminal = true;
                    report.terminal_outputs.push(format!("{}/{}", n.id, o.name));
                }
            }
        }
    }

    // Gates: reported, not guessed (rule 5).
    if let Some(gates) = ext.get("gates").and_then(Value::as_array) {
        for g in gates {
            // Wave125: mistyped gate fields defaulted to empty strings.
            let after = g.get("after").and_then(Value::as_str);
            let rule = g.get("rule").and_then(Value::as_str);
            match (after, rule) {
                (Some(a), Some(r)) if !a.trim().is_empty() && !r.trim().is_empty() => {
                    report.unconverted_gates.push(format!("after={a} rule={r}"));
                }
                _ => return fail("gates", "gate entries need non-blank string after + rule"),
            }
        }
    }

    // Wave125: mistyped receipt fields defaulted/filtered silently.
    let receipt = match ext.get("receipt") {
        None => None,
        Some(r) => {
            let predicate_type = match r
                .get("predicateType")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                Some(v) => v.to_string(),
                None => return fail("receipt", "predicateType must be a non-blank string"),
            };
            let required_fields = match r.get("predicate_required_fields") {
                None => Vec::new(),
                Some(v) => match v.as_array() {
                    Some(a) => {
                        let mut fields = Vec::new();
                        for f in a {
                            match f.as_str().filter(|s| !s.trim().is_empty()) {
                                Some(s) => fields.push(s.to_string()),
                                None => {
                                    return fail(
                                        "receipt",
                                        "predicate_required_fields must be non-blank strings",
                                    )
                                }
                            }
                        }
                        fields
                    }
                    None => return fail("receipt", "predicate_required_fields must be an array"),
                },
            };
            Some(ReceiptRequirement {
                predicate_type,
                required_fields,
            })
        }
    };

    let spec = WorkflowSpecV2 {
        format: FORMAT_V2.to_string(),
        id,
        schemas: schemas.into_values().collect(),
        inputs,
        outputs,
        nodes,
        receipt,
        // Wave125: max_ai_bps truncated through `as u16` (66036 -> 500)
        // and mistyped values were ignored.
        max_ai_bps: match obj.get("max_ai_bps") {
            None => None,
            Some(v) => match v.as_u64().filter(|n| *n <= 10_000) {
                Some(n) => Some(n as u16),
                None => {
                    return fail(
                        "max_ai_bps",
                        "max_ai_bps must be an integer in 0..=10000",
                    )
                }
            },
        },
        doc: format!(
            "Migrated from the v1 spec + x-louisiana extension by the deterministic converter (luci2ota-layer2 convert_v1). Proposal token budgets ({proposal_token_budget}) are a migration-supplied constant: the extensions state budgets in prose and TYPED-DAG-DESIGN §5.3 requires a number. Unconverted gates (rule 5, reported not guessed): {}",
            if report.unconverted_gates.is_empty() {
                "none".to_string()
            } else {
                report.unconverted_gates.join(" | ")
            }
        ),
    };
    Ok((spec, report))
}

/// Round-trip projection (§11.2 rule 7b): the v1 step sequence, kinds,
/// and `verifies` pairs a converted spec projects back to. Inserted
/// verdict-extraction nodes and Obligation nodes are converter
/// additions and are excluded; everything else must match the source
/// v1 spec exactly.
pub fn project_v1_steps(spec: &WorkflowSpecV2) -> Vec<(String, String, Option<String>)> {
    spec.nodes
        .iter()
        .filter(|n| n.kind != NodeKind::Obligation)
        .filter(|n| !n.doc.starts_with("Inserted by converter"))
        .map(|n| {
            let kind = match n.kind {
                NodeKind::Op => "deterministic_op",
                NodeKind::Proposal => "model_proposal",
                NodeKind::Check => "verification_check",
                _ => "other",
            }
            .to_string();
            let verifies = if n.kind == NodeKind::Check {
                n.input("subject")
                    .and_then(|p| p.sources.first())
                    .and_then(|s| match s {
                        PortSource::NodeOutput { node, .. } => Some(node.clone()),
                        _ => None,
                    })
            } else {
                None
            };
            (n.id.clone(), kind, verifies)
        })
        .collect()
}
