use luci2ota_forge::command::{dispatch_line, run_op};
use luci2ota_forge::{forge_manifest, forge_organelle, generate_fleet_bundle, preset_just_works};
use organelle_host::{CallContext, Host, Organelle};
use serde_json::{json, Value};
use std::sync::Arc;

fn hw() -> Value {
    json!({"name":"n1","kind":"linux_laptop","ram_mb":4096,"disk_gb":128,"has_gpu":false,"always_online":true,"trusted_host":true})
}

#[test]
fn valid_semantics_preserved() {
    let preset = run_op("preset", &json!({})).unwrap();
    assert_eq!(preset["fleet_name"], json!("just-works"));
    let rec = run_op("recommend", &json!({"hardware": hw()})).unwrap();
    assert_eq!(rec["profile_kind"], json!("linux-node"));
    let summary = run_op("bundle", &json!({})).unwrap();
    assert!(summary["files"].as_array().is_some_and(|f| !f.is_empty()));
    let full = run_op("bundle", &json!({"full": true})).unwrap();
    assert!(full["files"].is_object());
    assert!(generate_fleet_bundle(&preset_just_works()).is_ok());
}

#[test]
fn unknown_fields_rejected_and_schemas_closed() {
    assert!(run_op("preset", &json!({"evil": 1})).is_err());
    assert!(run_op("recommend", &json!({"hardware": hw(), "evil": 1})).is_err());
    let mut bad_hw = hw();
    bad_hw["gpu_count"] = json!(2);
    assert!(run_op("recommend", &json!({"hardware": bad_hw})).is_err());
    assert!(run_op("bundle", &json!({"evil": 1})).is_err());
    // Unknown fields inside a submitted fleet / node spec.
    let fleet = serde_json::to_value(preset_just_works()).unwrap();
    let mut bad_fleet = fleet.clone();
    bad_fleet["region"] = json!("eu");
    assert!(run_op("bundle", &json!({"fleet": bad_fleet})).is_err());
    let mut bad_node = fleet.clone();
    bad_node["nodes"][0]["priority"] = json!(9);
    assert!(run_op("bundle", &json!({"fleet": bad_node})).is_err());
    let mut bad_node_hw = fleet;
    bad_node_hw["nodes"][0]["hardware"]["gpu_count"] = json!(2);
    assert!(run_op("bundle", &json!({"fleet": bad_node_hw})).is_err());
    // dispatch_line envelope is closed too.
    let o = dispatch_line(r#"{"op":"preset","input":{},"evil":1}"#);
    assert_eq!(o["ok"], json!(false), "{o}");
    for c in &forge_manifest().contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "op {} schema must be closed",
            c.op
        );
    }
}

#[test]
fn unknown_op_is_not_found() {
    let h = Host::new();
    let o: Arc<dyn Organelle> = forge_organelle();
    let ctx = CallContext::new("t", vec![]);
    let e = o.handle(&ctx, &*h, "bogus", json!({})).unwrap_err();
    assert_eq!(e.code, "not_found", "{e:?}");
    // A known op with bad input is a failure, not not_found.
    let e = o.handle(&ctx, &*h, "recommend", json!({})).unwrap_err();
    assert_ne!(e.code, "not_found", "{e:?}");
}

#[test]
fn node_resource_bounds_validated() {
    // CAS cache larger than the disk it caches on.
    let mut fleet = preset_just_works();
    fleet.nodes[0].cas_cache_gb = fleet.nodes[0].hardware.disk_gb + 1;
    assert!(generate_fleet_bundle(&fleet).is_err(), "cas_cache > disk");
    // Zero / absurd ready-queue caps.
    let mut fleet = preset_just_works();
    fleet.nodes[0].ready_queue_cap = 0;
    assert!(generate_fleet_bundle(&fleet).is_err(), "ready_queue_cap 0");
    let mut fleet = preset_just_works();
    fleet.nodes[0].ready_queue_cap = 1_000_001;
    assert!(
        generate_fleet_bundle(&fleet).is_err(),
        "ready_queue_cap huge"
    );
    // Zero working set / estimated RAM on a real node.
    let mut fleet = preset_just_works();
    fleet.nodes[0].working_set_mb = 0;
    fleet.nodes[0].estimated_ram_mb = 0;
    assert!(generate_fleet_bundle(&fleet).is_err(), "zero memory sizing");
}

#[test]
fn duplicate_capabilities_and_policy_subjects_rejected() {
    let mut fleet = preset_just_works();
    let cap = fleet.nodes[0].capabilities[0];
    fleet.nodes[0].capabilities.push(cap);
    assert!(
        generate_fleet_bundle(&fleet).is_err(),
        "duplicate capability"
    );
    let mut fleet = preset_just_works();
    let pol = fleet.nodes[0].policies[0].clone();
    fleet.nodes[0].policies.push(pol);
    assert!(
        generate_fleet_bundle(&fleet).is_err(),
        "duplicate policy subject"
    );
}

#[test]
fn profile_kind_must_match_node_kind() {
    // Free-text profile_kind flows into the manifest/manual unchecked.
    let mut fleet = preset_just_works();
    fleet.nodes[0].profile_kind = "bogus\n# injected heading".into();
    assert!(
        generate_fleet_bundle(&fleet).is_err(),
        "injected profile_kind"
    );
    let mut fleet = preset_just_works();
    fleet.nodes[0].profile_kind = "android-apk".into(); // node is a linux laptop
    assert!(
        generate_fleet_bundle(&fleet).is_err(),
        "mismatched profile_kind"
    );
    let mut fleet = preset_just_works();
    fleet.nodes[0].profile_kind = "cloudflare-worker".into();
    assert!(
        generate_fleet_bundle(&fleet).is_err(),
        "mismatched profile_kind"
    );
}
