//! External consumer: catalog -> validate -> register -> match -> snapshot.
use fabric_registry::catalog::CapabilityCatalog;
use fabric_registry::matching::match_endpoints;
use fabric_registry::snapshot::RegistrySnapshot;
use fabric_registry::validation::validate_endpoint;
use fabric_registry::{ContextWindow, Endpoint, EndpointRegistry, TransportKind};
use fabric_types::{
    CapabilityRequirement, ContextBudget, EndpointId, ModelId, ProviderId, QualityTier,
};

fn ep(id: &str, caps: &[&str], enabled: bool) -> Endpoint {
    Endpoint {
        id: EndpointId::new(id).unwrap(),
        provider: ProviderId::new("acme").unwrap(),
        model: ModelId::new("acme-1").unwrap(),
        transport: TransportKind::Http,
        capabilities: caps.iter().map(|s| s.to_string()).collect(),
        context_window: ContextWindow {
            input_tokens: 8192,
            output_tokens: 4096,
        },
        structured_output: true,
        max_quality_tier: QualityTier::High,
        enabled,
    }
}

#[test]
fn composed_registry_consumer() {
    let catalog = CapabilityCatalog::standard();
    let mut reg = EndpointRegistry::new();
    for e in [
        ep("ep-b", &["coding"], true),
        ep("ep-a", &["coding", "reviewing"], true),
        ep("ep-off", &["coding"], false),
    ] {
        validate_endpoint(&e, &catalog, &reg).unwrap();
        reg.register(e).unwrap();
    }
    // Unknown capability and duplicate both refused before registration.
    assert!(validate_endpoint(&ep("ep-z", &["telepathy"], true), &catalog, &reg).is_err());
    assert!(validate_endpoint(&ep("ep-a", &["coding"], true), &catalog, &reg).is_err());

    let req = CapabilityRequirement::new(
        vec!["coding".into()],
        QualityTier::High,
        ContextBudget {
            max_input_tokens: Some(4096),
            max_output_tokens: Some(1024),
        },
        true,
        None,
        vec![],
    )
    .unwrap();
    let matched: Vec<String> = match_endpoints(&req, &reg)
        .iter()
        .map(|i| i.as_str().to_string())
        .collect();
    assert_eq!(
        matched,
        vec!["ep-a", "ep-b"],
        "enabled only, deterministic order"
    );

    let snap = RegistrySnapshot::capture(&reg, 1, 1000);
    assert!(snap.verify_digest());
    assert_ne!(
        snap.digest(),
        RegistrySnapshot::capture(&reg, 2, 1000).digest()
    );
}
