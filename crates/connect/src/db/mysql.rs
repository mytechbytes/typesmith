//! Rows from a MySQL or MariaDB database.

use mysql_async::consts::{ColumnFlags, ColumnType};
use mysql_async::prelude::Queryable;
use mysql_async::{Column, Conn, OptsBuilder, Params, SslOpts, Value};

use super::{Bound, Cause, Fault, Server, asks, float, hex, object, text};
use crate::Limits;

/// The character set of a column that holds bytes rather than text.
const BINARY: u16 = 63;

fn fault(error: mysql_async::Error) -> Fault {
    match error {
        mysql_async::Error::Server(said) => Fault {
            cause: match said.state.starts_with("22") {
                true => Cause::BadData,
                false => Cause::Source,
            },
            passing: said.state.starts_with("08") || said.state.starts_with("40"),
            detail: said.message,
        },
        mysql_async::Error::Io(error) => Fault::passing(error.to_string()),
        other => Fault::source(other.to_string()),
    }
}

/// One read-only transaction, which sees the data at one moment.
pub(crate) struct Session {
    conn: Conn,
}

impl Session {
    pub(super) async fn open(
        server: &Server,
        secret: Option<&str>,
        limits: Limits,
    ) -> Result<Self, Fault> {
        server.check()?;
        let port = match server.port {
            0 => 3306,
            port => port,
        };
        let tls = server.tls.then(|| {
            // Two providers are built in, so the driver cannot pick one itself.
            // This fails only when one is already chosen.
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
            let mut trusted: Vec<_> = rustls_native_certs::load_native_certs()
                .certs
                .into_iter()
                .map(|cert| cert.as_ref().to_vec().into())
                .collect();
            if !server.ca_file.trim().is_empty() {
                trusted.push(std::path::PathBuf::from(server.ca_file.trim()).into());
            }
            SslOpts::default().with_root_certs(trusted)
        });
        let options = OptsBuilder::default()
            .ip_or_hostname(server.host.trim().to_owned())
            .tcp_port(port)
            .db_name(Some(server.database.trim().to_owned()))
            .user(Some(server.user.clone()))
            .pass(secret.map(str::to_owned))
            .prefer_socket(false)
            .ssl_opts(tls);
        let mut conn = Conn::new(options)
            .await
            .map_err(|e| Fault::passing(format!("Could not connect: {}", fault(e).detail)))?;
        // MariaDB names this setting differently, and does without it.
        let _ = conn
            .query_drop(format!(
                "set session max_execution_time = {}",
                limits.timeout.as_millis()
            ))
            .await;
        for start in [
            "set session transaction isolation level repeatable read",
            "start transaction with consistent snapshot, read only",
        ] {
            conn.query_drop(start).await.map_err(fault)?;
        }
        Ok(Self { conn })
    }

    pub(super) async fn rows(
        &mut self,
        query: &str,
        values: &[Bound],
        most: usize,
    ) -> Result<Vec<String>, Fault> {
        asks(query)?;
        let values: Vec<Value> = values
            .iter()
            .map(|value| match value {
                Bound::Null => Value::NULL,
                Bound::Bool(b) => Value::Int(i64::from(*b)),
                Bound::Number(n) => n
                    .parse()
                    .map_or_else(|_| Value::Bytes(n.clone().into()), Value::Int),
                Bound::Text(t) => Value::Bytes(t.clone().into()),
            })
            .collect();
        let params = match values.is_empty() {
            true => Params::Empty,
            false => Params::Positional(values),
        };
        let mut result = self.conn.exec_iter(query, params).await.map_err(fault)?;
        let columns = result
            .columns()
            .ok_or_else(|| Fault::source("It gave no rows."))?;
        let mut rows = Vec::new();
        while rows.len() < most {
            let Some(row) = result.next().await.map_err(fault)? else {
                break;
            };
            rows.push(object(columns.iter().zip(row.unwrap()).map(
                |(column, value)| (column.name_str().into_owned(), json(column, value)),
            ))?);
        }
        result.drop_result().await.map_err(fault)?;
        Ok(rows)
    }

    pub(super) async fn close(mut self) {
        let _ = self.conn.query_drop("rollback").await;
        let _ = self.conn.disconnect().await;
    }
}

/// A value as JSON. Exact numbers keep their digits.
fn json(column: &Column, value: Value) -> String {
    use ColumnType::*;
    let kind = column.column_type();
    match value {
        Value::NULL => "null".into(),
        Value::Int(n) => n.to_string(),
        Value::UInt(n) => n.to_string(),
        Value::Float(n) => match n.is_finite() {
            true => n.to_string(),
            false => "null".into(),
        },
        Value::Double(n) => float(n),
        Value::Date(year, month, day, hour, minute, second, micro) => {
            let date = format!("{year:04}-{month:02}-{day:02}");
            if kind == MYSQL_TYPE_DATE {
                return text(&date);
            }
            let mut time = format!("{date}T{hour:02}:{minute:02}:{second:02}");
            if micro > 0 {
                time += &format!(".{micro:06}");
            }
            text(&time)
        }
        Value::Time(negative, days, hours, minutes, seconds, micro) => {
            let sign = if negative { "-" } else { "" };
            let hours = days * 24 + u32::from(hours);
            let mut time = format!("{sign}{hours:02}:{minutes:02}:{seconds:02}");
            if micro > 0 {
                time += &format!(".{micro:06}");
            }
            text(&time)
        }
        Value::Bytes(bytes) => {
            let written = String::from_utf8_lossy(&bytes);
            match kind {
                MYSQL_TYPE_DECIMAL | MYSQL_TYPE_NEWDECIMAL => written.into_owned(),
                MYSQL_TYPE_JSON if serde_json::from_str::<serde_json::Value>(&written).is_ok() => {
                    written.into_owned()
                }
                MYSQL_TYPE_BIT => bytes
                    .iter()
                    .fold(0u64, |n, byte| n << 8 | u64::from(*byte))
                    .to_string(),
                _ if column.character_set() == BINARY
                    && column.flags().contains(ColumnFlags::BINARY_FLAG) =>
                {
                    text(&hex(&bytes))
                }
                _ => text(&written),
            }
        }
    }
}
