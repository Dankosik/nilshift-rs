#[test]
fn only_the_process_installs_a_subscriber() {
    let _subscriber = telemetry::subscriber(std::io::sink);
    let _app = telemetry::Telemetry::local("example").observe(axum::Router::new(), |_| false);
    let diagnostics = telemetry::install().unwrap();
    assert!(telemetry::install().is_err());
    diagnostics.shutdown(std::time::Instant::now() + std::time::Duration::from_secs(1));
}
