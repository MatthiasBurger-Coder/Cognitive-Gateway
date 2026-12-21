//! Coordinator-only PostgreSQL transport and checkout policy.
use postgres::{
    Client, Config, NoTls,
    config::{Host, SslMode},
};
use r2d2::{ManageConnection, Pool, PooledConnection};
use rustls::{
    ClientConfig, RootCertStore,
    pki_types::{CertificateDer, pem::PemObject},
};
use std::{env, net::IpAddr, time::Duration};
use tokio_postgres_rustls::MakeRustlsConnect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatabaseError {
    Configuration,
    TrustStore,
    Connect,
    Session,
    CheckoutTimeout,
    Schema,
}

impl std::fmt::Display for DatabaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PostgreSQL {self:?}")
    }
}
impl std::error::Error for DatabaseError {}

fn setting(
    value: Result<String, env::VarError>,
    default: u32,
    max: u32,
) -> Result<u32, DatabaseError> {
    match value {
        Ok(value) => value
            .parse()
            .ok()
            .filter(|n| (1..=max).contains(n))
            .ok_or(DatabaseError::Configuration),
        Err(env::VarError::NotPresent) => Ok(default),
        Err(_) => Err(DatabaseError::Configuration),
    }
}

fn tls_connector() -> Result<MakeRustlsConnect, DatabaseError> {
    let mut roots = RootCertStore::empty();
    if let Some(path) = env::var_os("CG_POSTGRES_CA_FILE") {
        for cert in CertificateDer::pem_file_iter(path).map_err(|_| DatabaseError::TrustStore)? {
            roots
                .add(cert.map_err(|_| DatabaseError::TrustStore)?)
                .map_err(|_| DatabaseError::TrustStore)?;
        }
        if roots.is_empty() {
            return Err(DatabaseError::TrustStore);
        }
    } else {
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    }
    connector(roots)
}

fn connector(roots: RootCertStore) -> Result<MakeRustlsConnect, DatabaseError> {
    let config =
        ClientConfig::builder_with_provider(rustls::crypto::aws_lc_rs::default_provider().into())
            .with_safe_default_protocol_versions()
            .map_err(|_| DatabaseError::Configuration)?
            .with_root_certificates(roots)
            .with_no_client_auth();
    Ok(MakeRustlsConnect::new(config))
}

pub(crate) struct Manager {
    config: Config,
    tls: Option<MakeRustlsConnect>,
}

impl Manager {
    fn new(mut config: Config) -> Result<Self, DatabaseError> {
        let plaintext = config.get_ssl_mode() == SslMode::Disable;
        if config.get_hosts().is_empty() || (plaintext && !config.get_hostaddrs().is_empty()) {
            return Err(DatabaseError::Configuration);
        }
        let allowed = config.get_hosts().iter().all(|host| match host {
            Host::Tcp(name) => {
                !plaintext || name.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
            }
            #[cfg(unix)]
            Host::Unix(path) => plaintext && path.is_absolute(),
        });
        if !allowed {
            return Err(DatabaseError::Configuration);
        }
        let tls = if plaintext {
            None
        } else {
            config.ssl_mode(SslMode::Require);
            Some(tls_connector()?)
        };
        config
            .notice_callback(|_| {})
            .connect_timeout(Duration::from_secs(3))
            .tcp_user_timeout(Duration::from_secs(5));
        Ok(Self { config, tls })
    }
}

impl ManageConnection for Manager {
    type Connection = Client;
    type Error = DatabaseError;

    fn connect(&self) -> Result<Client, DatabaseError> {
        let mut client = match &self.tls {
            Some(tls) => self.config.connect(tls.clone()),
            None => self.config.connect(NoTls),
        }
        .map_err(|_| DatabaseError::Connect)?;
        client
            .batch_execute("SET search_path = pg_catalog, public; SET statement_timeout = '5s'; SET lock_timeout = '5s'")
            .map_err(|_| DatabaseError::Session)?;
        Ok(client)
    }

    fn is_valid(&self, client: &mut Client) -> Result<(), DatabaseError> {
        client
            .simple_query("")
            .map(|_| ())
            .map_err(|_| DatabaseError::Session)
    }

    fn has_broken(&self, client: &mut Client) -> bool {
        client.is_closed() || std::thread::panicking()
    }
}

#[derive(Clone)]
pub(crate) struct Database(Pool<Manager>);

impl Database {
    pub(crate) fn parse(connection: &str) -> Result<Self, DatabaseError> {
        Self::new(
            connection
                .parse()
                .map_err(|_| DatabaseError::Configuration)?,
        )
    }

    pub(crate) fn new(config: Config) -> Result<Self, DatabaseError> {
        let size = setting(env::var("CG_POSTGRES_POOL_MAX"), 4, 64)?;
        let timeout = setting(env::var("CG_POSTGRES_POOL_TIMEOUT_MS"), 3000, 60000)?;
        Ok(Self(
            Pool::builder()
                .max_size(size)
                .min_idle(Some(0))
                .connection_timeout(Duration::from_millis(timeout.into()))
                .build_unchecked(Manager::new(config)?),
        ))
    }

    pub(crate) fn get(&self) -> Result<PooledConnection<Manager>, DatabaseError> {
        let mut client = self.0.get().map_err(|_| DatabaseError::CheckoutTimeout)?;
        let compatible = client
            .query_one(
                "SELECT version = 3 AND current_user = 'cg_runtime'
             AND NOT has_schema_privilege('public', 'CREATE')
             AND NOT has_table_privilege('public.cg_schema_version', 'UPDATE')
             FROM public.cg_schema_version",
                &[],
            )
            .map_err(|_| DatabaseError::Schema)?;
        if compatible.try_get::<_, bool>(0).unwrap_or(false) {
            Ok(client)
        } else {
            Err(DatabaseError::Schema)
        }
    }
}

#[cfg(test)]
mod tests;
