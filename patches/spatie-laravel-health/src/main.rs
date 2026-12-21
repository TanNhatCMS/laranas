use spatie_health::{
    Check, Health,
    checks::{CacheCheck, DebugModeCheck, EnvironmentCheck},
    config::{HealthConfig, StoreConfig},
    integration::{HealthFactory, register_schedule, service_provider},
    web,
};
use std::{process::ExitCode, sync::Arc};

fn main() -> ExitCode {
    laravel::Application::configure()
        .with_providers(|providers| {
            providers.add(service_provider(HealthFactory(Arc::new(|| {
                let mut health = Health::configured()?;
                health.checks([
                    DebugModeCheck::new().registered(),
                    EnvironmentCheck::new().registered(),
                    CacheCheck::new().registered(),
                ])?;
                Ok(health)
            }))));
        })
        .with_config(|config, _| {
            config.section_mut::<HealthConfig>().stores = vec![StoreConfig::Disk {
                disk: "local".into(),
                path: "health.json".into(),
            }];
        })
        .with_schedule(|schedule, _| register_schedule(schedule))
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/health", web::simple);
                route.get("/health.json", web::json);
                route.get("/health/dashboard", web::page);
                route.get("/oh-dear-health-check-results", web::oh_dear);
            });
        })
        .run()
}
