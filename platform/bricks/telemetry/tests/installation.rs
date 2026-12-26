#[test]
fn only_the_process_installs_a_subscriber() {
    let _subscriber = telemetry::subscriber(std::io::sink);
    let _app = telemetry::observe(axum::Router::new(), "example", |_| false);
    telemetry::install().unwrap();
    assert!(telemetry::install().is_err());
}
