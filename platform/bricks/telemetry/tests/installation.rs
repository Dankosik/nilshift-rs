#[test]
fn only_the_process_installs_a_subscriber() {
    let _subscriber = telemetry::subscriber(std::io::sink);
    let _app = telemetry::Telemetry::local("example").observe(axum::Router::new(), |_| false);
    telemetry::install().unwrap();
    assert!(telemetry::install().is_err());
}
