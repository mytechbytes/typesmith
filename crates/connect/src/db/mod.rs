//! Databases. Each one reads with a single session: the queries of a report see
//! the data through it, and nothing they do is kept.

mod mongo;
mod mysql;
mod oracle;
mod postgres;
mod sqlite;
mod sqlserver;

use std::fmt::Write as _;

use crate::report::{self, Dialect};
use crate::{Limits, Source};

pub use mongo::Mongo;
pub use postgres::Postgres;
pub use sqlite::Sqlite;

/// Where a database server is, and who reads it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Server {
    pub host: String,
    /// Zero for the database's usual port.
    #[serde(default)]
    pub port: u16,
    pub database: String,
    pub user: String,
    /// Encrypt, and check the server's certificate.
    #[serde(default = "crate::yes")]
    pub tls: bool,
    /// A certificate file to trust besides the system's.
    #[serde(default)]
    pub ca_file: String,
}

impl Server {
    fn check(&self) -> Result<(), Fault> {
        match self.host.trim().is_empty() || self.database.trim().is_empty() || self.user.is_empty()
        {
            true => Err(Fault::source("Give the host, database and user.")),
            false => Ok(()),
        }
    }
}

/// A value for a query's `:name`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Bound {
    Null,
    Bool(bool),
    /// With the digits it was written with.
    Number(String),
    Text(String),
}

impl Bound {
    /// From a value written as JSON.
    pub(crate) fn from_json(json: &str) -> Result<Self, String> {
        Ok(match json.as_bytes().first() {
            Some(b'"') => Bound::Text(serde_json::from_str(json).map_err(|e| e.to_string())?),
            Some(b'{' | b'[') => return Err("is not a single value".into()),
            _ if json == "null" => Bound::Null,
            _ if json == "true" || json == "false" => Bound::Bool(json == "true"),
            _ => Bound::Number(json.to_owned()),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Cause {
    /// A value could not be read as the type the query needs.
    BadData,
    /// The database could not be read.
    Source,
}

/// What went wrong, in the database's own words.
#[derive(Debug)]
pub(crate) struct Fault {
    pub cause: Cause,
    pub detail: String,
    /// It may not happen again.
    pub passing: bool,
}

impl Fault {
    pub(crate) fn source(detail: impl Into<String>) -> Self {
        Self {
            cause: Cause::Source,
            detail: detail.into(),
            passing: false,
        }
    }

    pub(crate) fn passing(detail: impl Into<String>) -> Self {
        Self {
            passing: true,
            ..Self::source(detail)
        }
    }
}

/// A session on a PostgreSQL connection made from a server's settings.
pub(crate) async fn postgres_session(
    client: tokio_postgres::Client,
    limits: Limits,
) -> Result<Session, Fault> {
    Ok(Session::Postgres(
        postgres::Session::start(client, limits).await?,
    ))
}

/// Work that blocks, done off the threads that must not.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Fault> + Send + 'static,
) -> Result<T, Fault> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| Fault::source(e.to_string()))?
}

/// A query that only asks: its first word is `select` or `with`.
fn asks(sql: &str) -> Result<(), Fault> {
    let mut rest = sql;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '(');
        let end = if rest.starts_with("--") || rest.starts_with('#') {
            "\n"
        } else if rest.starts_with("/*") {
            "*/"
        } else {
            break;
        };
        rest = rest.find(end).map_or("", |at| &rest[at + end.len()..]);
    }
    let word: String = rest.chars().take_while(char::is_ascii_alphabetic).collect();
    match word.to_ascii_lowercase().as_str() {
        "select" | "with" => Ok(()),
        _ => Err(Fault::source(
            "Write a query that starts with select or with.",
        )),
    }
}

/// One row as a JSON object, from each column's name and its value as JSON.
fn object(columns: impl IntoIterator<Item = (String, String)>) -> Result<String, Fault> {
    let mut out = String::from("{");
    for (name, value) in columns {
        if name.is_empty() {
            return Err(Fault::source(
                "Name every column, such as count(*) as total.",
            ));
        }
        if out.len() > 1 {
            out.push(',');
        }
        let _ = write!(out, "{}:{value}", serde_json::Value::from(name));
    }
    out.push('}');
    Ok(out)
}

fn text(value: &str) -> String {
    serde_json::Value::from(value).to_string()
}

fn float(value: f64) -> String {
    serde_json::Number::from_f64(value).map_or("null".into(), |n| n.to_string())
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub(crate) enum Session {
    Postgres(postgres::Session),
    Mysql(mysql::Session),
    SqlServer(Box<sqlserver::Session>),
    Sqlite(sqlite::Session),
    Mongo(mongo::Session),
    Oracle(oracle::Session),
}

impl Session {
    pub(crate) async fn open(
        source: &Source,
        secret: Option<&str>,
        limits: Limits,
    ) -> Result<Self, Fault> {
        Ok(match source {
            Source::Postgres(p) => {
                let client = p.connect(secret).await.map_err(Fault::passing)?;
                Self::Postgres(postgres::Session::start(client, limits).await?)
            }
            Source::Mysql(server) => {
                Self::Mysql(mysql::Session::open(server, secret, limits).await?)
            }
            Source::Sqlserver(server) => Self::SqlServer(Box::new(
                sqlserver::Session::open(server, secret, limits).await?,
            )),
            Source::Sqlite(file) => Self::Sqlite(sqlite::Session::open(file, limits).await?),
            Source::Oracle(server) => {
                Self::Oracle(oracle::Session::open(server, secret, limits).await?)
            }
            Source::Mongodb(mongo) => {
                Self::Mongo(mongo::Session::open(mongo, secret, limits).await?)
            }
            _ => return Err(Fault::source("This connection is not a database.")),
        })
    }

    fn dialect(&self) -> Dialect {
        match self {
            Self::Postgres(_) => Dialect::Postgres,
            Self::Mysql(_) => Dialect::Mysql,
            Self::SqlServer(_) => Dialect::SqlServer,
            Self::Sqlite(_) => Dialect::Sqlite,
            Self::Mongo(_) => Dialect::Json,
            Self::Oracle(_) => Dialect::Oracle,
        }
    }

    /// The query as this database takes it, and where each of its values comes
    /// from.
    pub(crate) fn prepared(&self, written: &str) -> Result<(String, Vec<report::Source>), String> {
        let pipeline = report::written_as(written) == Dialect::Json;
        if pipeline != (self.dialect() == Dialect::Json) {
            return Err(match pipeline {
                true => "This database takes SQL, not a pipeline.".into(),
                false => concat!(
                    "Write a pipeline for MongoDB, such as ",
                    r#"{"collection": "invoices", "pipeline": []}"#
                )
                .into(),
            });
        }
        report::placeholders(written, self.dialect())
    }

    /// The first `most` rows, each as a JSON object. `query` is what
    /// [`prepared`](Self::prepared) gave.
    pub(crate) async fn rows(
        &mut self,
        query: &str,
        values: &[Bound],
        most: usize,
    ) -> Result<Vec<String>, Fault> {
        match self {
            Self::Postgres(session) => session.rows(query, values, most).await,
            Self::Mysql(session) => session.rows(query, values, most).await,
            Self::SqlServer(session) => session.rows(query, values, most).await,
            Self::Sqlite(session) => session.rows(query, values, most).await,
            Self::Mongo(session) => session.rows(query, values, most).await,
            Self::Oracle(session) => session.rows(query, values, most).await,
        }
    }

    /// Rolls back what was read through.
    pub(crate) async fn close(self) {
        match self {
            Self::SqlServer(session) => (*session).close().await,
            Self::Mysql(session) => session.close().await,
            Self::Oracle(session) => session.close().await,
            // Dropping the connection ends the rest.
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_question_is_asked() {
        for good in [
            "select 1",
            "  -- x\n /* y */ (SELECT 1)",
            "with a as (select 1) select * from a",
        ] {
            assert!(asks(good).is_ok(), "{good}");
        }
        for bad in [
            "drop table x",
            "attach 'x' as y",
            "exec sp_who",
            "selectx",
            "/* select */ delete from t",
        ] {
            assert!(asks(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_row_keeps_its_columns_in_order() {
        let row = object([("b".into(), "1.50".into()), ("a\"".into(), text("x"))]).unwrap();
        assert_eq!(row, r#"{"b":1.50,"a\"":"x"}"#);
        assert!(object([(String::new(), "1".into())]).is_err());
    }
}
