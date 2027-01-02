use organelle_host::{CallContext, Host, Organelle};
use ref_gtfs_rt_decode::{decode_alerts, decode_vehicles, organelle, DecodeError};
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
fn vehicle_feed(lat: f32, lon: f32) -> Vec<u8> {
    let mut pos = fixed32_field(1, lat);
    pos.extend(fixed32_field(2, lon));
    let vp = bytes_field(2, &pos);
    let mut ent = bytes_field(1, b"e1");
    ent.extend(bytes_field(4, &vp));
    bytes_field(2, &ent)
}

#[test]
fn valid_vehicle_and_empty_feed_preserved_wave162() {
    let feed = decode_vehicles(&vehicle_feed(49.25, -123.125)).unwrap();
    assert_eq!(feed.vehicles[0].lat, Some(49.25));
    assert!(call("decode_vehicles", json!({"bytes_hex": ""})).is_ok());
}

#[test]
fn extended_invisible_echoes_masked() {
    // U+E0100 survived bounded() in op/field/error echoes.
    let e = call("decode\u{e0100}", json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "op echo unmasked: {}",
        e.message
    );
    let e = call(
        "decode_vehicles",
        json!({"bytes_hex": "", "extra\u{e0100}": 1}),
    )
    .unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field echo unmasked: {}",
        e.message
    );
    let d = DecodeError("bad\u{e0100}feed".to_string()).to_string();
    assert!(!d.contains('\u{e0100}'), "DecodeError unmasked: {d}");
}

#[test]
fn missing_null_mistyped_shape_named() {
    let missing = call("decode_vehicles", json!({})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    for (input, shape) in [
        (json!({"bytes_hex": null}), "null"),
        (json!({"bytes_hex": 42}), "number"),
        (json!({"bytes_hex": []}), "array"),
        (json!({"bytes_hex": true}), "boolean"),
    ] {
        let e = call("decode_vehicles", input.clone()).unwrap_err();
        assert!(
            e.message.contains(shape),
            "{input} shape {shape} not named: {}",
            e.message
        );
    }
}

#[test]
fn non_object_and_unknown_field_shape_named() {
    for (input, shape) in [
        (json!([]), "array"),
        (json!("x"), "string"),
        (json!(42), "number"),
    ] {
        let e = call("decode_vehicles", input.clone()).unwrap_err();
        assert!(
            e.message.contains(shape),
            "{input} shape not named: {}",
            e.message
        );
    }
    let e = call("decode_vehicles", json!({"bytes_hex": "", "extra": 42})).unwrap_err();
    assert!(
        e.message.contains("unknown field") && e.message.contains("number"),
        "unknown field shape not named: {}",
        e.message
    );
}

#[test]
fn invalid_field_numbers_rejected() {
    // Field numbers above 2^29-1 are invalid wire identities and
    // decoded silently. (Field 0 zero-padding is JS parity.)
    assert!(decode_vehicles(&[0x12, 100, 0x00, 0x00]).is_ok());
    assert!(
        decode_vehicles(&varint_field(536_870_912, 1)).is_err(),
        "oversize field number accepted"
    );
    // A valid unknown field still decodes (forward compatibility).
    assert!(decode_vehicles(&varint_field(100, 1)).is_ok());
}

#[test]
fn invalid_position_and_alert_period_rejected() {
    // Out-of-range / non-finite coordinates and inverted alert
    // periods emitted as live records.
    for (lat, lon) in [
        (999.0, 0.0),
        (0.0, -999.0),
        (f32::NAN, 0.0),
        (0.0, f32::INFINITY),
    ] {
        assert!(
            decode_vehicles(&vehicle_feed(lat, lon)).is_err(),
            "position {lat},{lon} accepted"
        );
    }
    let mut period = varint_field(1, 200);
    period.extend(varint_field(2, 100));
    let al = bytes_field(1, &period);
    let mut ent = bytes_field(1, b"a1");
    ent.extend(bytes_field(5, &al));
    assert!(
        decode_alerts(&bytes_field(2, &ent)).is_err(),
        "inverted alert period accepted"
    );
    // Manifest declares the strict handling.
    let h = Host::new();
    let o: Arc<dyn Organelle> = organelle();
    let _ = &*h;
    let m = serde_json::to_value(o.manifest()).unwrap();
    let desc = m["description"].as_str().unwrap_or("");
    assert!(
        desc.contains("strict invisible/missing-null-mistyped"),
        "manifest lacks strict declaration: {desc}"
    );
}
