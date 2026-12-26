//! Rows from a PostgreSQL database.

use std::sync::Arc;

use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use rustls::{ClientConfig, RootCertStore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_postgres::config::SslMode;
use tokio_postgres::{Client, Config, NoTls};
use tokio_postgres_rustls::MakeRustlsConnect;

use crate::{Limits, yes};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Postgres {
    pub host: String,
    #[serde(default = "port")]
    pub port: u16,
    pub database: String,
    pub user: String,
    /// Encrypt, and check the server's certificate.
    #[serde(default = "yes")]
    pub tls: bool,
    /// A certificate file to trust besides the system's.
    #[serde(default)]
    pub ca_file: String,
}

fn port() -> u16 {
    5432
}

/// The database's own words, which say more than the error's.
fn said(error: tokio_postgres::Error) -> String {
    if let Some(db) = error.as_db_error() {
        return db.message().to_owned();
    }
    match std::error::Error::source(&error) {
        Some(cause) => format!("{error}: {cause}"),
        None => error.to_string(),
    }
}

impl Postgres {
    fn trusted(&self) -> Result<MakeRustlsConnect, String> {
        let mut roots = RootCertStore::empty();
        roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
        if !self.ca_file.trim().is_empty() {
            let failed = |e| format!("Could not read the certificate file: {e}");
            for found in CertificateDer::pem_file_iter(self.ca_file.trim()).map_err(failed)? {
                roots
                    .add(found.map_err(failed)?)
                    .map_err(|e| format!("The certificate cannot be used: {e}"))?;
            }
        }
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(MakeRustlsConnect::new(config))
    }

    pub(crate) async fn connect(&self, secret: Option<&str>) -> Result<Client, String> {
        if self.host.trim().is_empty() || self.database.trim().is_empty() || self.user.is_empty() {
            return Err("Give the host, database and user.".into());
        }
        let mut config = Config::new();
        config
            .host(self.host.trim())
            .port(self.port)
            .dbname(self.database.trim())
            .user(&self.user);
        if let Some(password) = secret {
            config.password(password);
        }
        let failed = |e| format!("Could not connect: {}", said(e));
        if self.tls {
            config.ssl_mode(SslMode::Require);
            let (client, connection) = config.connect(self.trusted()?).await.map_err(failed)?;
            tokio::spawn(connection);
            Ok(client)
        } else {
            config.ssl_mode(SslMode::Disable);
            let (client, connection) = config.connect(NoTls).await.map_err(failed)?;
            tokio::spawn(connection);
            Ok(client)
        }
    }

    /// Runs one `SELECT` in a read-only transaction.
    pub(crate) async fn fetch(
        &self,
        secret: Option<&str>,
        query: &str,
        limits: Limits,
    ) -> Result<Value, String> {
        let query = query.trim().trim_end_matches(';').trim_end();
        if query.is_empty() {
            return Err("Write a query, such as select * from invoices".into());
        }
        let mut client = self.connect(secret).await?;
        let failed = |e| format!("The query failed: {}", said(e));
        let transaction = client
            .build_transaction()
            .read_only(true)
            .start()
            .await
            .map_err(failed)?;
        transaction
            .batch_execute(&format!(
                "set local statement_timeout = {}",
                limits.timeout.as_millis()
            ))
            .await
            .map_err(failed)?;
        // Wrapping it allows one SELECT only, and lets the database write the
        // JSON. One row beyond the limit tells that there were more.
        let wrapped = format!(
            "select row_to_json(found_row)::text from (\n{query}\n) as found_row limit {}",
            limits.rows.saturating_add(1)
        );
        let found = transaction.query(&wrapped, &[]).await.map_err(failed)?;
        let rows = found
            .iter()
            .map(|row| crate::json(row.get(0)))
            .collect::<Result<_, _>>()?;
        Ok(Value::Array(rows))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// Needs a PostgreSQL named by `TYPESMITH_TEST_POSTGRES`, without TLS, and
    /// passes without doing anything otherwise.
    #[tokio::test]
    async fn one_select_is_read_and_nothing_is_written() {
        let Ok(url) = std::env::var("TYPESMITH_TEST_POSTGRES") else {
            println!("skipped: TYPESMITH_TEST_POSTGRES is not set");
            return;
        };
        let given: Config = url.parse().unwrap();
        let host = match given.get_hosts().first() {
            Some(tokio_postgres::config::Host::Tcp(host)) => host.clone(),
            _ => "localhost".into(),
        };
        let password = given
            .get_password()
            .map(|p| String::from_utf8_lossy(p).into_owned());
        let database = Postgres {
            host,
            port: given.get_ports().first().copied().unwrap_or(5432),
            database: given.get_dbname().unwrap_or("postgres").into(),
            user: given.get_user().unwrap_or("postgres").into(),
            tls: false,
            ca_file: String::new(),
        };
        let limits = Limits {
            rows: 2,
            timeout: Duration::from_secs(5),
        };
        let password = password.as_deref();
        let found = database
            .fetch(
                password,
                "select n, 'x' as t from generate_series(1, 5) n;",
                limits,
            )
            .await
            .unwrap();
        assert_eq!(found.as_array().unwrap().len(), 3);
        for refused in [
            "create table ts_connect_no (a int)",
            "select 1; drop table if exists x",
            "select pg_sleep(30)::text",
        ] {
            let limits = Limits {
                rows: 2,
                timeout: Duration::from_millis(500),
            };
            assert!(
                database.fetch(password, refused, limits).await.is_err(),
                "{refused}"
            );
        }
    }
}
