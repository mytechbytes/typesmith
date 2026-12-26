//! Saved connections to data: what they are, and fetching from them.
//!
//! A connection never holds its password or token. That is kept apart, and
//! given to [`fetch`] when it is needed.

mod db;
mod delimited;
pub mod report;
mod rest;
mod run;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The most a file or a web address may send.
const MAX_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Connection {
    pub name: String,
    #[serde(flatten)]
    pub source: Source,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Source {
    /// A JSON file, or JSON typed into the connection when `path` is empty.
    Json {
        #[serde(default)]
        path: String,
        #[serde(default)]
        text: String,
    },
    Csv {
        path: String,
        #[serde(default = "comma")]
        delimiter: String,
        /// The first row names the columns.
        #[serde(default = "yes")]
        header: bool,
        /// Values written as plain numbers are read as numbers.
        #[serde(default = "yes")]
        numbers: bool,
    },
    Rest(rest::Rest),
    Postgres(db::Postgres),
    /// MySQL, or MariaDB.
    Mysql(db::Server),
    /// Microsoft SQL Server.
    Sqlserver(db::Server),
    Sqlite(db::Sqlite),
    Mongodb(db::Mongo),
    Oracle(db::Server),
}

pub use db::{Mongo, Postgres, Server, Sqlite};
pub use report::{Definition, Report};
pub use rest::at;
pub use rest::{Auth, Rest};
pub use run::{Error, ErrorKind, Origin, TIMEOUT, gather};

fn comma() -> String {
    ",".into()
}

fn yes() -> bool {
    true
}

impl Source {
    /// Whether it signs in with a password or token.
    pub fn takes_secret(&self) -> bool {
        match self {
            Source::Rest(rest) => rest.auth != Auth::None,
            Source::Postgres(_) | Source::Mysql(_) | Source::Sqlserver(_) | Source::Oracle(_) => {
                true
            }
            Source::Mongodb(mongo) => !mongo.user.is_empty(),
            _ => false,
        }
    }

    /// Where the secret is sent. A saved secret is only for the place it was
    /// saved with.
    pub fn destination(&self) -> Option<String> {
        match self {
            Source::Rest(rest) => Some(format!("{}\n{:?}", rest.url.trim(), rest.auth)),
            Source::Postgres(p) => Some(format!("{}\n{}\n{}\n{}", p.host, p.port, p.user, p.tls)),
            Source::Mysql(s) | Source::Sqlserver(s) | Source::Oracle(s) => {
                Some(format!("{}\n{}\n{}\n{}", s.host, s.port, s.user, s.tls))
            }
            Source::Mongodb(m) => Some(format!(
                "{}\n{}\n{}\n{}\n{}",
                m.host, m.port, m.user, m.tls, m.srv
            )),
            _ => None,
        }
    }

    /// Whether data is asked for with a query.
    pub fn takes_query(&self) -> bool {
        matches!(
            self,
            Source::Postgres(_)
                | Source::Mysql(_)
                | Source::Sqlserver(_)
                | Source::Sqlite(_)
                | Source::Mongodb(_)
                | Source::Oracle(_)
        )
    }
}

/// What was read.
#[derive(Debug, PartialEq)]
pub struct Data {
    pub value: Value,
    /// Rows beyond the limit were left out.
    pub truncated: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub rows: usize,
    pub timeout: Duration,
}

/// A name a connection can have: it is written in reports.
pub fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn read(path: &str) -> Result<String, String> {
    if path.trim().is_empty() {
        return Err("Choose a file.".into());
    }
    let path = Path::new(path);
    let failed = |e: std::io::Error| format!("Could not read {}: {e}", path.display());
    let size = std::fs::metadata(path).map_err(failed)?.len();
    if size > MAX_BYTES {
        return Err(format!("{} is larger than 10 MB.", path.display()));
    }
    std::fs::read_to_string(path).map_err(failed)
}

fn json(text: &str) -> Result<Value, String> {
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("That is not valid JSON: {e}"))
}

/// Cuts a list to the row limit. Anything else is given whole.
fn limited(mut value: Value, rows: usize) -> Data {
    let truncated = match &mut value {
        Value::Array(list) if list.len() > rows => {
            list.truncate(rows);
            true
        }
        _ => false,
    };
    Data { value, truncated }
}

/// Reads a connection's data. `query` is for a database.
pub async fn fetch(
    source: &Source,
    secret: Option<&str>,
    query: &str,
    limits: Limits,
) -> Result<Data, String> {
    let work = async {
        let value = match source {
            Source::Json { path, text } if path.trim().is_empty() => json(text)?,
            Source::Json { path, .. } => json(&read(path)?)?,
            Source::Csv {
                path,
                delimiter,
                header,
                numbers,
            } => delimited::rows(&read(path)?, delimiter, *header, *numbers)?,
            Source::Rest(rest) => rest.fetch(secret).await?,
            _ => return rows(source, secret, query, limits).await,
        };
        Ok(limited(value, limits.rows))
    };
    tokio::time::timeout(limits.timeout, work)
        .await
        .map_err(|_| "It took too long to answer.".to_owned())?
}

/// The rows of one query of a database.
async fn rows(
    source: &Source,
    secret: Option<&str>,
    query: &str,
    limits: Limits,
) -> Result<Data, String> {
    if query.trim().is_empty() {
        return Err(match source {
            Source::Mongodb(_) => {
                r#"Write a pipeline, such as {"collection": "invoices", "pipeline": []}"#
            }
            _ => "Write a query, such as select * from invoices",
        }
        .into());
    }
    let failed = |fault: db::Fault| fault.detail;
    let mut session = db::Session::open(source, secret, limits)
        .await
        .map_err(failed)?;
    let (query, sources) = session.prepared(query)?;
    if !sources.is_empty() {
        return Err("A query tried here takes no :name values.".into());
    }
    // One row more than the limit, to know there were more.
    let found = session
        .rows(&query, &[], limits.rows.saturating_add(1))
        .await
        .map_err(failed)?;
    session.close().await;
    let rows = found
        .iter()
        .map(|row| json(row))
        .collect::<Result<_, _>>()?;
    Ok(limited(Value::Array(rows), limits.rows))
}

/// Connects without reading anything of the user's.
pub async fn test(source: &Source, secret: Option<&str>, limits: Limits) -> Result<(), String> {
    if source.takes_query() {
        // Opening a session signs in, which is what is being tried.
        let opened =
            tokio::time::timeout(limits.timeout, db::Session::open(source, secret, limits))
                .await
                .map_err(|_| "It took too long to answer.".to_owned())?;
        opened.map_err(|fault| fault.detail)?.close().await;
        return Ok(());
    }
    fetch(source, secret, "", limits).await.map(drop)
}

/// Extra headers of a web request, by name.
pub type Headers = BTreeMap<String, String>;

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        rows: 2,
        timeout: Duration::from_secs(5),
    };

    async fn value(source: &Source) -> Result<Data, String> {
        fetch(source, None, "", LIMITS).await
    }

    #[tokio::test]
    async fn json_and_csv_are_read_from_files_and_cut_to_the_limit() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("items.csv");
        std::fs::write(
            &file,
            "\u{feff}name;qty;hsn\nPen;2;0090\nPad;1.5;4820\nInk;3;1\n",
        )
        .unwrap();
        let csv = Source::Csv {
            path: file.to_string_lossy().into_owned(),
            delimiter: ";".into(),
            header: true,
            numbers: true,
        };
        let data = value(&csv).await.unwrap();
        assert!(data.truncated);
        assert_eq!(
            data.value.to_string(),
            r#"[{"name":"Pen","qty":2,"hsn":"0090"},{"name":"Pad","qty":1.5,"hsn":4820}]"#
        );

        let typed = Source::Json {
            path: String::new(),
            text: r#"{"b":1,"a":[1,2,3]}"#.into(),
        };
        let data = value(&typed).await.unwrap();
        assert_eq!(data.value.to_string(), r#"{"b":1,"a":[1,2,3]}"#);
        assert!(!data.truncated);

        let missing = Source::Json {
            path: folder
                .path()
                .join("none.json")
                .to_string_lossy()
                .into_owned(),
            text: String::new(),
        };
        assert!(value(&missing).await.unwrap_err().starts_with("Could not"));
    }

    #[test]
    fn a_saved_connection_reads_back_without_a_secret_in_it() {
        let saved = r#"{"name":"billing","type":"postgres","host":"db","database":"b","user":"r"}"#;
        let connection: Connection = serde_json::from_str(saved).unwrap();
        assert!(connection.source.takes_secret() && connection.source.takes_query());
        let written = serde_json::to_string(&connection).unwrap();
        assert!(written.contains(r#""port":5432"#) && written.contains(r#""tls":true"#));
        assert!(!written.contains("password"));
        assert!(is_name("billing-1") && !is_name("a b") && !is_name(""));
    }
}
