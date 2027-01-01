use organelle_host::{CallContext, Host, Organelle};
use organelle_manifest::MutationClass;
use ref_gtfs_rt_decode::{decode_vehicles, js_number, organelle, DecodeError};
use serde_json::{json, Value};
use std::sync::Arc;

fn varint(mut n: u64) -> Vec<u8> {
    let mut out = vec![];
    loop {
        let b = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            out.push(b);
            return out;
        }
        out.push(b | 0x80);
    }
}
fn bytes_field(field: u64, payload: &[u8]) -> Vec<u8> {
    let mut out = varint((field << 3) | 2);
    out.extend(varint(payload.len() as u64));
    out.extend_from_slice(payload);
    out
}
fn varint_field(field: u64, v: u64) -> Vec<u8> {
    let mut out = varint(field << 3);
    out.extend(varint(v));
    out
}
fn fixed32_field(field: u64, v: f32) -> Vec<u8> {
    let mut out = varint((field << 3) | 5);
    out.extend(v.to_le_bytes());
    out
}
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    let o: Arc<dyn Organelle> = organelle();
    o.handle(&CallContext::new("t", vec![]), &*h, op, input)
}

#[test]
fn valid_vehicle_fields_preserved() {
    let mut trip = bytes_field(1, b"t1");
    trip.extend(bytes_field(5, b"r1"));
    trip.extend(varint_field(6, 9_007_199_254_740_993));
    let mut pos = fixed32_field(1, 49.25);
    pos.extend(fixed32_field(2, -123.125));
    let mut veh = bytes_field(1, b"v1");
    veh.extend(bytes_field(2, b" "));
    let mut vp = bytes_field(1, &trip);
    vp.extend(bytes_field(2, &pos));
    vp.extend(bytes_field(7, b""));
    vp.extend(bytes_field(8, &veh));
    let mut ent = bytes_field(1, b"e1");
    ent.extend(bytes_field(4, &vp));
    let feed = decode_vehicles(&bytes_field(2, &ent)).unwrap();
    let v = &feed.vehicles[0];
    assert_eq!(v.label.as_deref(), Some(" "));
    assert_eq!(v.stop_id.as_deref(), Some(""));
    assert_eq!(v.direction_id, Some(9_007_199_254_740_992.0));
    assert_eq!(v.lat, Some(49.25));
}

#[test]
fn parity_guard_uppercase_hex_noncanonical_varint_first_header() {
    // Uppercase hex is schema-valid and decodes.
    assert!(call("decode_vehicles", json!({"bytes_hex": "1200"})).is_ok());
    // Non-canonical varint incrementality=0 and duplicate header:
    // JS parity takes the first header.
    let mut header = bytes_field(1, b"2.0");
    header.extend([0x10, 0x80, 0x00]); // field 2 varint, overlong 0
    header.extend(varint_field(3, 111));
    let mut header2 = bytes_field(1, b"2.0");
    header2.extend(varint_field(3, 222));
    let mut feed = bytes_field(1, &header);
    feed.extend(bytes_field(1, &header2));
    assert_eq!(decode_vehicles(&feed).unwrap().feed_ts, Some(111.0));
    assert_eq!(js_number(-0.0), "0");
}

#[test]
fn manifest_contracts_read_only() {
    let o: Arc<dyn Organelle> = organelle();
    let m = o.manifest();
    assert_eq!(m.contracts.len(), 3);
    for c in &m.contracts {
        assert_eq!(
            c.mutation_class,
            Some(MutationClass::ReadOnly),
            "op {} inherited authority instead of declaring read_only",
            c.op
        );
    }
}

#[test]
fn missing_vs_mistyped_bytes_hex_distinct() {
    let missing = call("decode_vehicles", json!({})).unwrap_err();
    let mistyped = call("decode_vehicles", json!({"bytes_hex": 42})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("mistyped"),
        "{}",
        mistyped.message
    );
    assert_ne!(missing.message, mistyped.message);
    let odd = call("decode_vehicles", json!({"bytes_hex": "abc"})).unwrap_err();
    let bad = call("decode_vehicles", json!({"bytes_hex": "zz"})).unwrap_err();
    assert_ne!(odd.message, bad.message);
}

#[test]
fn mistyped_incrementality_and_is_deleted_rejected() {
    // DIFFERENTIAL encoded as fixed32 evaded the varint-only check and
    // decoded as a full snapshot.
    let mut header = bytes_field(1, b"2.0");
    header.extend(fixed32_field(2, 1.0));
    header.extend(varint_field(3, 1_700_000_000));
    let e = decode_vehicles(&bytes_field(1, &header)).unwrap_err();
    assert!(e.0.contains("incrementality"), "{}", e.0);
    // is_deleted as length-delimited evaded deletion and emitted live.
    let mut ent = bytes_field(2, b"x");
    ent.extend(bytes_field(4, &[]));
    let e = decode_vehicles(&bytes_field(2, &ent)).unwrap_err();
    assert!(e.0.contains("is_deleted"), "{}", e.0);
}

#[test]
fn extended_invisible_echoes_sanitized_and_field_entries_capped() {
    let bad = "x\u{fe0f}\u{e0041}\u{3164}\u{2800}\u{34f}\u{115f}";
    let e = call(bad, json!({"bytes_hex": ""})).unwrap_err();
    for c in [
        '\u{fe0f}',
        '\u{e0041}',
        '\u{3164}',
        '\u{2800}',
        '\u{34f}',
        '\u{115f}',
    ] {
        assert!(!e.message.contains(c), "echo leaked {c:?}");
    }
    let d = DecodeError(bad.to_string()).to_string();
    assert!(!d.contains('\u{fe0f}') && !d.contains('\u{3164}'));
    // A payload of tiny varint fields amplified into unbounded
    // HashMap entries (4M entries from an 8MiB payload).
    let mut buf = Vec::with_capacity(3_000_003);
    for _ in 0..1_000_001 {
        buf.extend([0xa0, 0x06, 0x00]); // field 100 varint 0
    }
    let e = decode_vehicles(&buf).unwrap_err();
    assert!(e.0.contains("cap"), "{}", e.0);
}
