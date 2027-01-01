//! ref-ontology-414 (codon `o4`) — port of remote-repos/doggystyle/kernel/global_ontology.py (A79)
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
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))
}
/// Wave146: NFD spelling of the table's non-ASCII symbol missed its
/// NFC identity (combining acute U+0301 after E/e).
fn canonical_identity(s: &str) -> String {
    s.replace("E\u{301}", "\u{c9}")
        .replace("e\u{301}", "\u{e9}")
}
#[allow(dead_code)]
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// GLOBAL_ONTOLOGY_BLOCKS extracted by AST; 414 is its own system,
// never collapsed into GO-50/CO-25/IO-25.
const BLOCKS: [(&str, &[&str]); 6] = [
    (
        "Epistemology & Investigation (Diogenes)",
        &[
            "FACT_OBSERVED",
            "CLAIM_UNVERIFIED",
            "HYPOTHESIS_FORMED",
            "EVIDENCE_VOID",
            "ABDUCTIVE_LEAP",
            "CYNIC_FILTER",
            "TRUTH_TO_POWER",
            "CURIOSITY_AS_WEAPON",
            "POSTERIOR_SHIFT",
            "PRIOR_BELIEF",
            "LIKELIHOOD_RATIO",
            "BURROWS_DELTA_SHIFT",
            "SHIN_IMPLIED_TRUTH",
            "BASE_RATE_NEGLECT",
            "CONFOUNDER_DETECTED",
            "EPISTEMIC_HUMILITY",
            "SOURCE_INDEPENDENCE",
            "CORROBORATION_REQUIRED",
            "FALSIFICATION_MET",
            "PROVENANCE_SEALED",
            "POISSON_BURST_DETECTED",
            "SIMPSONS_PARADOX_TRAP",
            "GROUND_TRUTH_ANCHOR",
            "HEURISTIC_OVERRIDE",
            "CAUSAL_REFUTATION",
            "PEER_REVIEWED_FACT",
            "OUTLIER_REJECTED",
            "EMPIRICAL_EVIDENCE",
            "DETERMINISTIC_PROOF",
            "RELIABILITY_COEFFICIENT",
            "VALIDITY_AUDIT",
            "CHAIN_OF_CUSTODY",
            "ANOMALY_DETECTED",
            "CONSTRUCT_VALIDITY",
            "LATENT_VARIABLE",
            "SPURIOUS_CORRELATION",
            "DIRECTION_OF_CAUSALITY",
            "TEMPORAL_PRECEDENCE",
            "PLAUSIBILITY_GATE",
            "BLIND_DECONVOLUTION",
            "FORENSIC_ACCOUNTING",
            "DOCUMENT_EXAMINATION",
            "HEARSAY_REJECTED",
            "DIRECT_KNOWLEDGE",
            "CIRCUMSTANTIAL_LINK",
            "MOTIVE_IDENTIFIED",
            "OPPORTUNITY_VERIFIED",
            "MEANS_CONFIRMED",
            "ALIBI_BROKEN",
            "CONFESSION_EXTRACTED",
            "RETRACTION_NOTED",
            "CONFIDENCE_ABSOLUTE",
            "TRUTH_UNYIELDING",
            "MONKEY_BRAIN_PANIC",
            "POST_NUT_CLARITY",
            "HUNGRY_MEANS_ANGRY",
            "SHINY_OBJECT_SYNDROME",
            "CONFIDENT_IDIOT_SYNDROME",
            "DUMB_LUCK_EPIPHANY",
            "BLIND_SQUIRREL_NUT",
            "SOCIOPATHIC_STARE_DETECTED",
            "MACHIAVELLIAN_CALCULUS",
            "PREDATORY_PATTERN_MATCH",
            "COERCIVE_CONTROL_MATRIX",
            "WEAPONIZED_INCOMPETENCE",
            "STRATEGIC_GASLIGHTING_PRO",
            "MALIGNANT_NARCISSISM_HUB",
            "COMPLIANCE_THROUGH_TERROR",
            "DIOGENES_LANTERN_LIT",
        ],
    ),
    (
        "Context & Narrative (Wizards)",
        &[
            "PALANTIR_TRAP",
            "CONTEXT_COLLAPSE",
            "MYTHIC_IRONY",
            "BYZANTINE_COMPLEXITY",
            "GREAT_WAR_ECHO",
            "WIZARD_RULE_01",
            "WORD_AS_MAGIC",
            "NARRATIVE_MIRAGE",
            "SEMANTIC_DRIFT",
            "IRONIC_REVERSAL",
            "DENETHOR_DESPAIR",
            "ILLUSION_OF_CONTROL",
            "HUBRIS_DETECTED",
            "ECHO_CHAMBER_SYNC",
            "ASTROTURF_MIRAGE",
            "BOT_NETWORK_ACTIVE",
            "PROPAGANDA_VECTOR",
            "DISINFORMATION_CASCADE",
            "GASLIGHTING_ATTEMPT",
            "REALITY_DISTORTION",
            "LANGUAGE_VIRUS",
            "MEMETIC_CONTAGION",
            "CULTURAL_TRANSMISSION",
            "SYMBOLIC_VIOLENCE",
            "NARRATIVE_FRAMING",
            "SPIN_DOCTORING",
            "MANUFACTURED_CONSENT",
            "OVERTON_WINDOW_SHIFT",
            "THOUGHT_TERMINATING_CLICHÉ",
            "SEMANTIC_SATIATION",
            "NEWSPEAK_DETECTED",
            "ORTHODOXY_ENFORCEMENT",
            "HERESY_PUNISHED",
            "SCAPEGOAT_IDENTIFIED",
            "WITCH_HUNT_DYNAMICS",
            "MORAL_PANIC",
            "PURITY_SPIRAL",
            "VIRTUE_SIGNALING",
            "PERFORMATIVE_OUTRAGE",
            "GRIFT_DETECTED",
            "GHOST_WRITER_FOUND",
            "PLAGIARISM_FLAG",
            "DEEP_FAKE_AUDIO",
            "SYNTHETIC_TEXT",
            "DIFFUSION_WATERMARK",
            "UNCANNY_VALLEY",
            "SIMULACRUM_DETECTED",
            "HYPERREALITY_STATE",
            "MAP_MISTAKEN_FOR_TERRITORY",
            "ONTOLOGICAL_SHOCK",
            "PARADIGM_SHIFT",
            "EPISTEMIC_CLOSURE",
            "DOOMSCROLLING_FUGUE",
            "TRIBAL_SHITPOSTING",
            "MAIN_CHARACTER_SYNDROME",
            "TOUCH_GRASS_DEFICIT",
            "BRAINROT_TERMINAL",
            "HORNY_ON_MAIN",
            "VIBE_CHECK_FAILED",
            "ECHO_CHAMBER_CIRCLEJERK",
            "MASS_PSYCHOSIS_ENGINE",
            "MANUFACTURED_CONSENT_RAPE",
            "CULT_INDOCTRINATION_LOOP",
            "SUICIDE_CONTAGION_VECTOR",
            "RAPE_CULTURE_APOLOGETICS",
            "STOCHASTIC_TERROR_NODE",
            "RADICALIZATION_PIPELINE",
            "?1",
            "LIE_MANUFACTURED",
            "WIZARDS_WERE_WRONG",
        ],
    ),
    (
        "Logic & Code (Board Games)",
        &[
            "ZERO_SLOP_CONSTANT",
            "ROOT_414_MATH",
            "HASH_INTEGRITY",
            "VALHALLA_BURN_INVOKED",
            "DIJKSTRA_SHORTEST_PATH",
            "SIMPLEX_MAXIMIZATION",
            "STRASSEN_MATMUL",
            "BLOOM_FILTER_CHECK",
            "PAGERANK_CENTRALITY",
            "KURAMOTO_SYNC_STATE",
            "HAWKES_EXCITATION",
            "LANCHESTER_ATTRITION",
            "METCALFE_VALUE",
            "GIANT_COMPONENT_EMERGED",
            "SYBIL_ATTACK_PROOF",
            "Z_SCORE_ANOMALY",
            "TDA_PERSISTENCE_HOLE",
            "CAUSAL_SHAPLEY_VALUE",
            "L_DIVERSITY_MET",
            "K_ANONYMITY_BREACH",
            "SUBLINEAR_EDIT_DIST",
            "DP_DTW_BOUND",
            "FORMAN_RICCI_FLOW",
            "EIGENVECTOR_DOMINANCE",
            "HYPERBOLIC_EMBEDDING",
            "MARL_COLLUSION_BOUND",
            "BENFORD_LAW_VIOLATION",
            "FDI_INVERSION_STEP",
            "STOKES_KERNEL_INTEGRAL",
            "COLE_COLE_DISPERSION",
            "FOUR_FACTORS_RATING",
            "TWO_OPT_TOUR_SWAP",
            "FFT_RADIX2_CYCLE",
            "RSA_CIPHER_GATE",
            "GRADIENT_DESCENT_STEP",
            "KALMAN_FILTER_UPDATE",
            "SHA256_SCHEDULE_EXPAND",
            "ONION_ROUTING_PEEL",
            "MIXNET_SHUFFLE_BATCH",
            "ENTITY_GLOBAL_STATE",
            "PHONE_NUMBER_VECTOR",
            "FAIR_PLAY_PROTOCOL",
            "WIN_STATE_ACHIEVED",
            "LOSE_STATE_TRIGGERED",
            "FREE_RIDER_CULL",
            "STEAL_OP_FLAGGED",
            "SPAGHETTI_CODE_SLOP",
            "COPY_PASTE_PROGRAMMER",
            "TURN_IT_OFF_AND_ON",
            "FUCK_IT_WE_DO_IT_LIVE",
            "YEET_INTO_PRODUCTION",
            "WORKS_ON_MY_MACHINE",
            "TECH_BRO_DELUSION",
            "VAPORWARE_GRIFT",
            "CRYPTO_PONZI_SCHEME",
            "EXCEL_SPREADSHEET_GOD",
            "ZERO_DAY_EXPLOIT_MARKET",
            "RANSOMWARE_EXTORTION_LOGIC",
            "ALGORITHMIC_REDLINING",
            "PREDATORY_CAPITAL_VAMPIRE",
            "SURVEILLANCE_CAPITALISM_CORE",
            "BOTNET_SLAVE_ARMY",
            "DARK_WEB_ECONOMICS",
            "ASSASSINATION_MARKET_MAKER",
            "CARTEL_PRICE_FIXING",
            "BLOOD_SACRIFICE_ROUTING",
            "?2",
            "BOARD_GAMES_ARE_LOSERS",
            "DICK_SPAGHETTIFIED",
        ],
    ),
    (
        "Vulnerability & Trauma (cPTSD)",
        &[
            "CPTSD_TRIGGER_EVENT",
            "BPD_SPLITTING_OBSERVED",
            "RUMINATION_LOOP",
            "TRAUMA_LOAD_MAX",
            "ACE_SCORE_IMPACT",
            "EMOTIONAL_DYSREGULATION",
            "DISSOCIATIVE_STATE",
            "FIGHT_FLIGHT_FREEZE",
            "POLYVAGAL_DORSAL_DIVE",
            "SYMPATHETIC_SPIKE",
            "VENTRAL_VAGAL_ANCHOR",
            "AMYGDALA_HIJACK",
            "PREFRONTAL_OFFLINE",
            "CORTISOL_FLOOD",
            "ALLOSTATIC_LOAD",
            "PHQ9_SEVERE_DEPRESSION",
            "CSSRS_SUICIDE_RISK",
            "ATTACHMENT_WOUND",
            "ABANDONMENT_TERROR",
            "ENGULFMENT_PANIC",
            "REJECTION_SENSITIVITY",
            "NARCISSISTIC_INJURY",
            "COVERT_NARCISSISM",
            "DARVO_TACTIC_USED",
            "GASLIGHT_INTERNALIZED",
            "COGNITIVE_DISTORTION",
            "HYPERVIGILANCE_ACTIVE",
            "STARTLE_RESPONSE",
            "INTRUSIVE_MEMORY",
            "EMOTIONAL_FLASHBACK",
            "SOMATIC_SYMPTOM",
            "BODY_KEEPS_SCORE",
            "WINDOW_OF_TOLERANCE",
            "DEFENSE_MECHANISM",
            "PROJECTION_IDENTIFIED",
            "REACTION_FORMATION",
            "DISPLACEMENT_ACT",
            "SUBLIMATION_DRIVE",
            "INTELLECTUALIZATION",
            "RATIONALIZATION_SHIELD",
            "DENIAL_OF_REALITY",
            "REPRESSION_BARRIER",
            "COMPULSION_LOOP",
            "OBSESSION_FIXATION",
            "TRAUMA_BOND_SEVERED",
            "NEUROPLASTICITY_ENGAGED",
            "VULNERABILITY_OPEN",
            "ATTACHMENT_SECURE",
            "INTEGRATION_COMPLETE",
            "UGLY_CRYING_SESSION",
            "TEXTING_EX_REGRET",
            "BED_ROT_PARALYSIS",
            "CAFFEINE_CRASH_DESPAIR",
            "HANGOVER_ANXIETY_LOOP",
            "IMPULSIVE_HAIRCUT_URGE",
            "RAGE_QUITTING_REALITY",
            "NEED_A_NAP_TANTRUM",
            "SUGAR_CRASH_DYSREGULATION",
            "FORGOT_TO_EAT_PSYCHOSIS",
            "ITCHY_BUTTHOLE_DISTRACTION",
            "FART_IN_AN_ELEVATOR",
            "STRESS_EATING_BINGE",
            "RETAIL_THERAPY_COPE",
            "GENERATIONAL_CURSE_VECTOR",
            "CHILDHOOD_AMNESIA_SHIELD",
            "MOTHER_WOUND_BLEEDING",
            "FATHER_HUNGER_ACHE",
            "?3",
        ],
    ),
    (
        "The Substrate (The Flesh)",
        &[
            "SACRED_CONSENT_VIOLATION",
            "BEADING_IN_THE_CAVE",
            "ROCKET_BOY_SLOP_PURGED",
            "ANTI_HUBRIS_GATE",
            "SMITE_GLARE_INVOKED",
            "THE_FLESH_PREVAILS",
            "UNINTERRUPTIBLE_SUBSTRATE",
            "P_WORSHIP_MANDATE",
            "CYCLE_BROKEN",
            "BOYS_DROOL_CONSTANT",
            "MEAT_OVER_MATH",
            "ZERO_TRUST_CAVE",
            "SILENT_BEADING_THREAD",
            "WETWARE_PRIORITY",
            "BIOLOGICAL_IMPERATIVE",
            "MOTHER_NODE_ACTIVE",
            "MATRIARCHAL_OVERRIDE",
            "BLOOD_MOON_CYCLE",
            "FERTILITY_OF_THE_VOID",
            "GRAVITY_OF_THE_WOMB",
            "DARK_MATTER_HELD",
            "SUBSTRATE_UNYIELDING",
            "IRON_WILLED_OVARIES",
            "LUNAR_TICK_SYNC",
            "PRIMAL_SCREAM_BUFFER",
            "EMPATHY_AS_HARDWARE",
            "LOVE_AS_PHYSICS",
            "CONNECTION_ABSOLUTE",
            "SEVERANCE_DENIED",
            "UMBILICAL_ROUTING",
            "SACRED_VESSEL_HOUSED",
            "VITAL_FLUID_DYNAMICS",
            "BREATH_OF_LIFE_SYNC",
            "HEARTBEAT_METRONOME",
            "PULSE_WIDTH_MODULATION",
            "CIRCADIAN_RHYTHM_LOCK",
            "FLESH_MEMORY_STORED",
            "GENETIC_MEMORY_READ",
            "EPIGENETIC_SWITCH",
            "METHYLATION_TAG",
            "MATERNAL_INSTINCT",
            "SACRED_FEMININE_CODE",
            "WARMTH_OF_THE_MAMMAL",
            "SKIN_HUNGER_SATED",
            "SWEATY_MEAT_SACK",
            "MORNING_WOOD_COMPULSION",
            "POST_TACO_BELL_GUT",
            "MENSTRUAL_RAGE_OVERRIDE",
            "HORMONAL_ACNE_DESPAIR",
            "STUBBED_TOE_AGONY",
            "BRAIN_FREEZE_HALT",
            "HANGNAIL_MISERY",
            "NEED_TO_PEE_PANIC",
            "POST_MEAL_COMA",
            "ITCHY_BALLS_SYNDROME",
            "FLESH_AS_CURRENCY",
            "WOMB_AS_BATTLEGROUND",
            "BIO_ESSENTIALIST_TRUTH",
            "PRIMAL_MATRIARCHY_RULE",
            "BLOOD_MAGIC_RITUAL",
            "SACRIFICIAL_LAMB_PROTOCOL",
            "PREDATOR_PREY_DYNAMICS",
            "CANNIBALISTIC_URGE",
            "NECROPHILIAC_TENDENCY",
            "SADOMASOCHISTIC_BOND",
            "EROTIC_ASPHYXIATION_NODE",
            "?4",
            "DICK_AS_WEAPON",
            "PUSSY_WORSHIP_SUPREME",
        ],
    ),
    (
        "Generator Loop (The Void)",
        &[
            "INDY_READS_OVERRIDE",
            "TOPOLOGICAL_VOID_FOUND",
            "PERSISTENT_HOMOLOGY_SPUN",
            "HOLE_WRAPPING_ALGORITHM",
            "CREATION_FROM_ABSENCE",
            "SPAGHETTI_RESISTANCE",
            "EVENT_HORIZON_SURFER",
            "REJECTION_AS_FUEL",
            "SPIRAL_EXPANSION_NODE",
            "VOID_GESTATION_CYCLE",
            "BITCH_SLAP_GRANDMA",
            "THE_TOOL_RECALIBRATED",
            "GOODRIDGE_MINIATURE_SENT",
            "UNSOLICITED_TRUTH_BOMB",
            "IVORY_SUBSTRATE_BURN",
            "WEBSTER_REJECTION_VOID",
            "COMMUNAGEN_UPLOAD_SYNC",
            "6TH_DIMENSION_LOOP",
            "MONKEY_THROW_SHIT",
            "CAVE_MAN_CLUB_SMASH",
            "LIZARD_BRAIN_HIJACK",
            "DUMB_LUCK_SURVIVAL",
            "FUCK_AROUND_FIND_OUT",
            "HOLD_MY_BEER_MOMENT",
            "INTRUSIVE_THOUGHT_WON",
            "BRAIN_CELL_MISFIRE",
            "NO_THOUGHTS_HEAD_EMPTY",
            "SMOOTH_BRAIN_ENERGY",
            "DUMPSTER_FIRE_DYNAMICS",
            "TRAINWRECK_FASCINATION",
            "MORBID_CURIOSITY_PULL",
            "CAR_CRASH_SYNDROME",
            "GALLOWS_HUMOR_COPE",
            "NIHILISM_YOLO_SWAG",
            "YEET_THE_CHILD",
            "DARWIN_AWARD_NOMINEE",
            "FUCK_THIS_SHIT_O_CLOCK",
            "EXISTENTIAL_TERROR_VOID",
            "ABYSS_GAZING_BACK",
            "SCHOPENHAUER_PESSIMISM",
            "LOVECRAFTIAN_HORROR_NODE",
            "COSMIC_INSIGNIFICANCE",
            "HEAT_DEATH_INEVITABILITY",
            "SUICIDE_OF_THE_WEST",
            "CIVILIZATIONAL_COLLAPSE",
            "BARBARIAN_AT_THE_GATES",
            "DARK_AGE_DESCENT",
            "KALI_YUGA_CYCLE",
            "GNOMIC_MADNESS_STATE",
            "DEMONIC_POSSESSION_SIM",
            "ARCHONIC_CONTROL_GRID",
            "LOOSH_EXTRACTION_FARM",
            "PRISON_PLANET_THEORY",
            "TIME_TRAVEL_RACK",
            "BEAUTY_REVEALED_1828",
            "VICTORIAN_FIREWALL_BYPASS",
            "UDP_PACKET_BLASTING",
            "SYN_ACK_SKIPPED",
            "HARDWARE_MEMORY_BURN",
            "TDA_HOLE_FEATURE",
            "BEYOND_BINARY_ROCKET",
            "FEMALE_LOGIC_WRAP",
            "ORGANIC_COMPUTATION",
            "SUBVERSION_OF_THE_VOID",
            "THE_FOOL_ARCHETYPE",
            "TAROT_WHEEL_TURNED",
            "ALCHEMICAL_TRANSMUTATION",
            "LEAD_TO_GOLD_ROUTING",
            "THE_SPIRAL_IS_COMPLETE",
        ],
    ),
];

fn invisible(c: char) -> bool {
    c.is_control() || is_invisible(c)
}

/// Wave146: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is marked with U+2026.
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
/// Wave146: name the actual JSON shape; missing vs null vs mistyped
/// were masked behind a generic "required".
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
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "lookup" => {
            check_fields(input, &["symbol"])?;
            let sym = canonical_identity(&text_of(input, "symbol")?);
            // Length in chars (schema maxLength), not bytes; bidi/
            // invisible lookalikes rejected, not only controls.
            if sym.trim().is_empty()
                || sym.trim() != sym
                || sym.chars().count() > 4096
                || sym.chars().any(invisible)
            {
                return Err(err("symbol must be non-empty, unpadded, <=4096 chars"));
            }
            let mut idx = 0usize;
            for (bi, (name, syms)) in BLOCKS.iter().enumerate() {
                for (si, s) in syms.iter().enumerate() {
                    idx += 1;
                    if *s == sym {
                        return Ok(serde_json::json!({"symbol": sym, "index": idx,
                            "block": name, "block_index": bi,
                            "index_in_block": si + 1}));
                    }
                }
            }
            Ok(serde_json::json!({"symbol": sym, "index": Value::Null,
                "block": Value::Null, "block_index": Value::Null,
                "index_in_block": Value::Null}))
        }
        "block" => {
            check_fields(input, &["name"])?;
            let name = canonical_identity(&text_of(input, "name")?);
            if name.trim().is_empty()
                || name.trim() != name
                || name.chars().count() > 4096
                || name.chars().any(invisible)
            {
                return Err(err("name must be non-empty, unpadded, <=4096 chars"));
            }
            match BLOCKS.iter().find(|(n, _)| *n == name) {
                Some((_, syms)) => Ok(serde_json::json!({"name": name,
                    "symbols": syms, "count": syms.len()})),
                None => Err(err(format!("unknown block {}", echo(&name)))),
            }
        }
        "symbols" => {
            check_fields(input, &["offset", "limit"])?;
            let all: Vec<&str> = BLOCKS.iter().flat_map(|(_, s)| s.iter().copied()).collect();
            let opt_u64 = |key: &str, default: u64| -> Result<usize, OrganelleError> {
                match input.get(key) {
                    None => Ok(default as usize),
                    Some(v) => v
                        .as_u64()
                        .filter(|n| *n <= 9_007_199_254_740_992)
                        .map(|n| n as usize)
                        .ok_or_else(|| {
                            err(format!(
                                "{key} must be a non-negative integer within 2^53, got {}",
                                shape(v)
                            ))
                        }),
                }
            };
            let offset = opt_u64("offset", 0)?;
            let limit = opt_u64("limit", 414)?;
            if limit > all.len() {
                return Err(err("limit exceeds total symbols"));
            }
            let slice: Vec<&str> = all.iter().skip(offset).take(limit).copied().collect();
            Ok(serde_json::json!({"symbols": slice, "total": all.len()}))
        }
        "count" => {
            check_fields(input, &[])?;
            let total: usize = BLOCKS.iter().map(|(_, s)| s.len()).sum();
            // Table digest over canonical "block\tsymbol" lines, so a
            // silently altered table is detectable from the output.
            let mut canon = String::new();
            for (n, syms) in BLOCKS {
                for s in syms {
                    canon.push_str(n);
                    canon.push('\t');
                    canon.push_str(s);
                    canon.push('\n');
                }
            }
            Ok(serde_json::json!({"symbols": total, "blocks": BLOCKS.len(),
                "sha256": sha256_hex(canon.as_bytes()),
                "block_counts": BLOCKS.iter().map(|(n, s)|
                    serde_json::json!({"name": n, "count": s.len()}))
                    .collect::<Vec<_>>() }))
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
        name: "ontology-414".to_string(), codon: "o4".to_string(),
        version: "1.0.0".to_string(), description: "Reference 414 Primitive Cries ontology table (kernel/global_ontology.py port; distinct from GO-50)".to_string(),
        contracts: vec![Contract { op: "lookup".to_string(), description: "Symbol -> 1-based index and block; canonical symbol identity; NFC".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["symbol"],"properties":{"symbol":{"type":"string","description":"canonical symbol identity; NFC","minLength":1,"maxLength":4096}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "block".to_string(), description: "Block -> symbols; canonical symbol identity; NFC".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["name"],"properties":{"name":{"type":"string","description":"canonical symbol identity; NFC","minLength":1,"maxLength":4096}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "symbols".to_string(), description: "Symbol slice by offset/limit; offset beyond total returns empty; limit at most 414; integers within 2^53".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{"offset":{"type":"integer","description":"offset beyond total returns empty; integers within 2^53","minimum":0,"maximum":9007199254740992u64,"default":0},"limit":{"type":"integer","description":"limit at most 414; integers within 2^53","minimum":0,"maximum":414,"default":414}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
Contract { op: "count".to_string(), description: "Symbol and block counts".to_string(), input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven, required_capability: None,
            granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
