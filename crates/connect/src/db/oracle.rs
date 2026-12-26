//! Rows from an Oracle Database, 12 or later, with Oracle's own Rust driver.
//! No Oracle client software is needed.

use std::path::Path;
use std::sync::Arc;

use oracledb::{
    Config, Connection, ErrorKind, JsonValue, OracleIntervalDS, OracleIntervalYM, OracleNumber,
    OracleTimestamp, Row,
};

use super::{Bound, Cause, Fault, Server, asks, blocking, float, hex, object, text};
use crate::Limits;

fn fault(error: oracledb::Error) -> Fault {
    if let ErrorKind::UnsupportedDbType(kind) = error.kind() {
        return Fault::source(format!(
            "A column of type {} cannot be read. Convert it with to_char.",
            kind.name().trim_start_matches("DB_TYPE_")
        ));
    }
    let code = error.db_error_code();
    Fault {
        cause: match code {
            // Values that cannot be read as a number or a date.
            Some(1722 | 1830..=1867 | 6502) => Cause::BadData,
            _ => Cause::Source,
        },
        // A deadlock, a busy resource, or a lost or starting database.
        passing: matches!(
            code,
            Some(54 | 60 | 1033 | 1089 | 3113 | 3114 | 12514 | 12541)
        ) || matches!(
            error.kind(),
            ErrorKind::CallTimeoutExceeded | ErrorKind::DeadConnection
        ),
        detail: error.to_string(),
    }
}

/// The address as the driver reads it. Only plain names go into it.
fn address(server: &Server) -> Result<String, Fault> {
    let (host, service) = (server.host.trim(), server.database.trim());
    let plain = |text: &str, also: &str| {
        text.chars()
            .all(|c| c.is_ascii_alphanumeric() || also.contains(c))
    };
    if !plain(host, ".-_:[]") || !plain(service, ".-_$#") {
        return Err(Fault::source(
            "Give the host's and the service's names only.",
        ));
    }
    let (protocol, usual) = match server.tls {
        true => ("tcps", 2484),
        false => ("tcp", 1521),
    };
    let port = match server.port {
        0 => usual,
        port => port,
    };
    Ok(format!("{protocol}://{host}:{port}/{service}"))
}

/// The folder of a wallet, which is how this driver takes certificates.
fn wallet(file: &str) -> Result<String, Fault> {
    let path = Path::new(file);
    match path.file_name().and_then(|n| n.to_str()) {
        Some("ewallet.pem") => Ok(path
            .parent()
            .map_or_else(|| ".".into(), |p| p.to_string_lossy().into_owned())),
        _ => Err(Fault::source(
            "For Oracle, the certificate file must be named ewallet.pem.",
        )),
    }
}

/// One read-only transaction, which sees the data at one moment.
pub(crate) struct Session {
    conn: Arc<Connection>,
}

impl Session {
    pub(super) async fn open(
        server: &Server,
        secret: Option<&str>,
        limits: Limits,
    ) -> Result<Self, Fault> {
        server.check()?;
        let address = address(server)?;
        let folder = match server.ca_file.trim() {
            file if server.tls && !file.is_empty() => Some(wallet(file)?),
            _ => None,
        };
        let (user, password) = (server.user.clone(), secret.unwrap_or("").to_owned());
        blocking(move || {
            let mut config = Config::default()
                .set_connect_string(&address)
                .map_err(fault)?
                .set_credentials(&user, &password)
                .set_transport_connect_timeout(Some(limits.timeout));
            if let Some(folder) = folder {
                config = config.set_wallet_location(folder);
            }
            let failed = |e| Fault::passing(format!("Could not connect: {}", fault(e).detail));
            let conn = oracledb::connect(config).map_err(failed)?;
            conn.set_call_timeout(Some(limits.timeout)).map_err(fault)?;
            conn.execute("set transaction read only", &[])
                .map_err(fault)?;
            Ok(Self {
                conn: Arc::new(conn),
            })
        })
        .await
    }

    pub(super) async fn rows(
        &mut self,
        query: &str,
        values: &[Bound],
        most: usize,
    ) -> Result<Vec<String>, Fault> {
        asks(query)?;
        let (conn, query, values) = (self.conn.clone(), query.to_owned(), values.to_vec());
        blocking(move || {
            let values: Vec<Box<dyn oracledb::ToDbValue>> = values.into_iter().map(bound).collect();
            let values: Vec<&dyn oracledb::ToDbValue> = values.iter().map(AsRef::as_ref).collect();
            let mut found = conn.query(&query, &values).map_err(fault)?;
            let mut rows = Vec::new();
            while rows.len() < most {
                let Some(row) = found.next() else {
                    break;
                };
                rows.push(read(&row.map_err(fault)?)?);
            }
            Ok(rows)
        })
        .await
    }

    pub(super) async fn close(self) {
        let conn = self.conn;
        let _ = blocking(move || conn.rollback().map_err(fault)).await;
    }
}

fn bound(value: Bound) -> Box<dyn oracledb::ToDbValue> {
    match value {
        Bound::Null => Box::new(Option::<String>::None),
        Bound::Bool(b) => Box::new(i64::from(b)),
        Bound::Number(n) => match n.parse::<OracleNumber>() {
            Ok(number) => Box::new(number),
            Err(_) => Box::new(n),
        },
        Bound::Text(t) => Box::new(t),
    }
}

/// Oracle writes unquoted names in capitals; a report reads them in small
/// letters, as written. A quoted name with a small letter is left.
fn named(column: &str) -> String {
    match column.chars().any(char::is_lowercase) {
        true => column.to_owned(),
        false => column.to_lowercase(),
    }
}

fn read(row: &Row) -> Result<String, Fault> {
    let mut columns = Vec::new();
    for (i, column) in row.columns().iter().enumerate() {
        let kind = column.db_type().name();
        let value = match kind {
            // Exact numbers keep their digits.
            "DB_TYPE_NUMBER" => row
                .get::<Option<String>>(i)
                .map_err(fault)?
                .map(|n| number(&n)),
            "DB_TYPE_BINARY_FLOAT" => row
                .get::<Option<f32>>(i)
                .map_err(fault)?
                .map(|n| float(n.into())),
            "DB_TYPE_BINARY_DOUBLE" => row.get::<Option<f64>>(i).map_err(fault)?.map(float),
            "DB_TYPE_BOOLEAN" => row
                .get::<Option<bool>>(i)
                .map_err(fault)?
                .map(|b| b.to_string()),
            "DB_TYPE_DATE"
            | "DB_TYPE_TIMESTAMP"
            | "DB_TYPE_TIMESTAMP_TZ"
            | "DB_TYPE_TIMESTAMP_LTZ" => {
                row.get::<Option<OracleTimestamp>>(i)
                    .map_err(fault)?
                    .map(|at| {
                        // The driver gives a time with a zone as universal time.
                        let zone = if kind == "DB_TYPE_TIMESTAMP_TZ" {
                            "Z"
                        } else {
                            ""
                        };
                        text(&(moment(&at, kind == "DB_TYPE_DATE") + zone))
                    })
            }
            "DB_TYPE_INTERVAL_DS" => row
                .get::<Option<OracleIntervalDS>>(i)
                .map_err(fault)?
                .map(|v| text(&v.to_string())),
            "DB_TYPE_INTERVAL_YM" => row
                .get::<Option<OracleIntervalYM>>(i)
                .map_err(fault)?
                .map(|v| text(&v.to_string())),
            "DB_TYPE_RAW" | "DB_TYPE_LONG_RAW" => row
                .get::<Option<Vec<u8>>>(i)
                .map_err(fault)?
                .map(|b| text(&hex(&b))),
            "DB_TYPE_JSON" => row.get::<Option<JsonValue>>(i).map_err(fault)?.map(json),
            _ => row
                .get::<Option<String>>(i)
                .map_err(|_| {
                    Fault::source(format!(
                        "The column {} has a type that cannot be read. Convert it with to_char.",
                        named(column.name())
                    ))
                })?
                .map(|s| text(&s)),
        };
        columns.push((named(column.name()), value.unwrap_or_else(|| "null".into())));
    }
    object(columns)
}

/// A number as JSON takes it, which wants a digit before the point.
fn number(written: &str) -> String {
    match written.strip_prefix('-') {
        Some(rest) if rest.starts_with('.') => format!("-0{rest}"),
        None if written.starts_with('.') => format!("0{written}"),
        _ => written.to_owned(),
    }
}

/// `2026-12-26`, with the time when there is one.
fn moment(at: &OracleTimestamp, date: bool) -> String {
    let day = format!("{:04}-{:02}-{:02}", at.year(), at.month(), at.day());
    let midnight = (at.hour(), at.minute(), at.second(), at.nanoseconds()) == (0, 0, 0, 0);
    if date && midnight {
        return day;
    }
    let mut out = format!(
        "{day}T{:02}:{:02}:{:02}",
        at.hour(),
        at.minute(),
        at.second()
    );
    if at.nanoseconds() > 0 {
        let part = format!("{:09}", at.nanoseconds());
        out.push('.');
        out.push_str(part.trim_end_matches('0'));
    }
    out
}

fn json(value: JsonValue) -> String {
    match value {
        JsonValue::Null => "null".into(),
        JsonValue::Boolean(b) => b.to_string(),
        JsonValue::Number(n) => number(&n.to_string()),
        JsonValue::BinaryDouble(n) => float(n),
        JsonValue::BinaryFloat(n) => float(n.into()),
        JsonValue::Timestamp(at) => text(&moment(&at, false)),
        JsonValue::Raw(bytes) | JsonValue::JsonId(bytes) => text(&hex(&bytes)),
        JsonValue::String(s) => text(&s),
        JsonValue::JsonArray(list) => {
            let items: Vec<String> = list.into_iter().map(json).collect();
            format!("[{}]", items.join(","))
        }
        JsonValue::JsonObject(fields) => {
            // The driver keeps no order for the names, so they are sorted.
            let mut fields: Vec<_> = fields.into_iter().collect();
            fields.sort_by(|a, b| a.0.cmp(&b.0));
            let fields: Vec<String> = fields
                .into_iter()
                .map(|(name, value)| format!("{}:{}", text(&name), json(value)))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        JsonValue::IntervalDS(v) => text(&v.to_string()),
        JsonValue::IntervalYM(v) => text(&v.to_string()),
        JsonValue::Vector(_) => "null".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(tls: bool, port: u16) -> Server {
        Server {
            host: "db.example".into(),
            port,
            database: "freepdb1".into(),
            user: "r".into(),
            tls,
            ca_file: String::new(),
        }
    }

    #[test]
    fn an_address_takes_plain_names_only() {
        assert_eq!(
            address(&server(false, 0)).unwrap(),
            "tcp://db.example:1521/freepdb1"
        );
        assert_eq!(
            address(&server(true, 0)).unwrap(),
            "tcps://db.example:2484/freepdb1"
        );
        let mut odd = server(false, 0);
        odd.database = "x?wallet_location=/tmp".into();
        assert!(address(&odd).is_err());
        assert_eq!(named("INVOICE_NO"), "invoice_no");
        assert_eq!(named("Total"), "Total");
        assert_eq!(number("-.5"), "-0.5");
        assert!(wallet("/a/ca.pem").is_err());
        assert_eq!(wallet("/a/ewallet.pem").unwrap(), "/a");
    }
}
