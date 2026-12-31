use rcgen::{
    BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, KeyPair, KeyUsagePurpose,
    date_time_ymd,
};
use tls::server_config;

fn leaf() -> CertificateParams {
    CertificateParams::new(vec!["localhost".into()]).unwrap()
}

fn rejects(chain: &str, key: &str) {
    let Err(error) = server_config(chain.as_bytes(), key.as_bytes()) else {
        panic!("invalid identity accepted");
    };
    assert_eq!(error.to_string(), "invalid TLS server identity");
    assert_eq!(format!("{error:?}"), "InvalidIdentity");
    assert!(std::error::Error::source(&error).is_none());
}

#[test]
fn server_accepts_only_the_matching_private_key() {
    let key = KeyPair::generate().unwrap();
    let cert = leaf().self_signed(&key).unwrap().pem();
    server_config(cert.as_bytes(), key.serialize_pem().as_bytes()).unwrap();
    let other = KeyPair::generate().unwrap();
    rejects(&cert, &other.serialize_pem());
}

#[test]
fn malformed_missing_or_ambiguous_material_fails_closed() {
    let key = KeyPair::generate().unwrap();
    let cert = leaf().self_signed(&key).unwrap().pem();
    let pem = key.serialize_pem();
    rejects("", &pem);
    rejects(&cert, "");
    rejects("-----BEGIN CERTIFICATE-----\nbroken", &pem);
    rejects(&cert, "-----BEGIN PRIVATE KEY-----\nsecret");
    rejects(&format!("{cert}{pem}"), &pem);
    rejects(&cert, &format!("{pem}{cert}"));
    rejects(&format!("{}{cert}", cert.trim_end()), &pem);
    rejects(&cert, &format!("{}{pem}", pem.trim_end()));
    rejects(&cert, &format!("{pem}{pem}"));
    rejects(&format!("{cert}-----BEGIN"), &pem);
    rejects(&cert, &format!("{pem}-----END PRIVATE KEY-----"));
    rejects(
        &format!("{cert}-----BEGIN CERTIFICATE-----\nAQID\n-----END CERTIFICATE-----"),
        &pem,
    );
}

#[test]
fn dns_sans_must_be_usable_as_presented_names() {
    let key = KeyPair::generate().unwrap();
    let label = "a".repeat(63);
    let long_suffix = format!("{label}.{label}.{label}.{}", "b".repeat(60));
    for (name, valid) in [
        ("api..example", false),
        ("service.example.", false),
        ("*.example.com", true),
        (&format!("*.{long_suffix}"), false),
        ("127.0.0.1", true),
    ] {
        let cert = CertificateParams::new(vec![name.into()])
            .unwrap()
            .self_signed(&key)
            .unwrap();
        assert_eq!(
            server_config(cert.pem().as_bytes(), key.serialize_pem().as_bytes()).is_ok(),
            valid,
            "{name}"
        );
    }
}

#[test]
fn expired_and_future_certificates_fail_at_startup() {
    let key = KeyPair::generate().unwrap();
    let mut expired = leaf();
    expired.not_after = date_time_ymd(2000, 1, 1);
    let mut future = leaf();
    future.not_before = date_time_ymd(4000, 1, 1);
    for params in [expired, future] {
        rejects(
            &params.self_signed(&key).unwrap().pem(),
            &key.serialize_pem(),
        );
    }
}

#[test]
fn only_server_leaf_certificates_can_sign_handshakes() {
    let key = KeyPair::generate().unwrap();
    let mut ca = leaf();
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let mut client = leaf();
    client.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
    let mut encipherment = leaf();
    encipherment.key_usages = vec![KeyUsagePurpose::KeyEncipherment];
    for params in [ca, client, encipherment, CertificateParams::default()] {
        rejects(
            &params.self_signed(&key).unwrap().pem(),
            &key.serialize_pem(),
        );
    }
}
