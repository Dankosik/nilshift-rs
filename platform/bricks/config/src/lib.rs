use std::{fmt, fs::OpenOptions, io::Read, os::unix::fs::OpenOptionsExt, path::Path};

use serde::de::DeserializeOwned;
use toml::{
    Spanned,
    de::{DeTable, DeValue},
};

mod http;
mod settings;

pub use http::{Config, Otlp, Server, Shutdown, Transport, load, load_with_product};

const CONFIG_FILE_FIELD: &str = "file";
const SETTINGS_BYTES: usize = 1 << 20;
const SECRET_BYTES: usize = 1 << 20;

#[derive(Debug)]
enum ErrorClass {
    InvalidConfig,
    InvalidSecret,
    InvalidTrust,
    InvalidUtf8,
    OpenFailed,
    StatFailed,
    NotRegular,
    ReadFailed,
    TooLarge,
}

#[derive(Debug)]
pub struct Error {
    class: ErrorClass,
    field: &'static str,
}

impl Error {
    pub fn invalid(field: &'static str) -> Self {
        Self {
            class: ErrorClass::InvalidConfig,
            field,
        }
    }

    pub fn invalid_trust(field: &'static str) -> Self {
        Self {
            class: ErrorClass::InvalidTrust,
            field,
        }
    }

    pub const fn class(&self) -> &'static str {
        match self.class {
            ErrorClass::InvalidConfig => "invalid_config",
            ErrorClass::InvalidSecret => "invalid_secret",
            ErrorClass::InvalidTrust => "invalid_trust",
            ErrorClass::InvalidUtf8 => "invalid_utf8",
            ErrorClass::OpenFailed => "open_failed",
            ErrorClass::StatFailed => "stat_failed",
            ErrorClass::NotRegular => "not_regular",
            ErrorClass::ReadFailed => "read_failed",
            ErrorClass::TooLarge => "too_large",
        }
    }

    pub const fn field(&self) -> &'static str {
        self.field
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.class(), self.field())
    }
}

impl std::error::Error for Error {}

pub fn load_settings<T: DeserializeOwned>(path: &Path) -> Result<T, Error> {
    let input = read_document(path, SETTINGS_BYTES)?;
    let table = parse_document(&input)?;
    let value = Spanned::new(table.span(), DeValue::Table(table.into_inner()));
    decode_section(settings::Setting(value), "document")
}

pub struct Secret(String);

impl Secret {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

pub fn read_secret(path: &Path, field: &'static str) -> Result<Secret, Error> {
    let invalid = Error {
        class: ErrorClass::InvalidSecret,
        field,
    };
    let bytes = read_regular_file(path, SECRET_BYTES, field)?;
    let Ok(mut secret) = String::from_utf8(bytes) else {
        return Err(invalid);
    };
    if secret.ends_with('\n') {
        secret.pop();
        if secret.ends_with('\r') {
            secret.pop();
        }
    }
    if secret.trim().is_empty() || secret.contains(['\0', '\n', '\r']) {
        return Err(invalid);
    }
    Ok(Secret(secret))
}

pub fn read_regular_file(
    path: &Path,
    max_bytes: usize,
    field: &'static str,
) -> Result<Vec<u8>, Error> {
    let failure = |class| Error { class, field };
    if max_bytes == 0 {
        return Err(failure(ErrorClass::ReadFailed));
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
        .map_err(|_| failure(ErrorClass::OpenFailed))?;
    let metadata = file
        .metadata()
        .map_err(|_| failure(ErrorClass::StatFailed))?;
    if !metadata.is_file() {
        return Err(failure(ErrorClass::NotRegular));
    }
    let size = metadata.len();
    if size > max_bytes as u64 {
        return Err(failure(ErrorClass::TooLarge));
    }
    let mut bytes = Vec::new();
    file.take(size.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| failure(ErrorClass::ReadFailed))?;
    if bytes.len() > max_bytes {
        return Err(failure(ErrorClass::TooLarge));
    }
    if bytes.len() as u64 != size {
        return Err(failure(ErrorClass::ReadFailed));
    }
    Ok(bytes)
}

fn read_document(path: &Path, limit: usize) -> Result<String, Error> {
    let bytes = read_regular_file(path, limit, CONFIG_FILE_FIELD)?;
    String::from_utf8(bytes).map_err(|_| Error {
        class: ErrorClass::InvalidUtf8,
        field: CONFIG_FILE_FIELD,
    })
}

fn parse_document(input: &str) -> Result<Spanned<DeTable<'_>>, Error> {
    let table = DeTable::parse(input).map_err(|_| Error::invalid("document"))?;
    if table.get_ref().is_empty() {
        return Err(Error::invalid("document"));
    }
    Ok(table)
}

fn decode_section<'de, T: DeserializeOwned>(
    table: impl serde::Deserializer<'de>,
    field: &'static str,
) -> Result<T, Error> {
    let mut ignored = false;
    let settings =
        serde_ignored::deserialize(table, |_| ignored = true).map_err(|_| Error::invalid(field))?;
    if ignored {
        return Err(Error::invalid(field));
    }
    Ok(settings)
}
