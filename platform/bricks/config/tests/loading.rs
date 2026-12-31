use std::{fs, num::NonZeroU32, path::Path, time::Duration};

use config::{Config, Error, Transport, load, load_with_product, read_regular_file};
use serde::Deserialize;

const LOCAL: &str = r#"
[server]
listen = "127.0.0.1:8082"
max_connections = 128
max_in_flight = 32
max_body_bytes = 4096
header_timeout_ms = 1000
request_timeout_ms = 1000
write_timeout_ms = 500
idle_timeout_ms = 30000

[transport]
mode = "loopback"

[shutdown]
withdraw_ms = 250
drain_ms = 2250
cleanup_ms = 1000
"#;

fn with_file<T>(input: impl AsRef<[u8]>, read: impl FnOnce(&Path) -> T) -> T {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.toml");
    fs::write(&file, input).unwrap();
    read(&file)
}

fn standalone(input: impl AsRef<[u8]>) -> Result<Config<()>, Error> {
    with_file(input, load)
}

fn assert_invalid_config<P>(result: Result<Config<P>, Error>, field: &str) {
    let Err(error) = result else {
        panic!("expected invalid configuration for {field}")
    };
    assert_eq!((error.class(), error.field()), ("invalid_config", field));
}

#[test]
fn local_profile_supplies_native_limits_and_budgets() {
    let config = standalone(LOCAL).unwrap();
    assert_eq!(config.server.listen.to_string(), "127.0.0.1:8082");
    assert_eq!(config.server.max_connections.get(), 128);
    assert_eq!(config.server.max_in_flight.get(), 32);
    assert_eq!(config.server.max_body_bytes.get(), 4096);
    assert_eq!(config.server.header_timeout, Duration::from_secs(1));
    assert_eq!(config.server.request_timeout, Duration::from_secs(1));
    assert_eq!(config.server.write_timeout, Duration::from_millis(500));
    assert_eq!(config.server.idle_timeout, Duration::from_secs(30));
    let Transport::Loopback {} = config.transport else {
        panic!("expected loopback transport");
    };
    assert!(config.otlp.is_none());
    assert_eq!(config.shutdown.total_budget(), Duration::from_millis(3500));
}

const TLS: &str = r#"mode = "tls"
certificate_file = "/run/nilshift/server.pem"
private_key_file = "/run/nilshift/key.pem"
handshake_timeout_ms = 1000"#;

const OTLP: &str = r#"
[telemetry.otlp]
endpoint = "https://collector.example.invalid:4318"
ca_file = "/run/nilshift/collector-ca.pem"
export_timeout_ms = 500
"#;

#[test]
fn tls_and_otlp_are_data_without_materials_or_network_access() {
    let input = LOCAL
        .replace("127.0.0.1:8082", "0.0.0.0:8443")
        .replace(r#"mode = "loopback""#, TLS);
    let config = standalone(input + OTLP).unwrap();
    assert_eq!(config.server.listen.to_string(), "0.0.0.0:8443");
    let Transport::Tls {
        certificate_file,
        private_key_file,
        handshake_timeout,
    } = config.transport
    else {
        panic!("missing TLS settings");
    };
    assert_eq!(certificate_file, Path::new("/run/nilshift/server.pem"));
    assert_eq!(private_key_file, Path::new("/run/nilshift/key.pem"));
    assert_eq!(handshake_timeout, Duration::from_secs(1));
    let otlp = config.otlp.unwrap();
    assert_eq!(otlp.endpoint, "https://collector.example.invalid:4318");
    assert_eq!(otlp.ca_file, Path::new("/run/nilshift/collector-ca.pem"));
    assert_eq!(otlp.export_timeout, Duration::from_millis(500));
}

#[test]
fn product_owns_a_required_closed_table_and_its_value_constraints() {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Product {
        factor: NonZeroU32,
    }

    let read = load_with_product::<Product>;
    let valid = format!("{LOCAL}\n[product]\nfactor = 5");
    assert_eq!(with_file(&valid, read).unwrap().product.factor.get(), 5);
    assert_invalid_config(standalone(&valid), "product");
    assert_invalid_config(with_file(LOCAL, read), "product");
    assert!(with_file(format!("product = [5]\n{LOCAL}"), read).is_err());
    for fields in [
        "",
        "factor = 0",
        "Factor = 5",
        "factor = 5\nextra = 6",
        "factor = 1\nfactor = 2",
    ] {
        assert!(
            with_file(format!("{LOCAL}\n[product]\n{fields}"), read).is_err(),
            "{fields}"
        );
    }
}

#[test]
fn nested_product_tables_require_named_fields_and_preserve_lists() {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Product {
        display: Display,
        sizes: Vec<u16>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Display {
        prefix: String,
    }

    let read = load_with_product::<Product>;
    let input = format!("{LOCAL}\n[product]\nsizes = [1, 5]\ndisplay = {{ prefix = 'private' }}");
    let product = with_file(&input, read).unwrap().product;
    assert_eq!(product.display.prefix, "private");
    assert_eq!(product.sizes, [1, 5]);
    let positional = input.replace("{ prefix = 'private' }", "['private']");
    assert_invalid_config(with_file(positional, read), "product");
}

#[test]
fn transport_must_match_the_address_and_all_supplied_options() {
    for listen in ["127.0.0.1:0", "[::1]:0"] {
        assert!(standalone(LOCAL.replace("127.0.0.1:8082", listen)).is_ok());
    }
    for listen in [
        "0.0.0.0:80",
        "[::]:80",
        "192.0.2.1:80",
        "localhost:80",
        "127.0.0.1",
        "127.0.0.1:65536",
    ] {
        assert!(
            standalone(LOCAL.replace("127.0.0.1:8082", listen)).is_err(),
            "{listen}"
        );
    }
    for options in [
        r#"mode = "Loopback""#,
        "mode = \"loopback\"\ncertificate_file = \"server.pem\"",
        "mode = \"loopback\"\nhandshake_timeout_ms = 10",
        r#"mode = "tls""#,
        &TLS.replace("1000", "0"),
        &TLS.replace("/run/nilshift/key.pem", ""),
        &TLS.replace("/run/nilshift/server.pem", ""),
    ] {
        assert!(
            standalone(LOCAL.replace(r#"mode = "loopback""#, options)).is_err(),
            "{options}"
        );
    }
    let tls = LOCAL.replace(r#"mode = "loopback""#, TLS);
    assert!(standalone(tls.replace("127.0.0.1:8082", "127.0.0.1:0")).is_ok());
    let missing_certificate = tls.replace("/run/nilshift/server.pem", "");
    for input in [LOCAL, &tls, &missing_certificate] {
        assert_invalid_config(
            standalone(input.replace("127.0.0.1:8082", "0.0.0.0:0")),
            "server.listen",
        );
    }
}

#[test]
fn drain_must_cover_the_full_request_and_write_at_the_millisecond_boundary() {
    assert!(standalone(LOCAL.replace("2250", "1500")).is_ok());
    assert!(standalone(LOCAL.replace("2250", "1499")).is_err());
    let excessive = LOCAL
        .replace("= 250", "= 9223372036854775807")
        .replace("= 2250", "= 9223372036854775807");
    assert_invalid_config(standalone(excessive), "shutdown");
}

#[test]
fn all_required_limits_and_durations_are_positive_integers() {
    for (field, value) in [
        ("max_connections", "128"),
        ("max_in_flight", "32"),
        ("max_body_bytes", "4096"),
        ("header_timeout_ms", "1000"),
        ("request_timeout_ms", "1000"),
        ("write_timeout_ms", "500"),
        ("idle_timeout_ms", "30000"),
        ("withdraw_ms", "250"),
        ("drain_ms", "2250"),
        ("cleanup_ms", "1000"),
    ] {
        let line = format!("{field} = {value}");
        assert!(standalone(LOCAL.replace(&line, "")).is_err(), "{field}");
        for invalid in ["0", "-1", "1.5", "18446744073709551616"] {
            assert!(
                standalone(LOCAL.replace(&line, &format!("{field} = {invalid}"))).is_err(),
                "{field} = {invalid}"
            );
        }
    }
}

#[test]
fn document_and_nested_tables_are_closed() {
    for input in [
        format!("unknown = true\n{LOCAL}"),
        LOCAL.replace("listen", "Listen"),
        LOCAL.replace("[server]", "[server]\nmax_connections = 10"),
        format!(
            "shutdown = [250,2250,1000]\n{}",
            LOCAL.split_once("[shutdown]").unwrap().0
        ),
        format!("{LOCAL}\nunknown = 1"),
        format!("{LOCAL}\n[telemetry]"),
        format!("{LOCAL}{OTLP}\nunknown = 1"),
        format!("{LOCAL}{OTLP}\n[telemetry.foo]"),
        format!("{LOCAL}{}", OTLP.replace("500", "0")),
        format!(
            "{LOCAL}{}",
            OTLP.replace("/run/nilshift/collector-ca.pem", "")
        ),
        format!(
            "{LOCAL}{}",
            OTLP.replace("https://collector.example.invalid:4318", " ")
        ),
        format!(
            "telemetry = [{{endpoint = 'https://example.invalid', ca_file = 'ca.pem', export_timeout_ms = 1}}]\n{LOCAL}"
        ),
    ] {
        assert!(standalone(&input).is_err(), "{input}");
    }
}

#[test]
fn diagnostics_do_not_carry_values_or_parser_sources() {
    let canary = "secret-canary";
    for (result, class, field) in [
        (
            load(Path::new("/missing/secret-canary")),
            "open_failed",
            "file",
        ),
        (
            standalone(format!("{LOCAL}\n{canary} =")),
            "invalid_config",
            "document",
        ),
        (
            standalone(format!("{LOCAL}\n{canary} = 4")),
            "invalid_config",
            "shutdown",
        ),
        (
            standalone(LOCAL.replace("127.0.0.1:8082", canary)),
            "invalid_config",
            "server",
        ),
        (
            standalone(LOCAL.replace("loopback", canary)),
            "invalid_config",
            "transport",
        ),
        (
            standalone(format!(
                "{}{}",
                LOCAL.replace("127.0.0.1:8082", canary),
                OTLP.replace("500", &format!("\"{canary}\""))
            )),
            "invalid_config",
            "telemetry.otlp",
        ),
        (standalone(b"secret-canary\xff"), "invalid_utf8", "file"),
    ] {
        let Err(error) = result else {
            panic!("unexpected success")
        };
        assert_eq!((error.class(), error.field()), (class, field));
        assert_eq!(error.to_string(), format!("{class} ({field})"));
        assert!(!format!("{error:?}").contains(canary));
        assert!(std::error::Error::source(&error).is_none());
    }
}

#[test]
fn regular_file_limits_apply_to_configuration_and_binary_materials() {
    let mut at_limit = LOCAL.as_bytes().to_vec();
    at_limit.resize(65536, b' ');
    assert!(standalone(&at_limit).is_ok());
    at_limit.push(b' ');
    let error = standalone(at_limit)
        .err()
        .expect("expected oversized config");
    assert_eq!(error.class(), "too_large");
    with_file([0, 255], |path| {
        assert_eq!(read_regular_file(path, 2, "file").unwrap(), [0, 255]);
        let error = read_regular_file(path, 1, "file").unwrap_err();
        assert_eq!((error.class(), error.field()), ("too_large", "file"));
        let error = read_regular_file(path, 1, "transport.private_key_file").unwrap_err();
        assert_eq!(
            (error.class(), error.field()),
            ("too_large", "transport.private_key_file")
        );
    });
    for path in [Path::new("/dev/null"), Path::new(".")] {
        assert_eq!(
            read_regular_file(path, 1, "file").unwrap_err().class(),
            "not_regular"
        );
    }
}

#[test]
fn a_fifo_with_no_writer_is_rejected_without_waiting_for_one() {
    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("settings");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    let (send, receive) = std::sync::mpsc::channel();
    let task = std::thread::spawn(move || {
        send.send(read_regular_file(&fifo, 1, "file")).unwrap();
    });
    let result = receive
        .recv_timeout(Duration::from_secs(2))
        .expect("blocked opening FIFO");
    task.join().unwrap();
    assert_eq!(result.unwrap_err().class(), "not_regular");
}
