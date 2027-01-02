// Wave164: luci2ota-core 28 -> 34. Composition: 1 guard + 5 defect.
use ed25519_dalek::{Signer, SigningKey};
use luci2ota_core::evidence::EvidenceHeader;
use luci2ota_core::{
    to_canonical_bytes, ContentDigest, DeviceId, Direction, EvidenceBox, EvidenceId, HlcTimestamp,
    KeyRegistry, LifecycleEvent, LifecycleState, MediaKind, OriginMeta, PrincipalKind, SpeakerId,
    TernaryVerdict,
};
use serde_json::json;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn header(seq: u64) -> EvidenceHeader {
    EvidenceHeader {
        schema_version: 1,
        id: EvidenceId::new(DeviceId::new("dev-1"), seq),
        hlc: HlcTimestamp {
            wall_ms: 10,
            logical: 0,
        },
        direction: Direction::Inbound,
        media_kind: MediaKind::Text,
        origin: OriginMeta {
            speaker_id: SpeakerId::new("speaker-1"),
            source_ip: "offline".into(),
            channel: "chat-ui".into(),
        },
        claimed_principal: PrincipalKind::Operator,
        payload_digest: ContentDigest::hash_bytes(b"payload"),
        payload_bytes: 7,
        prev_box_digest: if seq > 1 {
            Some(ContentDigest::hash_bytes(b"prev"))
        } else {
            None
        },
        parent_ids: vec![],
        filename: None,
    }
}

#[test]
fn guard_valid_semantics_preserved() {
    assert_eq!(
        to_canonical_bytes(&json!({"b": 1, "a": {"y": [1, 2], "x": true}})).unwrap(),
        br#"{"a":{"x":true,"y":[1,2]},"b":1}"#.to_vec()
    );
    // Integer 1 and float 1.0 remain distinct canonical content.
    assert_ne!(
        to_canonical_bytes(&json!(1)).unwrap(),
        to_canonical_bytes(&json!(1.0)).unwrap()
    );
    let prev = HlcTimestamp {
        wall_ms: 10,
        logical: 2,
    };
    assert_eq!(HlcTimestamp::tick(prev, 10).logical, 3);
    assert_eq!(HlcTimestamp::tick(prev, 11).logical, 0);
    assert_eq!(
        TernaryVerdict::Unknown.and(TernaryVerdict::Proven),
        TernaryVerdict::Unknown
    );
    let digest = ContentDigest::hash_bytes(b"x");
    assert_eq!(ContentDigest::from_hex(&digest.to_hex()).unwrap(), digest);
    assert_eq!(MediaKind::sniff(b"%PDF-1.7", None), MediaKind::Pdf);
    let mut registry = KeyRegistry::new();
    registry
        .register(
            DeviceId::new("dev-1"),
            key(1).verifying_key(),
            PrincipalKind::Operator,
        )
        .unwrap();
    let sealed = EvidenceBox::seal(header(1), Some(&key(1))).unwrap();
    assert_eq!(
        sealed.verify(&registry, Some(b"payload")).unwrap(),
        PrincipalKind::Operator
    );
    assert!(matches!(
        LifecycleState::Unassigned
            .transition(LifecycleEvent::AssignWorkflow {
                workflow_id: "wf".into(),
                execution_id: "exec-1".into(),
            })
            .unwrap(),
        LifecycleState::InFlight { .. }
    ));
}

#[test]
fn extended_invisible_identities_rejected() {
    // Blank/padded/invisible device identities could be pinned, and
    // padded/invisible workflow identities entered the lifecycle:
    // lookalike identities are distinct keys in every registry/map.
    for bad in ["", " dev-1", "dev-1 ", "dev-1\u{e0100}", "dev\u{202e}1"] {
        let mut registry = KeyRegistry::new();
        assert!(
            registry
                .register(
                    DeviceId::new(bad),
                    key(1).verifying_key(),
                    PrincipalKind::Operator,
                )
                .is_err(),
            "device_id {bad:?} pinned"
        );
        assert!(
            LifecycleState::Unassigned
                .transition(LifecycleEvent::AssignWorkflow {
                    workflow_id: if bad.is_empty() {
                        "wf".into()
                    } else {
                        bad.into()
                    },
                    execution_id: if bad.is_empty() {
                        bad.into()
                    } else {
                        "exec-1".into()
                    },
                })
                .is_err(),
            "workflow/execution id {bad:?} accepted"
        );
    }
}

#[test]
fn canonical_negative_zero_and_deep_nesting() {
    // -0.0 and 0.0 forked canonical bytes (and therefore digests /
    // signatures) for the same numeric value.
    assert_eq!(
        to_canonical_bytes(&json!(-0.0)).unwrap(),
        to_canonical_bytes(&json!(0.0)).unwrap()
    );
    assert_eq!(
        to_canonical_bytes(&json!({"v": -0.0})).unwrap(),
        br#"{"v":0.0}"#.to_vec()
    );
    // Deeply nested values recursed in the canonical writer.
    let mut value = json!(1);
    for _ in 0..500 {
        value = json!([value]);
    }
    let bytes = to_canonical_bytes(&value).unwrap();
    assert_eq!(bytes.len(), 1_001);
    // serde_json::Value drop is itself recursive; leak the fixture
    // rather than testing the dependency's destructor.
    std::mem::forget(value);
}

#[test]
fn hlc_logical_overflow_still_advances() {
    // saturating_add pinned the clock at (wall, u32::MAX): repeated
    // ticks returned the identical timestamp, breaking monotonicity.
    let prev = HlcTimestamp {
        wall_ms: 10,
        logical: u32::MAX,
    };
    let ticked = HlcTimestamp::tick(prev, 5);
    assert!(ticked > prev, "tick did not advance: {ticked:?}");
    let observed = HlcTimestamp::observe(prev, prev, 5);
    assert!(observed > prev, "observe did not advance: {observed:?}");
    assert!(HlcTimestamp::tick(ticked, 5) > ticked);
}

#[test]
fn digest_and_signature_hex_must_be_canonical_lowercase() {
    // Uppercase hex is a malleated spelling of the same digest /
    // signature; every other estate surface refuses it.
    let digest = ContentDigest::hash_bytes(b"x");
    assert!(ContentDigest::from_hex(&digest.to_hex().to_uppercase()).is_err());
    let mut registry = KeyRegistry::new();
    registry
        .register(
            DeviceId::new("dev-1"),
            key(1).verifying_key(),
            PrincipalKind::Operator,
        )
        .unwrap();
    let sig = hex::encode(key(1).sign(b"msg").to_bytes());
    assert!(registry
        .verify_device(&DeviceId::new("dev-1"), b"msg", Some(&sig))
        .is_ok());
    assert!(registry
        .verify_device(&DeviceId::new("dev-1"), b"msg", Some(&sig.to_uppercase()),)
        .is_err());
}

#[test]
fn evidence_header_shape_validated_at_seal() {
    // Seal/verify bound whatever header shape arrived: seq 0, a
    // genesis box claiming a predecessor, a later box with none,
    // duplicate parents, unknown schema, path/control filenames and
    // blank origin identities all sealed and verified.
    let mut cases: Vec<EvidenceHeader> = vec![];
    cases.push(header(0));
    let mut h = header(1);
    h.prev_box_digest = Some(ContentDigest::hash_bytes(b"prev"));
    cases.push(h);
    let mut h = header(2);
    h.prev_box_digest = None;
    cases.push(h);
    let mut h = header(1);
    let parent = EvidenceId::new(DeviceId::new("dev-1"), 1);
    h.parent_ids = vec![parent.clone(), parent];
    cases.push(h);
    let mut h = header(1);
    h.schema_version = 0;
    cases.push(h);
    let mut h = header(1);
    h.schema_version = 999;
    cases.push(h);
    for name in ["../secret", "a/b.txt", "a\\b.txt", "a\u{e0100}.txt", ""] {
        let mut h = header(1);
        h.filename = Some(name.into());
        cases.push(h);
    }
    let mut h = header(1);
    h.origin.speaker_id = SpeakerId::new(" speaker-1");
    cases.push(h);
    let mut h = header(1);
    h.origin.channel = "chat\u{e0100}".into();
    cases.push(h);
    for (i, h) in cases.into_iter().enumerate() {
        assert!(
            EvidenceBox::seal(h, Some(&key(1))).is_err(),
            "invalid header case {i} sealed"
        );
    }
}
