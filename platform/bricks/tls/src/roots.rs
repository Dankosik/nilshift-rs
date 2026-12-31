use std::{fmt, path::Path};

use config::{Error, read_regular_file};
use rustls::{RootCertStore, pki_types::CertificateDer};
use x509_parser::parse_x509_certificate;

const BUNDLE_BYTES: usize = 4 << 20;

#[derive(Debug)]
pub struct InvalidTrust;

impl fmt::Display for InvalidTrust {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid TLS trust bundle")
    }
}

impl std::error::Error for InvalidTrust {}

pub struct Roots {
    store: RootCertStore,
    certificates: Vec<pem::Pem>,
}

impl Roots {
    pub fn into_pem(self) -> Vec<u8> {
        let config = pem::EncodeConfig::new().set_line_ending(pem::LineEnding::LF);
        self.certificates
            .iter()
            .map(|cert| pem::encode_config(cert, config))
            .collect::<String>()
            .into_bytes()
    }

    pub fn into_store(self) -> RootCertStore {
        self.store
    }
}

pub fn load_roots(path: &Path, field: &'static str) -> Result<Roots, Error> {
    if path.as_os_str().is_empty() {
        return Err(Error::invalid_trust(field));
    }
    let bytes = read_regular_file(path, BUNDLE_BYTES, field)?;
    parse(&bytes, Trust::ExplicitAnchors).map_err(|_| Error::invalid_trust(field))
}

pub fn ca_roots(bytes: &[u8]) -> Result<RootCertStore, InvalidTrust> {
    parse(bytes, Trust::CaOnly).map(Roots::into_store)
}

enum Trust {
    ExplicitAnchors,
    CaOnly,
}

impl Trust {
    fn parse_anchor(&self, block: &[u8]) -> Result<Option<pem::Pem>, InvalidTrust> {
        let section = pem::parse(block).map_err(|_| InvalidTrust)?;
        if section.tag() != "CERTIFICATE" {
            match self {
                Self::ExplicitAnchors => return Ok(None),
                Self::CaOnly => return Err(InvalidTrust),
            }
        }
        if section.headers().iter().next().is_some() {
            return Err(InvalidTrust);
        }
        let Ok(([], cert)) = parse_x509_certificate(section.contents()) else {
            return Err(InvalidTrust);
        };
        if !cert.validity().is_valid()
            || cert.extensions_map().is_err()
            || cert
                .iter_extensions()
                .any(|ext| ext.parsed_extension().error().is_some())
        {
            return Err(InvalidTrust);
        }
        if cert.is_ca() {
            if cert
                .key_usage()
                .map_err(|_| InvalidTrust)?
                .is_some_and(|usage| !usage.value.key_cert_sign())
            {
                return Err(InvalidTrust);
            }
        } else {
            match self {
                Self::ExplicitAnchors => {}
                Self::CaOnly => return Err(InvalidTrust),
            }
        }
        Ok(Some(section))
    }
}

fn parse(input: &[u8], trust: Trust) -> Result<Roots, InvalidTrust> {
    let mut certificates = Vec::new();
    let mut store = RootCertStore::empty();
    for block in crate::pem_sections(input).ok_or(InvalidTrust)? {
        let Some(section) = trust.parse_anchor(block)? else {
            continue;
        };
        store
            .add(CertificateDer::from(section.contents()))
            .map_err(|_| InvalidTrust)?;
        certificates.push(section);
    }
    if store.is_empty() {
        return Err(InvalidTrust);
    }
    Ok(Roots {
        store,
        certificates,
    })
}
