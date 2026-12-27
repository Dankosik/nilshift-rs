use std::{
    fmt,
    fs::OpenOptions,
    io::Read,
    net::SocketAddr,
    num::{NonZeroU64, NonZeroUsize},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde::{Deserialize, Deserializer, de::DeserializeOwned};

const CONFIG_BYTES: usize = 64 * 1024;
const CONFIG_FILE_FIELD: &str = "file";
const PRODUCT_FIELD: &str = "product";
const SHUTDOWN_FIELD: &str = "shutdown";

pub struct Config<P> {
    pub server: Server,
    pub transport: Transport,
    pub shutdown: Shutdown,
    pub otlp: Option<Otlp>,
    pub product: P,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Server {
    pub listen: SocketAddr,
    pub max_connections: NonZeroUsize,
    pub max_in_flight: NonZeroUsize,
    pub max_body_bytes: NonZeroUsize,
    #[serde(rename = "header_timeout_ms", deserialize_with = "millis")]
    pub header_timeout: Duration,
    #[serde(rename = "request_timeout_ms", deserialize_with = "millis")]
    pub request_timeout: Duration,
    #[serde(rename = "write_timeout_ms", deserialize_with = "millis")]
    pub write_timeout: Duration,
    #[serde(rename = "idle_timeout_ms", deserialize_with = "millis")]
    pub idle_timeout: Duration,
}

impl Server {
    pub const SECTION_FIELD: &str = "server";
    pub const LISTEN_FIELD: &str = "server.listen";
}

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase", deny_unknown_fields)]
pub enum Transport {
    Loopback {},
    Tls {
        certificate_file: PathBuf,
        private_key_file: PathBuf,
        #[serde(rename = "handshake_timeout_ms", deserialize_with = "millis")]
        handshake_timeout: Duration,
    },
}

impl Transport {
    pub const SECTION_FIELD: &str = "transport";
    pub const MODE_FIELD: &str = "transport.mode";
    pub const CERTIFICATE_FILE_FIELD: &str = "transport.certificate_file";
    pub const PRIVATE_KEY_FILE_FIELD: &str = "transport.private_key_file";
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shutdown {
    #[serde(rename = "withdraw_ms", deserialize_with = "millis")]
    pub withdraw: Duration,
    #[serde(rename = "drain_ms", deserialize_with = "millis")]
    pub drain: Duration,
    #[serde(rename = "cleanup_ms", deserialize_with = "millis")]
    pub cleanup: Duration,
}

impl Shutdown {
    pub fn total_budget(&self) -> Duration {
        let Self {
            withdraw,
            drain,
            cleanup,
        } = *self;
        withdraw + drain + cleanup
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Otlp {
    pub endpoint: String,
    pub ca_file: PathBuf,
    #[serde(rename = "export_timeout_ms", deserialize_with = "millis")]
    pub export_timeout: Duration,
}

impl Otlp {
    pub const SECTION_FIELD: &str = "telemetry.otlp";
    pub const ENDPOINT_FIELD: &str = "telemetry.otlp.endpoint";
    pub const CA_FILE_FIELD: &str = "telemetry.otlp.ca_file";
}

#[derive(Debug)]
enum ErrorClass {
    InvalidConfig,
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

    pub const fn class(&self) -> &'static str {
        match self.class {
            ErrorClass::InvalidConfig => "invalid_config",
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

pub fn load(path: &Path) -> Result<Config<()>, Error> {
    load_config(path, |product_table| match product_table {
        None => Ok(()),
        Some(_) => Err(Error::invalid(PRODUCT_FIELD)),
    })
}

pub fn load_with_product<P: DeserializeOwned>(path: &Path) -> Result<Config<P>, Error> {
    load_config(path, |product_table| {
        let table = product_table.ok_or_else(|| Error::invalid(PRODUCT_FIELD))?;
        decode_section(table, PRODUCT_FIELD)
    })
}

pub fn read_regular_file(
    path: &Path,
    max_bytes: usize,
    field: &'static str,
) -> Result<Vec<u8>, Error> {
    let failure = |class| Error { class, field };
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
        .map_err(|_| failure(ErrorClass::OpenFailed))?;
    if !file
        .metadata()
        .map_err(|_| failure(ErrorClass::StatFailed))?
        .is_file()
    {
        return Err(failure(ErrorClass::NotRegular));
    }
    let mut bytes = Vec::new();
    file.take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| failure(ErrorClass::ReadFailed))?;
    if bytes.len() > max_bytes {
        return Err(failure(ErrorClass::TooLarge));
    }
    Ok(bytes)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    server: toml::Table,
    transport: toml::Table,
    shutdown: toml::Table,
    telemetry: Option<toml::Table>,
    product: Option<toml::Table>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Telemetry {
    otlp: toml::Table,
}

fn load_config<P>(
    path: &Path,
    decode_product: impl FnOnce(Option<toml::Table>) -> Result<P, Error>,
) -> Result<Config<P>, Error> {
    let bytes = read_regular_file(path, CONFIG_BYTES, CONFIG_FILE_FIELD)?;
    let input = str::from_utf8(&bytes).map_err(|_| Error {
        class: ErrorClass::InvalidUtf8,
        field: CONFIG_FILE_FIELD,
    })?;
    let Document {
        server,
        transport,
        shutdown,
        telemetry,
        product: product_table,
    } = toml::from_str(input).map_err(|_| Error::invalid("document"))?;
    let otlp = match telemetry {
        Some(table) => {
            let Telemetry { otlp } = decode_section(table, "telemetry")?;
            Some(decode_section(otlp, Otlp::SECTION_FIELD)?)
        }
        None => None,
    };
    let config = Config {
        server: decode_section(server, Server::SECTION_FIELD)?,
        transport: decode_section(transport, Transport::SECTION_FIELD)?,
        shutdown: decode_section(shutdown, SHUTDOWN_FIELD)?,
        otlp,
        product: decode_product(product_table)?,
    };
    config.validate()?;
    Ok(config)
}

impl<P> Config<P> {
    fn validate(&self) -> Result<(), Error> {
        let listen = self.server.listen;
        let is_loopback = listen.ip().is_loopback();
        match &self.transport {
            Transport::Loopback {} => {
                if !is_loopback {
                    return Err(Error::invalid(Server::LISTEN_FIELD));
                }
            }
            Transport::Tls {
                certificate_file,
                private_key_file,
                ..
            } => {
                if !is_loopback && listen.port() == 0 {
                    return Err(Error::invalid(Server::LISTEN_FIELD));
                }
                if certificate_file.as_os_str().is_empty() {
                    return Err(Error::invalid(Transport::CERTIFICATE_FILE_FIELD));
                }
                if private_key_file.as_os_str().is_empty() {
                    return Err(Error::invalid(Transport::PRIVATE_KEY_FILE_FIELD));
                }
            }
        }
        if let Some(otlp) = &self.otlp {
            if otlp.endpoint.trim().is_empty() {
                return Err(Error::invalid(Otlp::ENDPOINT_FIELD));
            }
            if otlp.ca_file.as_os_str().is_empty() {
                return Err(Error::invalid(Otlp::CA_FILE_FIELD));
            }
        }
        let shutdown = &self.shutdown;
        if shutdown.drain < self.server.request_timeout + self.server.write_timeout {
            return Err(Error::invalid("shutdown.drain_ms"));
        }
        let total = shutdown.total_budget();
        if total.as_millis() > u128::from(u64::MAX) || Instant::now().checked_add(total).is_none() {
            return Err(Error::invalid(SHUTDOWN_FIELD));
        }
        Ok(())
    }
}

fn decode_section<T: DeserializeOwned>(
    table: toml::Table,
    field: &'static str,
) -> Result<T, Error> {
    table.try_into().map_err(|_| Error::invalid(field))
}

fn millis<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    let value = Duration::from_millis(NonZeroU64::deserialize(deserializer)?.get());
    if Instant::now().checked_add(value).is_none() {
        return Err(serde::de::Error::custom("invalid deadline"));
    }
    Ok(value)
}
