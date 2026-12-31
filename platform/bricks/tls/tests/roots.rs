use std::fs;

use rcgen::{BasicConstraints, CertificateParams, IsCa, KeyPair, KeyUsagePurpose, date_time_ymd};
use tls::{ca_roots, load_roots};

fn ca() -> String {
    let mut params = CertificateParams::default();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params
        .self_signed(&KeyPair::generate().unwrap())
        .unwrap()
        .pem()
}

#[test]
fn explicit_roots_are_fixed_at_load_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("system");
    let first = ca();
    let second = ca();
    fs::write(
        &path,
        format!("{first}# ----- next root -----\n----- issuer notes -----\n-----\n{second}"),
    )
    .unwrap();
    let pem = first + &second;
    let roots = load_roots(&path, "database.ca_file").unwrap();
    let client = load_roots(&path, "database.ca_file").unwrap();
    fs::write(&path, "private").unwrap();
    assert_eq!(roots.into_pem(), pem.as_bytes());
    assert_eq!(client.into_store().len(), 2);
}

#[test]
fn explicit_roots_support_leaf_trust_and_exclude_unrelated_pem_from_the_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private.pem");
    let key = KeyPair::generate().unwrap();
    let leaf = CertificateParams::new(vec!["localhost".to_owned()])
        .unwrap()
        .self_signed(&key)
        .unwrap()
        .pem();
    let other = key.public_key_pem();
    let mixed = format!("{other}{leaf}");
    fs::write(&path, &mixed).unwrap();
    assert_eq!(
        load_roots(&path, "database.ca_file").unwrap().into_pem(),
        leaf.as_bytes()
    );
    assert!(ca_roots(leaf.as_bytes()).is_err());
    assert!(ca_roots((other + &ca()).as_bytes()).is_err());
}

#[test]
fn rotation_rejects_truncated_boundaries_and_inline_end_markers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rotation.pem");
    let old = ca();
    let new = ca();
    let inline_end = new.replace("\n-----END", "-----END CERTIFICATE-----\n-----END");
    for broken in [
        "-----",
        "-----BEGI",
        "-----BEGINCERTIFICATE-----",
        &inline_end,
    ] {
        let bundle = format!("{old}{broken}");
        fs::write(&path, &bundle).unwrap();
        assert!(load_roots(&path, "ca").is_err());
        assert!(ca_roots(bundle.as_bytes()).is_err());
    }
}

#[test]
fn a_damaged_certificate_invalidates_the_entire_bundle() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private.pem");
    let good = ca();
    let padded = good.replace(" CERTIFICATE", "  CERTIFICATE");
    let header = good.replacen('\n', "\nLabel: private\n\n", 1);
    for bad in [
        "-----BEGIN CERTIFICATE-----\nbroken!\n-----END CERTIFICATE-----\n",
        "-----BEGIN CERTIFICATE-----\nAQID\n-----END CERTIFICATE-----\n",
        "-----BEGIN CERTIFICATE-----\nAQID\n",
        "-----BEGIN CERTIFICATE----\nAQID\n-----END CERTIFICATE----\n",
        "-----BEGIN\tCERTIFICATE-----\nAQID\n-----END\tCERTIFICATE-----\n",
        "  -----BEGIN CERTIFICATE-----\nAQID\n  -----END CERTIFICATE-----\n",
        "-----BEGIN",
        "-----BEGIN CERTIF",
        "-----END CERTIFICATE-----",
        &padded,
        &header,
    ] {
        for bundle in [format!("{good}{bad}"), format!("{bad}\n{good}")] {
            fs::write(&path, &bundle).unwrap();
            let Err(error) = load_roots(&path, "database.ca_file") else {
                panic!("partial bundle accepted")
            };
            assert_eq!(error.to_string(), "invalid_trust (database.ca_file)");
            assert!(!format!("{error:?}").contains("private"));
            assert!(std::error::Error::source(&error).is_none());
            assert!(ca_roots(bundle.as_bytes()).is_err());
        }
    }
}

#[test]
fn reject_expired_future_and_non_signing_authorities() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private.pem");
    let mut expired = CertificateParams::default();
    expired.not_after = date_time_ymd(2000, 1, 1);
    let mut future = CertificateParams::default();
    future.not_before = date_time_ymd(4000, 1, 1);
    let mut non_signing = CertificateParams::default();
    non_signing.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    for mut params in [expired, future, non_signing] {
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let pem = params
            .self_signed(&KeyPair::generate().unwrap())
            .unwrap()
            .pem();
        fs::write(&path, &pem).unwrap();
        assert!(ca_roots(pem.as_bytes()).is_err());
        assert!(load_roots(&path, "database.ca_file").is_err());
    }
}

#[test]
fn bundle_limit_covers_comments_and_requires_at_least_one_certificate() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private.pem");
    let read = || load_roots(&path, "database.ca_file");
    for bad in ["", "private", &KeyPair::generate().unwrap().serialize_pem()] {
        fs::write(&path, bad).unwrap();
        assert!(read().is_err());
    }
    let mut bytes = (ca() + "#").into_bytes();
    bytes.resize(4 << 20, b'x');
    fs::write(&path, &bytes).unwrap();
    assert_eq!(read().unwrap().into_store().len(), 1);
    bytes.push(b'x');
    fs::write(&path, &bytes).unwrap();
    assert_eq!(
        read().err().unwrap().to_string(),
        "too_large (database.ca_file)"
    );
}
