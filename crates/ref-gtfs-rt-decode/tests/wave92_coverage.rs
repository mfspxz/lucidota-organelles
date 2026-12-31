use organelle_host::{CallContext, Host, Organelle};
use ref_gtfs_rt_decode::{decode_alerts, decode_trips, decode_vehicles, organelle, DecodeError};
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
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    let o: Arc<dyn Organelle> = organelle();
    o.handle(&CallContext::new("t", vec![]), &*h, op, input)
}

#[test]
fn valid_parity_preserved() {
    assert_eq!(decode_vehicles(&[]).unwrap().vehicles.len(), 0);
    // Clamped length-delimited parity behaviour stays.
    assert_eq!(
        decode_vehicles(&[0x12, 100, 0x00, 0x00])
            .unwrap()
            .vehicles
            .len(),
        0
    );
    let feed = bytes_field(2, &bytes_field(4, &[]));
    assert_eq!(decode_vehicles(&feed).unwrap().vehicles.len(), 1);
    assert!(decode_trips(&[]).unwrap().trips.is_empty());
    assert!(decode_alerts(&[]).unwrap().alerts.is_empty());
}

#[test]
fn echoes_and_error_display_bounded() {
    let long = format!("{}\u{202e}\n", "x".repeat(5000));
    let e = call(&long, json!({"bytes_hex": ""})).unwrap_err();
    assert!(e.message.len() <= 160 && !e.message.contains('\u{202e}'));
    let e = call("decode_vehicles", json!({"bytes_hex": "", long.clone(): 1})).unwrap_err();
    assert!(e.message.len() <= 160 && !e.message.contains('\u{202e}'));
    // Pub-field DecodeError could be minted unbounded and Display echoed it.
    let d = DecodeError(format!("{}\u{202e}\n", "y".repeat(5000))).to_string();
    assert!(d.len() <= 200 && !d.contains('\u{202e}'), "{}", d.len());
}

#[test]
fn direct_decode_payload_capped() {
    // Organelle capped hex at 8MiB; direct decode_* had no cap at all.
    let payload = vec![0u8; 8 * 1024 * 1024 + 1];
    let buf = bytes_field(100, &payload);
    let e = decode_vehicles(&buf).unwrap_err();
    assert!(e.0.contains("cap"), "{}", e.0);
    assert!(decode_trips(&buf).is_err());
    assert!(decode_alerts(&buf).is_err());
}

#[test]
fn alert_routes_and_periods_capped() {
    // One alert could carry unbounded routes/periods (output amplification).
    let mut alert = Vec::new();
    for _ in 0..10_001 {
        alert.extend(bytes_field(5, &bytes_field(2, b"R1")));
    }
    let feed = bytes_field(2, &bytes_field(5, &alert));
    assert!(decode_alerts(&feed).is_err(), "routes cap");
    let mut alert = Vec::new();
    for _ in 0..10_001 {
        alert.extend(bytes_field(1, &varint_field(1, 1_700_000_000)));
    }
    let feed = bytes_field(2, &bytes_field(5, &alert));
    assert!(decode_alerts(&feed).is_err(), "periods cap");
    // At a sane count it still decodes.
    let mut alert = Vec::new();
    for _ in 0..100 {
        alert.extend(bytes_field(5, &bytes_field(2, b"R1")));
    }
    let feed = bytes_field(2, &bytes_field(5, &alert));
    assert_eq!(decode_alerts(&feed).unwrap().alerts[0].routes.len(), 100);
}

#[test]
fn entity_cap_before_submessage_parse() {
    // Cap was checked after parsing every entity submessage, so a
    // malformed tail masked the cap and all the work was done anyway.
    let mut buf = Vec::new();
    for _ in 0..100_001 {
        buf.extend(bytes_field(2, &[0x0b])); // unsupported wire type inside
    }
    let e = decode_vehicles(&buf).unwrap_err();
    assert!(e.0.contains("too many entities"), "{}", e.0);
    // Duplicate submessage occurrences were all parsed without bound.
    let mut ent = Vec::new();
    for _ in 0..10_001 {
        ent.extend(bytes_field(4, &[]));
    }
    let feed = bytes_field(2, &ent);
    assert!(decode_vehicles(&feed).is_err(), "occurrence cap");
}

#[test]
fn deleted_entities_and_differential_feeds_not_live() {
    // is_deleted=true entities were emitted as live vehicles/trips.
    let mut ent = bytes_field(1, b"e1");
    ent.extend(varint_field(2, 1)); // is_deleted
    ent.extend(bytes_field(4, &[])); // vehicle position
    let feed = bytes_field(2, &ent);
    assert_eq!(decode_vehicles(&feed).unwrap().vehicles.len(), 0);
    let mut ent = varint_field(2, 1);
    ent.extend(bytes_field(3, &[])); // trip update
    let feed = bytes_field(2, &ent);
    assert_eq!(decode_trips(&feed).unwrap().trips.len(), 0);
    // A DIFFERENTIAL feed was decoded as a full snapshot.
    let mut header = bytes_field(1, b"2.0");
    header.extend(varint_field(2, 1)); // incrementality = DIFFERENTIAL
    header.extend(varint_field(3, 1_700_000_000));
    let mut feed = bytes_field(1, &header);
    feed.extend(bytes_field(2, &bytes_field(4, &[])));
    let e = decode_vehicles(&feed).unwrap_err();
    assert!(e.0.contains("differential"), "{}", e.0);
    // FULL_DATASET (0) still decodes.
    let mut header = bytes_field(1, b"2.0");
    header.extend(varint_field(2, 0));
    let mut feed = bytes_field(1, &header);
    feed.extend(bytes_field(2, &bytes_field(4, &[])));
    assert_eq!(decode_vehicles(&feed).unwrap().vehicles.len(), 1);
}
