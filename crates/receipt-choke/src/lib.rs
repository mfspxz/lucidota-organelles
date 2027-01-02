//! receipt-choke: ONE end-to-end receipted choke point.
//! ingest -> quarantine/reject -> append SHA-256 hash chain -> witness
//! verify (independent recomputation, also as separate CLI process) ->
//! verify against registry file. Serialized fan-in: single-writer &mut
//! choke; parallel lanes submit, fan-in is one-at-a-time, redacted export
//! carries hashes/states only, never payload text.
//! Composes ontology-core (unified). Inclusion in chain proves logging at
//! seq N, NOT truth of payload (Trillian/Sigstore claimant separation).
use ontology_core::*;
use std::collections::BTreeMap;

pub use ontology_core::{hex, sha256, unhex};

/// Wave93: error echoes carried attacker-controlled field names
/// unbounded with control/bidi verbatim.
fn bounded_echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control()
                || matches!(c,
                    // Wave128: extended invisible set.
                    '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                    | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
                    | '\u{200b}'..='\u{200f}'
                    | '\u{2028}' | '\u{2029}'
                    | '\u{202a}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}'
                    | '\u{2800}' | '\u{3164}'
                    | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                    | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
            {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegistryEntry {
    pub synthetic: bool,
    pub world: WorldHash,
}
/// Registry file: lines `profile_id|synthetic(0/1)|world_hash_hex`, # comments.
#[derive(Debug, Clone, Default)]
pub struct Registry(pub BTreeMap<u64, RegistryEntry>);
impl Registry {
    pub fn parse(text: &str) -> Result<Self, String> {
        // Wave93: total size and per-line length were unbounded;
        // a 100k-char comment line parsed as a valid registry.
        if text.len() > 16 * 1024 * 1024 {
            return Err("registry text cap 16MiB".into());
        }
        // Wave128: lines() strips \r, so CRLF registry bytes
        // verified as canonical.
        if text.contains('\r') {
            return Err("registry CR byte".into());
        }
        // Wave164: registry entries are LF-terminated lines; a
        // missing final newline is a non-canonical spelling.
        if !text.is_empty() && !text.ends_with('\n') {
            return Err("registry missing final newline".into());
        }
        // Wave60: canonical form only — padded fields, leading-zero
        // or signed ids and uppercase world hashes were accepted
        // malleations of the registry format; entry count bounded.
        fn canonical_u64(s: &str) -> Option<u64> {
            if s.is_empty()
                || !s.bytes().all(|b| b.is_ascii_digit())
                || (s.len() > 1 && s.starts_with('0'))
            {
                return None;
            }
            s.parse().ok()
        }
        let mut m = BTreeMap::new();
        for (n, line) in text.lines().enumerate() {
            if line.len() > 4096 {
                return Err(format!("registry line {} too long", n + 1));
            }
            if line.is_empty() {
                continue;
            }
            if line.starts_with('#') {
                // Wave164: canonical comments are "# " plus plain
                // text (no controls/invisibles, no padding).
                let body = line.strip_prefix('#').unwrap_or(line);
                if !body.starts_with(' ')
                    || body.trim() != body.trim_start()
                    || body.chars().any(|c| {
                        c.is_control()
                            || matches!(c,
                                '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                                | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
                                | '\u{200b}'..='\u{200f}' | '\u{2028}' | '\u{2029}'
                                | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
                                | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
                                | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
                                | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
                    })
                {
                    return Err(format!("registry line {} comment not canonical", n + 1));
                }
                continue;
            }
            if m.len() >= 100_000 {
                return Err("registry entry cap 100000".into());
            }
            let p: Vec<&str> = line.split('|').collect();
            if p.len() != 3 || p.iter().any(|f| f.trim() != *f) {
                return Err(format!("registry line {} malformed", n + 1));
            }
            let id = canonical_u64(p[0]).ok_or(format!("line {} id", n + 1))?;
            let synthetic = match p[1] {
                "0" => false,
                "1" => true,
                _ => return Err(format!("line {} synthetic", n + 1)),
            };
            if p[2].len() != 64
                || !p[2]
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(format!("line {} world", n + 1));
            }
            let world = WorldHash(unhex(p[2]).ok_or(format!("line {} world", n + 1))?);
            if m.insert(id, RegistryEntry { synthetic, world }).is_some() {
                return Err(format!("duplicate profile {id}"));
            }
        }
        Ok(Self(m))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub seq: u64,
    pub epoch: u64,
    pub profile: u64,
    pub evidence: EvidenceClass,
    pub state: EpistemicState,
    pub payload_hash: Digest32,
    pub prev_hash: Digest32,
    pub hash: Digest32,
}
impl Entry {
    pub fn canonical(&self) -> String {
        format!(
            "seq={}|epoch={}|profile={}|evidence={}|state={}|payload={}|prev={}",
            self.seq,
            self.epoch,
            self.profile,
            match self.evidence {
                EvidenceClass::FieldProbe => "field_probe",
                EvidenceClass::ExhibitAnchor => "exhibit_anchor",
            },
            self.state.as_str(),
            hex(&self.payload_hash),
            hex(&self.prev_hash)
        )
    }
    pub fn compute_hash(&self) -> Digest32 {
        sha256(self.canonical().as_bytes())
    }
    /// Redacted line: hashes/states only, no payload. This is the chain file format.
    pub fn to_line(&self) -> String {
        format!("{}|hash={}", self.canonical(), hex(&self.hash))
    }
    pub fn parse_line(line: &str) -> Result<Self, String> {
        // Wave93: a canonical line is ~230 chars; anything far
        // longer is not a chain line, and field-name echoes in
        // errors were unbounded.
        if line.len() > 1024 {
            return Err("chain line too long".into());
        }
        // Wave60: canonical lines only. The hash binds the canonical
        // serialization, so reordered fields, leading-zero/signed
        // numbers and uppercase hex all verified before — malleable
        // chain lines export never produces. Require the exact
        // to_line() shape: field order, canonical decimals,
        // lowercase hex64.
        fn canonical_u64(s: &str) -> Option<u64> {
            if s.is_empty()
                || !s.bytes().all(|b| b.is_ascii_digit())
                || (s.len() > 1 && s.starts_with('0'))
            {
                return None;
            }
            s.parse().ok()
        }
        fn lower_hex64(s: &str) -> Option<Digest32> {
            if s.len() != 64
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return None;
            }
            unhex(s)
        }
        let keys = [
            "seq", "epoch", "profile", "evidence", "state", "payload", "prev", "hash",
        ];
        let parts: Vec<&str> = line.split('|').collect();
        if parts.len() != keys.len() {
            return Err("field count".into());
        }
        let mut vals: Vec<&str> = Vec::with_capacity(keys.len());
        for (part, key) in parts.iter().zip(keys.iter()) {
            let (k, v) = part.split_once('=').ok_or("bad field")?;
            if k != *key {
                return Err(format!(
                    "non-canonical field order: want {key} got {}",
                    bounded_echo(k)
                ));
            }
            vals.push(v);
        }
        Ok(Entry {
            seq: canonical_u64(vals[0]).ok_or("seq")?,
            epoch: canonical_u64(vals[1]).ok_or("epoch")?,
            profile: canonical_u64(vals[2]).ok_or("profile")?,
            evidence: match vals[3] {
                "field_probe" => EvidenceClass::FieldProbe,
                "exhibit_anchor" => EvidenceClass::ExhibitAnchor,
                _ => return Err("evidence".into()),
            },
            state: match vals[4] {
                "proven" => EpistemicState::Proven,
                "established" => EpistemicState::Established,
                "authorized" => EpistemicState::Authorized,
                "claimed" => EpistemicState::Claimed,
                "disproven" => EpistemicState::Disproven,
                "unknown" => EpistemicState::Unknown,
                _ => return Err("state".into()),
            },
            payload_hash: lower_hex64(vals[5]).ok_or("payload")?,
            prev_hash: lower_hex64(vals[6]).ok_or("prev")?,
            hash: lower_hex64(vals[7]).ok_or("hash")?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Appended(Entry),
    Quarantined(String),
    Rejected(String),
}

pub struct Ingest {
    pub epoch: u64,
    pub profile: u64,
    pub evidence: EvidenceClass,
    pub state: EpistemicState,
    pub payload: Vec<u8>,
    /// Caller's claimed prev head; mismatch = fork -> quarantine, never append.
    pub claimed_prev: Digest32,
}

/// Single-writer choke. &mut ingest = serialized fan-in by construction.
pub struct ChokePoint {
    pub registry: Registry,
    pub chain: Vec<Entry>,
    pub quarantine: Vec<String>,
    /// Wave128: dedup index for `quarantine` (the Vec scan made
    /// fork-spam ingest quadratic in stored messages).
    quarantine_seen: std::collections::HashSet<String>,
    /// Repeat-fork message cache keyed by everything the
    /// message binds (profile, epoch, claimed prev, head), so
    /// fork spam does not rebuild the frame/hex message.
    quarantine_cache: std::collections::HashMap<(u64, u64, Digest32, Digest32), String>,
}
impl ChokePoint {
    pub fn new(registry: Registry) -> Self {
        Self {
            registry,
            chain: vec![],
            quarantine: vec![],
            quarantine_seen: std::collections::HashSet::new(),
            quarantine_cache: std::collections::HashMap::new(),
        }
    }
    pub fn head(&self) -> Digest32 {
        self.chain.last().map(|e| e.hash).unwrap_or([0; 32])
    }

    pub fn ingest(&mut self, req: Ingest) -> Outcome {
        // Wave60: payload was unbounded at the choke point.
        if req.payload.len() > 1_000_000 {
            return Outcome::Rejected(format!(
                "payload {} bytes exceeds cap 1000000",
                req.payload.len()
            ));
        }
        // Empty payload is a legitimate exhibit (wave60 pin).
        // Registry gate: unknown profile / world binding checked at witness;
        // here unknown profile rejects before any hash is appended.
        let reg = match self.registry.0.get(&req.profile) {
            Some(r) => *r,
            None => return Outcome::Rejected(format!("unknown profile {}", req.profile)),
        };
        let payload_hash = sha256(&req.payload);
        // Epistemic gates via ontology-core validate_binding.
        let binding = ReceiptBinding {
            epoch: EpochId(req.epoch),
            world_hash: reg.world,
            profile_id: ProfileId(req.profile),
            fingerprint_hash: FingerprintHash([0; 32]),
            evidence_class: req.evidence,
            epistemic_state: req.state,
            prev_hash: ReceiptHash(req.claimed_prev),
            payload_hash: ReceiptHash(payload_hash),
        };
        if let Err(e) = validate_binding(binding, reg.synthetic) {
            return Outcome::Rejected(e.to_string());
        }
        if let Some(last) = self.chain.last()
            && req.epoch < last.epoch
        {
            return Outcome::Rejected(format!("epoch rollback {} < {}", req.epoch, last.epoch));
        }
        // Wave128: exact replay of the last append (same claimed
        // prev and every bound field) is idempotent — a caller
        // retrying an append whose outcome it never saw learns
        // the entry instead of being quarantined as a fork.
        if req.claimed_prev != self.head()
            && let Some(last) = self.chain.last()
            && last.prev_hash == req.claimed_prev
            && last.epoch == req.epoch
            && last.profile == req.profile
            && last.evidence == req.evidence
            && last.state == req.state
            && last.payload_hash == payload_hash
        {
            return Outcome::Appended(last.clone());
        }
        // Fork gate: claimed prev must equal actual head.
        if req.claimed_prev != self.head() {
            let cache_key = (req.profile, req.epoch, req.claimed_prev, self.head());
            // Wave164: a cache hit must still be backed by stored
            // quarantine evidence (external clear desynced it).
            if self.quarantine_seen.len() != self.quarantine.len() {
                self.quarantine_seen = self.quarantine.iter().cloned().collect();
                self.quarantine_cache
                    .retain(|_, msg| self.quarantine_seen.contains(msg));
            }
            if let Some(msg) = self.quarantine_cache.get(&cache_key)
                && self.quarantine_seen.contains(msg)
            {
                return Outcome::Quarantined(msg.clone());
            }
            let frame = ForkQuarantineFrame {
                epoch: EpochId(req.epoch),
                world_hash: reg.world,
                local_head: ReceiptHash(self.head()),
                remote_head: ReceiptHash(req.claimed_prev),
                expected_prev: ReceiptHash(self.head()),
                observed_prev: ReceiptHash(req.claimed_prev),
                reason: QuarantineReason::PrevHashMismatch,
                release_requires_quorum: true,
            };
            let msg = format!(
                "fork profile={} epoch={} check={:?} local={} claimed={}",
                req.profile,
                req.epoch,
                check_fork(frame).unwrap_err(),
                hex(&self.head()),
                hex(&req.claimed_prev)
            );
            // Wave60: fork spam grew quarantine without bound.
            // The outcome still reports Quarantined; stored
            // messages are capped.
            // Wave93: identical fork spam filled the cap and
            // evicted distinct fork evidence; dedup stored msgs.
            // External mutation of the pub Vec desyncs the index;
            // rebuild when lengths disagree.
            if self.quarantine_seen.len() != self.quarantine.len() {
                self.quarantine_seen = self.quarantine.iter().cloned().collect();
            }
            if self.quarantine.len() < 1024 && self.quarantine_seen.insert(msg.clone()) {
                self.quarantine.push(msg.clone());
                self.quarantine_cache.insert(cache_key, msg.clone());
            }
            return Outcome::Quarantined(msg);
        }
        // Wave93: the chain grew past the witness line cap,
        // producing exports the witness itself refuses.
        if self.chain.len() >= 1_000_000 {
            return Outcome::Rejected("chain cap 1000000".into());
        }
        let mut e = Entry {
            seq: self.chain.len() as u64,
            epoch: req.epoch,
            profile: req.profile,
            evidence: req.evidence,
            state: req.state,
            payload_hash,
            prev_hash: self.head(),
            hash: [0; 32],
        };
        e.hash = e.compute_hash();
        self.chain.push(e.clone());
        Outcome::Appended(e)
    }
    pub fn export_redacted(&self) -> String {
        self.chain
            .iter()
            .map(|e| e.to_line())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// WITNESS: independent verifier. Shares no state with ChokePoint; takes
/// only exported redacted lines + registry text, recomputes every hash,
/// chain link, seq, and epistemic gate. Proves logging integrity and
/// gate compliance, NOT payload truth.
pub fn witness_verify(chain_text: &str, registry_text: &str) -> Result<u64, String> {
    let registry = Registry::parse(registry_text)?;
    let mut prev = [0u8; 32];
    let mut n: u64 = 0;
    let mut last_epoch: Option<u64> = None;
    // Wave60: blank lines are non-canonical (export never emits
    // them) and total input lines are bounded; a million blank
    // lines previously scanned into a vacuous Ok(0).
    if chain_text.len() > 256 * 1024 * 1024 {
        return Err("chain text cap 256MiB".into());
    }
    // Wave128: CRLF chain bytes are non-canonical.
    if chain_text.contains('\r') {
        return Err("chain CR byte".into());
    }
    // Wave164: a single trailing newline is the pinned file
    // framing (equivalence golden); leading/double framing is not.
    if chain_text.starts_with('\n') || chain_text.ends_with("\n\n") {
        return Err("chain framing newline".into());
    }
    if chain_text.lines().count() > 1_000_000 {
        return Err("chain line cap 1000000".into());
    }
    for line in chain_text.lines() {
        if line.trim().is_empty() {
            return Err("blank line in chain".into());
        }
        let e = Entry::parse_line(line)?;
        if e.seq != n {
            return Err(format!("seq gap at {n}: got {}", e.seq));
        }
        if last_epoch.is_some_and(|le| e.epoch < le) {
            return Err(format!("epoch rollback at seq {n}"));
        }
        last_epoch = Some(e.epoch);
        if e.prev_hash != prev {
            return Err(format!("prev link broken at seq {n}"));
        }
        if e.compute_hash() != e.hash {
            return Err(format!("hash mismatch seq {n} (tamper)"));
        }
        let reg = registry
            .0
            .get(&e.profile)
            .ok_or(format!("seq {n} profile not in registry"))?;
        let binding = ReceiptBinding {
            epoch: EpochId(e.epoch),
            world_hash: reg.world,
            profile_id: ProfileId(e.profile),
            fingerprint_hash: FingerprintHash([0; 32]),
            evidence_class: e.evidence,
            epistemic_state: e.state,
            prev_hash: ReceiptHash(e.prev_hash),
            payload_hash: ReceiptHash(e.payload_hash),
        };
        validate_binding(binding, reg.synthetic)
            .map_err(|err| format!("seq {n} gate violation in chain: {err}"))?;
        prev = e.hash;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn world() -> String {
        hex(&sha256(b"world-v1"))
    }
    fn reg_text() -> String {
        format!("# registry\n1|0|{}\n2|1|{}\n", world(), world())
    }
    fn choke() -> ChokePoint {
        ChokePoint::new(Registry::parse(&reg_text()).unwrap())
    }
    fn req(
        c: &ChokePoint,
        profile: u64,
        ev: EvidenceClass,
        st: EpistemicState,
        payload: &str,
    ) -> Ingest {
        Ingest {
            epoch: 1,
            profile,
            evidence: ev,
            state: st,
            payload: payload.as_bytes().to_vec(),
            claimed_prev: c.head(),
        }
    }
    #[test]
    fn sha256_vectors() {
        assert_eq!(
            hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
    #[test]
    fn end_to_end_witness() {
        let mut c = choke();
        assert!(matches!(
            c.ingest(req(
                &c,
                1,
                EvidenceClass::ExhibitAnchor,
                EpistemicState::Established,
                "exhibit A"
            )),
            Outcome::Appended(_)
        ));
        assert!(matches!(
            c.ingest(req(
                &c,
                2,
                EvidenceClass::FieldProbe,
                EpistemicState::Claimed,
                "probe"
            )),
            Outcome::Appended(_)
        ));
        let exported = c.export_redacted();
        assert!(!exported.contains("exhibit A"), "redacted: no payload text");
        assert_eq!(witness_verify(&exported, &reg_text()).unwrap(), 2);
    }
    #[test]
    fn tamper_detected() {
        let mut c = choke();
        c.ingest(req(
            &c,
            1,
            EvidenceClass::ExhibitAnchor,
            EpistemicState::Established,
            "A",
        ));
        c.ingest(req(
            &c,
            1,
            EvidenceClass::ExhibitAnchor,
            EpistemicState::Established,
            "B",
        ));
        let exported = c.export_redacted();
        // Flip state established->proven on seq0 without rehashing.
        let tampered = exported.replacen("state=established", "state=proven", 1);
        assert!(
            witness_verify(&tampered, &reg_text())
                .unwrap_err()
                .contains("tamper")
        );
        // Drop seq0: seq gap / prev break.
        let dropped = exported.lines().nth(1).unwrap().to_string();
        assert!(witness_verify(&dropped, &reg_text()).is_err());
        // Registry swap: profile 1 becomes synthetic+authorized chain fails gate recheck.
        let mut c2 = choke();
        c2.ingest(req(
            &c2,
            1,
            EvidenceClass::ExhibitAnchor,
            EpistemicState::Authorized,
            "auth",
        ));
        let bad_reg = format!("1|1|{}\n", world());
        assert!(witness_verify(&c2.export_redacted(), &bad_reg).is_err());
    }
    #[test]
    fn fork_quarantined_not_appended() {
        let mut c = choke();
        c.ingest(req(
            &c,
            1,
            EvidenceClass::ExhibitAnchor,
            EpistemicState::Established,
            "A",
        ));
        let mut stale = req(
            &c,
            1,
            EvidenceClass::ExhibitAnchor,
            EpistemicState::Established,
            "fork",
        );
        stale.claimed_prev = [0; 32]; // stale head
        assert!(matches!(c.ingest(stale), Outcome::Quarantined(_)));
        assert_eq!(c.chain.len(), 1);
        assert_eq!(c.quarantine.len(), 1);
        assert_eq!(
            witness_verify(&c.export_redacted(), &reg_text()).unwrap(),
            1
        );
    }
    #[test]
    fn fieldprobe_and_synthetic_rejected() {
        let mut c = choke();
        assert!(matches!(
            c.ingest(req(
                &c,
                1,
                EvidenceClass::FieldProbe,
                EpistemicState::Established,
                "x"
            )),
            Outcome::Rejected(_)
        ));
        assert!(matches!(
            c.ingest(req(
                &c,
                1,
                EvidenceClass::FieldProbe,
                EpistemicState::Proven,
                "x"
            )),
            Outcome::Rejected(_)
        ));
        assert!(matches!(
            c.ingest(req(
                &c,
                2,
                EvidenceClass::ExhibitAnchor,
                EpistemicState::Authorized,
                "x"
            )),
            Outcome::Rejected(_)
        ));
        assert!(matches!(
            c.ingest(req(
                &c,
                99,
                EvidenceClass::ExhibitAnchor,
                EpistemicState::Claimed,
                "x"
            )),
            Outcome::Rejected(_)
        ));
        assert_eq!(c.chain.len(), 0, "rejects never append");
        // FieldProbe Claimed and synthetic Claimed are fine.
        assert!(matches!(
            c.ingest(req(
                &c,
                2,
                EvidenceClass::FieldProbe,
                EpistemicState::Claimed,
                "x"
            )),
            Outcome::Appended(_)
        ));
    }
    #[test]
    fn serialized_fanin_deterministic() {
        // Same submission order twice -> identical chain hash (fan-in serialized).
        let run = || {
            let mut c = choke();
            for i in 0..50 {
                c.ingest(req(
                    &c,
                    1,
                    EvidenceClass::ExhibitAnchor,
                    EpistemicState::Claimed,
                    &format!("p{i}"),
                ));
            }
            hex(&c.head())
        };
        assert_eq!(run(), run());
    }
}

/// Atomic ledger persistence: temp file in same dir + fsync + rename + dir fsync.
/// Never cwd-relative implicit: caller passes explicit path. Fixes cwd-write leak.
pub fn atomic_write(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "path needs parent dir")
        })?;
    // Wave128: rename silently replaced a symlinked destination
    // (copying the target's permissions); refuse it like the
    // truth store refuses symlinked store files.
    if let Ok(md) = std::fs::symlink_metadata(path) {
        if md.file_type().is_symlink() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "atomic_write destination is a symlink",
            ));
        }
        // Wave164: rename silently replaced FIFOs/directories and
        // other non-regular destinations.
        if !md.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "atomic_write destination is not a regular file",
            ));
        }
    }
    if path.file_name().is_none() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "atomic_write destination has no file name",
        ));
    }
    if !dir.exists() {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(dir)?;
    }
    // Wave60: the tmp name was predictable (.{file}.tmp-{pid}) and
    // File::create followed a pre-planted symlink at that name,
    // writing through to its target before rename replaced the
    // destination with the symlink. Use a unique name opened
    // O_EXCL (create_new) so a planted entry is never followed,
    // and preserve the existing file's permissions across rename.
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut tmp = None;
    let mut file = None;
    for _ in 0..64 {
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let candidate = dir.join(format!(
            ".{}.tmp-{}-{}",
            path.file_name().unwrap_or_default().to_string_lossy(),
            std::process::id(),
            n
        ));
        // Wave93: new ledger files were created world-readable;
        // existing-file permissions are still preserved below.
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&candidate) {
            Ok(f) => {
                tmp = Some(candidate);
                file = Some(f);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    let tmp = tmp.ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::AlreadyExists, "no free tmp name")
    })?;
    let mut f = file.expect("tmp file opened with tmp path");
    let result = (|| -> std::io::Result<()> {
        #[cfg(unix)]
        if let Ok(md) = std::fs::metadata(path) {
            std::fs::set_permissions(&tmp, md.permissions())?;
        }
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)?;
        #[cfg(unix)]
        {
            std::fs::File::open(dir)?.sync_all()?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}
#[cfg(test)]
mod atomic_tests {
    #[test]
    fn atomic_write_roundtrip_no_tmp_left() {
        let dir = std::env::temp_dir().join(format!("cc-atomic-{}", std::process::id()));
        let p = dir.join("chain.txt");
        super::atomic_write(&p, b"a\n").unwrap();
        super::atomic_write(&p, b"b\n").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "b\n");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Pinned witness: truncation/extension detectable only against an
/// independently pinned length (and optionally head). Unpinned
/// witness_verify proves prefix integrity only.
pub fn witness_verify_pinned(
    chain_text: &str,
    registry_text: &str,
    expected_len: u64,
    expected_head: Option<Digest32>,
) -> Result<u64, String> {
    let n = witness_verify(chain_text, registry_text)?;
    if n != expected_len {
        return Err(format!("length pin: got {n} want {expected_len}"));
    }
    if let Some(h) = expected_head {
        let last = chain_text
            .lines()
            .next_back()
            .ok_or("empty chain with head pin")?;
        if Entry::parse_line(last)?.hash != h {
            return Err("head pin mismatch".into());
        }
    }
    Ok(n)
}
#[cfg(test)]
mod lane1_regressions {
    use super::*;
    #[test]
    fn parse_rejects_dup_unknown_and_unhex_nonascii() {
        let line = "seq=0|seq=0|epoch=1|profile=1|evidence=exhibit_anchor|state=claimed|payload=00|prev=00|hash=00";
        assert!(Entry::parse_line(line).is_err());
        assert!(Entry::parse_line("seq=0|epoch=1|profile=1|evidence=exhibit_anchor|state=claimed|payload=00|prev=00|hash=00|evil=1").is_err());
        assert_eq!(unhex(&"é".repeat(32)), None); // 64 bytes, non-ASCII: no panic
    }
}
