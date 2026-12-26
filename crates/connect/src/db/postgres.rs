//! Rows from a PostgreSQL database.

use std::sync::Arc;

use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use rustls::{ClientConfig, RootCertStore};
use serde::{Deserialize, Serialize};
use tokio_postgres::config::SslMode;
use tokio_postgres::types::private::BytesMut;
use tokio_postgres::types::{Format, IsNull, ToSql, Type, to_sql_checked};
use tokio_postgres::{Client, Config, NoTls};
use tokio_postgres_rustls::MakeRustlsConnect;

use super::{Bound, Cause, Fault};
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
}

/// A value sent as text, which PostgreSQL reads as the type the query needs.
#[derive(Debug)]
struct Text(Option<String>);

impl ToSql for Text {
    fn to_sql(
        &self,
        _: &Type,
        out: &mut BytesMut,
    ) -> Result<IsNull, Box<dyn std::error::Error + Sync + Send>> {
        match &self.0 {
            Some(text) => {
                out.extend_from_slice(text.as_bytes());
                Ok(IsNull::No)
            }
            None => Ok(IsNull::Yes),
        }
    }

    fn accepts(_: &Type) -> bool {
        true
    }

    fn encode_format(&self, _: &Type) -> Format {
        Format::Text
    }

    to_sql_checked!();
}

fn fault(error: tokio_postgres::Error) -> Fault {
    // Class 22 is a value that the database cannot read as its type.
    let cause = match error.code() {
        Some(code) if code.code().starts_with("22") => Cause::BadData,
        _ => Cause::Source,
    };
    // No code is a lost connection. The classes are a broken connection, a full
    // server, a shutdown, and two transactions in each other's way.
    let passing = error.code().is_none_or(|code| {
        ["08", "53", "57", "40"]
            .iter()
            .any(|class| code.code().starts_with(class))
    });
    Fault {
        cause,
        detail: said(error),
        passing: passing && cause == Cause::Source,
    }
}

/// One read-only transaction, which sees the data at one moment.
pub(crate) struct Session {
    client: Client,
}

impl Session {
    pub(crate) async fn start(client: Client, limits: Limits) -> Result<Self, Fault> {
        client
            .batch_execute(&format!(
                "begin isolation level repeatable read read only; set local statement_timeout = {}",
                limits.timeout.as_millis()
            ))
            .await
            .map_err(fault)?;
        Ok(Self { client })
    }

    pub(super) async fn rows(
        &mut self,
        query: &str,
        values: &[Bound],
        most: usize,
    ) -> Result<Vec<String>, Fault> {
        let bound: Vec<Text> = values
            .iter()
            .map(|value| {
                Text(match value {
                    Bound::Null => None,
                    Bound::Bool(b) => Some(b.to_string()),
                    Bound::Number(text) | Bound::Text(text) => Some(text.clone()),
                })
            })
            .collect();
        let bound: Vec<&(dyn ToSql + Sync)> =
            bound.iter().map(|b| b as &(dyn ToSql + Sync)).collect();
        // Wrapping it allows one SELECT only, and lets the database write the
        // JSON, so that exact numbers keep their digits.
        let wrapped = format!(
            "select row_to_json(found_row)::text from (\n{query}\n) as found_row limit {most}"
        );
        let found = self.client.query(&wrapped, &bound).await.map_err(fault)?;
        Ok(found.iter().map(|row| row.get(0)).collect())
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
        let read = async |query: &str, limits: Limits| {
            let client = database.connect(password).await.map_err(Fault::passing)?;
            let mut session = Session::start(client, limits).await?;
            session.rows(query, &[], limits.rows + 1).await
        };
        let found = read("select n, 'x' as t from generate_series(1, 5) n", limits)
            .await
            .unwrap();
        assert_eq!(found.len(), 3);
        for refused in [
            "create table ts_connect_no (a int)",
            "select 1; drop table if exists x",
            "select pg_sleep(30)::text",
        ] {
            let limits = Limits {
                rows: 2,
                timeout: Duration::from_millis(500),
            };
            assert!(read(refused, limits).await.is_err(), "{refused}");
        }
    }
}
