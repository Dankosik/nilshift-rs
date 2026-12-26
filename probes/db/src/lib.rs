use sqlx::postgres::{PgConnectOptions, PgSslMode};

pub type Error = Box<dyn std::error::Error + Send + Sync>;

pub fn options(user: &'static str) -> Result<PgConnectOptions, Error> {
    let port = std::env::var("PROBE_PORT")?.parse::<u16>()?;
    let password = std::env::var("PROBE_PASSWORD")?;
    if port == 0 || password.is_empty() || std::env::var_os("PGHOSTADDR").is_some() {
        return Err("expected an isolated loopback database".into());
    }
    Ok(PgConnectOptions::new_without_pgpass()
        .host("127.0.0.1")
        .port(port)
        .database("phase_zero")
        .username(user)
        .application_name(user)
        .password(&password)
        .ssl_mode(PgSslMode::Disable))
}
