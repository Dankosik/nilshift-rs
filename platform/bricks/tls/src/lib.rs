use std::fmt;

use rustls::pki_types::{CertificateDer, DnsName, PrivateKeyDer, pem::PemObject};
use rustls::{ServerConfig, crypto::aws_lc_rs, version::TLS13};
use x509_parser::{certificate::X509Certificate, extensions::GeneralName, parse_x509_certificate};

mod roots;

pub use roots::{InvalidTrust, Roots, ca_roots, load_roots};

#[derive(Debug)]
pub struct InvalidIdentity;

impl fmt::Display for InvalidIdentity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid TLS server identity")
    }
}

impl std::error::Error for InvalidIdentity {}

pub fn server_config(chain_pem: &[u8], key_pem: &[u8]) -> Result<ServerConfig, InvalidIdentity> {
    let keys = pem_sections(key_pem)?;
    let [key] = keys.as_slice() else {
        return Err(InvalidIdentity);
    };
    let mut chain = Vec::new();
    for section in pem_sections(chain_pem)? {
        let der = CertificateDer::from_pem_slice(section).map_err(|_| InvalidIdentity)?;
        let Ok(([], cert)) = parse_x509_certificate(&der) else {
            return Err(InvalidIdentity);
        };
        if chain.is_empty() {
            check_leaf(&cert)?;
        }
        chain.push(der);
    }
    let key = PrivateKeyDer::from_pem_slice(key).map_err(|_| InvalidIdentity)?;

    let mut config = ServerConfig::builder_with_provider(aws_lc_rs::default_provider().into())
        .with_protocol_versions(&[&TLS13])
        .map_err(|_| InvalidIdentity)?
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .map_err(|_| InvalidIdentity)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(config)
}

fn pem_sections(input: &[u8]) -> Result<Vec<&[u8]>, InvalidIdentity> {
    let text = str::from_utf8(input).map_err(|_| InvalidIdentity)?;
    let mut sections = Vec::new();
    let mut open = None;
    let mut offset = 0;
    for raw in text.split_inclusive('\n') {
        let start = offset;
        offset += raw.len();
        let line = raw.trim_end();
        let trimmed = raw.trim_start();
        let label = trimmed.trim_start_matches('-');
        let boundary = (trimmed.starts_with("-----") && !label.starts_with(char::is_whitespace))
            || (trimmed.starts_with('-')
                && matches!(label.split_whitespace().next(), Some("BEGIN" | "END")));
        if !boundary {
            if line.contains("-----BEGIN ") || line.contains("-----END ") {
                return Err(InvalidIdentity);
            }
            continue;
        }
        if let Some((begin, tag)) = open.take() {
            if line
                .strip_prefix("-----END ")
                .and_then(|s| s.strip_suffix("-----"))
                != Some(tag)
            {
                return Err(InvalidIdentity);
            }
            sections.push(&input[begin..offset]);
            continue;
        }
        let tag = line
            .strip_prefix("-----BEGIN ")
            .and_then(|s| s.strip_suffix("-----"))
            .ok_or(InvalidIdentity)?;
        if tag.trim() != tag || tag.is_empty() || tag.contains("-----") {
            return Err(InvalidIdentity);
        }
        open = Some((start, tag));
    }
    if open.is_some() || sections.is_empty() {
        return Err(InvalidIdentity);
    }
    Ok(sections)
}

fn usable_dns_name(name: &str) -> bool {
    if name.ends_with('.') {
        return false;
    }
    match name.strip_prefix("*.") {
        Some(suffix) => suffix.contains('.') && DnsName::try_from(format!("a.{suffix}")).is_ok(),
        None => DnsName::try_from(name).is_ok(),
    }
}

fn check_leaf(leaf: &X509Certificate<'_>) -> Result<(), InvalidIdentity> {
    let constraints = leaf.basic_constraints().map_err(|_| InvalidIdentity)?;
    let usage = leaf.key_usage().map_err(|_| InvalidIdentity)?;
    let purpose = leaf.extended_key_usage().map_err(|_| InvalidIdentity)?;
    let names = leaf
        .subject_alternative_name()
        .map_err(|_| InvalidIdentity)?
        .ok_or(InvalidIdentity)?;
    let has_server_name = names.value.general_names.iter().any(|name| match name {
        GeneralName::DNSName(name) => usable_dns_name(name),
        GeneralName::IPAddress(bytes) => matches!(bytes.len(), 4 | 16),
        _ => false,
    });

    (leaf.validity().is_valid()
        && has_server_name
        && leaf
            .iter_extensions()
            .all(|ext| ext.parsed_extension().error().is_none())
        && constraints.is_none_or(|ext| !ext.value.ca)
        && usage.is_none_or(|ext| ext.value.digital_signature())
        && purpose.is_none_or(|ext| ext.value.server_auth))
    .ok_or(InvalidIdentity)
}
