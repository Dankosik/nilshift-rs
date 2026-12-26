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
    rejects(&cert, &format!("{pem}{pem}"));
    rejects(
        &format!("{cert}-----BEGIN CERTIFICATE-----\nAQID\n-----END CERTIFICATE-----"),
        &pem,
    );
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
