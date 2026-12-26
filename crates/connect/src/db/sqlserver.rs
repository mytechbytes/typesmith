//! Rows from a Microsoft SQL Server database.
//!
//! SQL Server has no read-only transaction. A report is read inside one that is
//! always rolled back, and should sign in as a user that can only read.

use tiberius::{AuthMethod, Client, ColumnData, Config, EncryptionLevel, FromSql, ToSql};
use tokio::net::TcpStream;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};

use super::{Bound, Cause, Fault, Server, asks, float, hex, object, text};
use crate::Limits;

type Connected = Client<Compat<TcpStream>>;

fn fault(error: tiberius::error::Error) -> Fault {
    use tiberius::error::Error;
    match error {
        Error::Server(said) => Fault {
            // A value that could not be converted to its column's type.
            cause: match said.code() {
                241 | 242 | 245 | 295 | 8114 => Cause::BadData,
                _ => Cause::Source,
            },
            // A deadlock, or a busy or starting server.
            passing: matches!(said.code(), 1205 | 40197 | 40501 | 40613),
            detail: said.message().to_owned(),
        },
        Error::Io { message, .. } => Fault::passing(message),
        other => Fault::source(other.to_string()),
    }
}

async fn connect(config: Config) -> Result<Connected, tiberius::error::Error> {
    let tcp = TcpStream::connect(config.get_addr()).await?;
    tcp.set_nodelay(true)?;
    Client::connect(config, tcp.compat_write()).await
}

pub(crate) struct Session {
    client: Connected,
}

impl Session {
    pub(super) async fn open(
        server: &Server,
        secret: Option<&str>,
        _: Limits,
    ) -> Result<Self, Fault> {
        server.check()?;
        let mut config = Config::new();
        config.host(server.host.trim());
        config.port(match server.port {
            0 => 1433,
            port => port,
        });
        config.database(server.database.trim());
        config.authentication(AuthMethod::sql_server(&server.user, secret.unwrap_or("")));
        config.encryption(match server.tls {
            true => EncryptionLevel::Required,
            false => EncryptionLevel::NotSupported,
        });
        if server.tls && !server.ca_file.trim().is_empty() {
            config.trust_cert_ca(server.ca_file.trim());
        }
        // The driver goes on to suggest settings that are not offered here.
        let failed = |e| {
            let said = fault(e).detail;
            let said = said.split(". To connect anyway").next().unwrap_or(&said);
            Fault::passing(format!("Could not connect: {said}"))
        };
        let client = match connect(config.clone()).await {
            // Azure sends some clients on to another address.
            Err(tiberius::error::Error::Routing { host, port }) => {
                config.host(host);
                config.port(port);
                connect(config).await.map_err(failed)?
            }
            found => found.map_err(failed)?,
        };
        let mut session = Self { client };
        session
            .run("set transaction isolation level repeatable read; begin transaction")
            .await?;
        Ok(session)
    }

    async fn run(&mut self, sql: &str) -> Result<(), Fault> {
        self.client
            .simple_query(sql)
            .await
            .map_err(fault)?
            .into_results()
            .await
            .map_err(fault)?;
        Ok(())
    }

    pub(super) async fn rows(
        &mut self,
        query: &str,
        values: &[Bound],
        most: usize,
    ) -> Result<Vec<String>, Fault> {
        asks(query)?;
        self.run(&format!("set rowcount {most}")).await?;
        let values: Vec<Box<dyn ToSql>> = values
            .iter()
            .map(|value| -> Box<dyn ToSql> {
                match value {
                    Bound::Null => Box::new(Option::<String>::None),
                    Bound::Bool(b) => Box::new(*b),
                    Bound::Number(n) => match n.parse::<i64>() {
                        Ok(n) => Box::new(n),
                        Err(_) => Box::new(n.clone()),
                    },
                    Bound::Text(t) => Box::new(t.clone()),
                }
            })
            .collect();
        let values: Vec<&dyn ToSql> = values.iter().map(AsRef::as_ref).collect();
        let mut results = self
            .client
            .query(query, &values)
            .await
            .map_err(fault)?
            .into_results()
            .await
            .map_err(fault)?;
        if results.len() > 1 {
            return Err(Fault::source("Write one SELECT in each file."));
        }
        results
            .pop()
            .unwrap_or_default()
            .into_iter()
            .map(|row| {
                let names: Vec<String> =
                    row.columns().iter().map(|c| c.name().to_owned()).collect();
                let values = row.into_iter().map(json).collect::<Result<Vec<_>, _>>()?;
                object(names.into_iter().zip(values))
            })
            .collect()
    }

    pub(super) async fn close(mut self) {
        let _ = self.run("if @@trancount > 0 rollback").await;
        let _ = self.client.close().await;
    }
}

/// A value as JSON. Exact numbers keep their digits.
fn json(value: ColumnData<'static>) -> Result<String, Fault> {
    let null = || "null".to_owned();
    Ok(match &value {
        ColumnData::U8(n) => n.map_or_else(null, |n| n.to_string()),
        ColumnData::I16(n) => n.map_or_else(null, |n| n.to_string()),
        ColumnData::I32(n) => n.map_or_else(null, |n| n.to_string()),
        ColumnData::I64(n) => n.map_or_else(null, |n| n.to_string()),
        ColumnData::F32(n) => n.map_or_else(null, |n| match n.is_finite() {
            true => n.to_string(),
            false => null(),
        }),
        ColumnData::F64(n) => n.map_or_else(null, float),
        ColumnData::Bit(b) => b.map_or_else(null, |b| b.to_string()),
        ColumnData::String(s) => s.as_deref().map_or_else(null, text),
        ColumnData::Guid(g) => g.map_or_else(null, |g| text(&g.to_string())),
        ColumnData::Binary(b) => b.as_deref().map_or_else(null, |b| text(&hex(b))),
        ColumnData::Numeric(n) => n.map_or_else(null, |n| decimal(n.value(), n.scale())),
        ColumnData::Xml(x) => x.as_deref().map_or_else(null, |x| text(x.as_ref())),
        ColumnData::DateTime(_) | ColumnData::SmallDateTime(_) | ColumnData::DateTime2(_) => {
            chrono::NaiveDateTime::from_sql(&value)
                .map_err(fault)?
                .map_or_else(null, |t| {
                    text(&t.format("%Y-%m-%dT%H:%M:%S%.f").to_string())
                })
        }
        ColumnData::Date(_) => chrono::NaiveDate::from_sql(&value)
            .map_err(fault)?
            .map_or_else(null, |d| text(&d.to_string())),
        ColumnData::Time(_) => chrono::NaiveTime::from_sql(&value)
            .map_err(fault)?
            .map_or_else(null, |t| text(&t.to_string())),
        ColumnData::DateTimeOffset(_) => chrono::DateTime::<chrono::FixedOffset>::from_sql(&value)
            .map_err(fault)?
            .map_or_else(null, |t| text(&t.to_rfc3339())),
    })
}

/// `value` with its last `scale` digits after the point.
fn decimal(value: i128, scale: u8) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let digits = format!(
        "{:0>width$}",
        value.unsigned_abs(),
        width = usize::from(scale) + 1
    );
    let (whole, part) = digits.split_at(digits.len() - usize::from(scale));
    match part.is_empty() {
        true => format!("{sign}{whole}"),
        false => format!("{sign}{whole}.{part}"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_decimal_keeps_its_places() {
        use super::decimal;
        assert_eq!(decimal(150, 2), "1.50");
        assert_eq!(decimal(-5, 3), "-0.005");
        assert_eq!(decimal(42, 0), "42");
    }
}
