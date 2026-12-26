//! Running a report: its parameters and entries, against one connection.
//!
//! For a database, all queries run in one read-only transaction, so that they
//! see it at the same moment. A file or web address is read once for each
//! different address the entries ask for.

use std::collections::{BTreeMap, HashMap};
use std::error::Error as _;
use std::time::Duration;

use serde_json::Value as Json;
use serde_json::value::RawValue;
use tokio_postgres::types::private::BytesMut;
use tokio_postgres::types::{Format, IsNull, ToSql, Type, to_sql_checked};
use tokio_postgres::{Client, IsolationLevel, NoTls};

use crate::report::{Query, Report, Rows, Source as From, Value};
use crate::{Limits, Source, at, fetch};

/// Where a report's connection leads.
pub enum Origin<'a> {
    /// A saved connection, and its password or token.
    Saved(&'a Source, Option<&'a str>),
    /// A database given by its address, as a server's settings file does.
    Url(&'a tokio_postgres::Config),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// The report or its connection is at fault.
    Template,
    /// A value could not be read as its type.
    BadData,
    /// An entry of one row found none.
    NoData,
    /// The source could not be read.
    Source,
    Timeout,
    TooLarge,
}

#[derive(Debug)]
pub struct Error {
    pub kind: ErrorKind,
    /// Safe to show to whoever asked.
    pub message: String,
    /// The source's own words, for its owner.
    pub detail: Option<String>,
    /// It may not happen again.
    pub passing: bool,
}

impl Error {
    fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            detail: None,
            passing: false,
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

/// One row as JSON, exactly as the database wrote it.
type Row = HashMap<String, Box<RawValue>>;

/// A column of an earlier row, as text for the next query.
fn column(row: Option<&Row>, name: &str) -> Result<Option<String>, String> {
    let Some(row) = row else {
        return Ok(None);
    };
    let raw = row
        .get(name)
        .ok_or(format!("there is no column {name}"))?
        .get();
    Ok(match raw.as_bytes().first() {
        Some(b'"') => serde_json::from_str(raw).map_err(|e| e.to_string())?,
        Some(b'{' | b'[') => return Err(format!("column {name} is not a single value")),
        _ if raw == "null" => None,
        _ => Some(raw.to_owned()),
    })
}

fn key(name: &str) -> String {
    Json::from(name).to_string()
}

/// The data as JSON text: each parameter, then each entry by name.
pub async fn gather(
    report: &Report,
    values: &[(String, Value)],
    origin: Origin<'_>,
    limits: Limits,
) -> Result<String, Error> {
    let work = async {
        let mut data: Vec<String> = values
            .iter()
            .map(|(name, value)| format!("{}:{}", key(name), value.json))
            .collect();
        let entries = match origin {
            Origin::Url(config) => {
                let (client, connection) = config
                    .connect(NoTls)
                    .await
                    .map_err(|e| failed(format!("Cannot connect to {}.", report.connection), e))?;
                tokio::spawn(connection);
                queried(report, values, client, limits).await?
            }
            Origin::Saved(Source::Postgres(postgres), secret) => {
                let client = postgres.connect(secret).await.map_err(|detail| Error {
                    kind: ErrorKind::Source,
                    message: format!("Cannot connect to {}.", report.connection),
                    detail: Some(detail),
                    passing: true,
                })?;
                queried(report, values, client, limits).await?
            }
            Origin::Saved(source, secret) => read(report, values, source, secret, limits).await?,
        };
        data.extend(entries);
        Ok(format!("{{{}}}", data.join(",")))
    };
    tokio::time::timeout(limits.timeout, work)
        .await
        .unwrap_or_else(|_| {
            Err(Error::new(
                ErrorKind::Timeout,
                "Reading the data took too long.",
            ))
        })
}

fn failed(message: String, error: tokio_postgres::Error) -> Error {
    let detail = error.as_db_error().map_or_else(
        || match error.source() {
            Some(cause) => format!("{error}: {cause}"),
            None => error.to_string(),
        },
        |e| e.message().to_owned(),
    );
    // Class 22 is a value that the database cannot read as its type.
    let kind = match error.code() {
        Some(code) if code.code().starts_with("22") => ErrorKind::BadData,
        _ => ErrorKind::Source,
    };
    // No code is a lost connection. The classes are a broken connection, a full
    // server, a shutdown, and two transactions in each other's way.
    let passing = error.code().is_none_or(|code| {
        ["08", "53", "57", "40"]
            .iter()
            .any(|class| code.code().starts_with(class))
    });
    Error {
        kind,
        message,
        detail: Some(detail),
        passing: passing && kind == ErrorKind::Source,
    }
}

/// An entry's rows as JSON, checked against how many it may have.
fn shaped(query: &Query, rows: Vec<String>) -> Result<String, Error> {
    match query.rows {
        Rows::Many => Ok(format!("[{}]", rows.join(","))),
        Rows::One => match <[String; 1]>::try_from(rows) {
            Ok([row]) => Ok(row),
            Err(rows) if rows.is_empty() => Err(Error::new(
                ErrorKind::NoData,
                format!("The query {} found nothing.", query.name),
            )),
            Err(_) => Err(Error::new(
                ErrorKind::Template,
                format!("The query {} must return one row.", query.name),
            )),
        },
    }
}

async fn queried(
    report: &Report,
    values: &[(String, Value)],
    mut client: Client,
    limits: Limits,
) -> Result<Vec<String>, Error> {
    let name = &report.connection;
    let unstarted = |e| failed(format!("Cannot read from {name}."), e);
    let transaction = client
        .build_transaction()
        .isolation_level(IsolationLevel::RepeatableRead)
        .read_only(true)
        .start()
        .await
        .map_err(unstarted)?;
    transaction
        .batch_execute(&format!(
            "set local statement_timeout = {}",
            limits.timeout.as_millis()
        ))
        .await
        .map_err(unstarted)?;

    let mut data = Vec::new();
    let mut singles: HashMap<&str, Row> = HashMap::new();
    for query in &report.queries {
        let what = || format!("The query {} failed.", query.name);
        let Some(sql) = &query.sql else {
            return Err(Error::new(
                ErrorKind::Template,
                format!("The query {} needs SQL for a database.", query.name),
            ));
        };
        let mut bound = Vec::new();
        for source in &query.sources {
            let value = match source {
                From::Param(param) => values
                    .iter()
                    .find(|(name, _)| name == param)
                    .map(|(_, value)| value.text.clone()),
                From::Column { query, column: c } => column(singles.get(query.as_str()), c)
                    .map_err(|e| Error::new(ErrorKind::Template, format!("{} {e}", what())))?,
            };
            bound.push(Text(value));
        }
        let bound: Vec<&(dyn ToSql + Sync)> =
            bound.iter().map(|b| b as &(dyn ToSql + Sync)).collect();
        // Wrapping it allows one SELECT only, and lets the database write the
        // JSON, so that exact numbers keep their digits.
        let wrapped = format!(
            "select row_to_json(report_row)::text from (\n{sql}\n) as report_row limit {}",
            limits.rows.saturating_add(1)
        );
        let found = transaction
            .query(&wrapped, &bound)
            .await
            .map_err(|e| failed(what(), e))?;
        if found.len() > limits.rows {
            return Err(Error::new(
                ErrorKind::TooLarge,
                format!("The query {} returns too many rows.", query.name),
            ));
        }
        let json = shaped(query, found.iter().map(|row| row.get(0)).collect())?;
        if query.rows == Rows::One {
            let row = serde_json::from_str(&json)
                .map_err(|e| Error::new(ErrorKind::Template, format!("{} {e}", what())))?;
            singles.insert(&query.name, row);
        }
        data.push(format!("{}:{json}", key(&query.name)));
    }
    Ok(data)
}

/// Reads the entries of a report whose connection is a file or web address.
async fn read(
    report: &Report,
    values: &[(String, Value)],
    source: &Source,
    secret: Option<&str>,
    limits: Limits,
) -> Result<Vec<String>, Error> {
    let unread = |detail: String| Error {
        kind: ErrorKind::Source,
        message: format!("Cannot read from {}.", report.connection),
        detail: Some(detail),
        passing: matches!(source, Source::Rest(_)),
    };
    let mut found: BTreeMap<String, Json> = BTreeMap::new();
    let mut data = Vec::new();
    for query in &report.queries {
        if query.sql.is_some() {
            return Err(Error::new(
                ErrorKind::Template,
                format!(
                    "The query {} has SQL, but {} is not a database.",
                    query.name, report.connection
                ),
            ));
        }
        let source = match source {
            Source::Rest(rest) => Source::Rest(rest.asking(&query.path, values).map_err(unread)?),
            other => other.clone(),
        };
        let address = serde_json::to_string(&source).map_err(|e| unread(e.to_string()))?;
        let whole = match found.get(&address) {
            Some(value) => value,
            None => {
                // One row more than the limit, to know there were too many.
                let limits = Limits {
                    rows: limits.rows.saturating_add(1),
                    ..limits
                };
                let value = fetch(&source, secret, "", limits)
                    .await
                    .map_err(unread)?
                    .value;
                found.entry(address).or_insert(value)
            }
        };
        let Some(part) = at(whole, &query.records) else {
            return Err(Error::new(
                ErrorKind::NoData,
                format!("There is nothing at {} for {}.", query.records, query.name),
            ));
        };
        let rows: Vec<String> = match part {
            Json::Array(list) => list.iter().map(Json::to_string).collect(),
            Json::Null => Vec::new(),
            one => vec![one.to_string()],
        };
        if rows.len() > limits.rows {
            return Err(Error::new(
                ErrorKind::TooLarge,
                format!("{} has too many rows.", query.name),
            ));
        }
        data.push(format!("{}:{}", key(&query.name), shaped(query, rows)?));
    }
    Ok(data)
}

/// The time a connection is given by default.
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// These need a PostgreSQL to run against, named by
/// `TYPESMITH_TEST_POSTGRES`, and pass without doing anything otherwise.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::MANIFEST;

    async fn setup(url: &str, schema: &str) -> tokio_postgres::Config {
        let (client, connection) = tokio_postgres::connect(url, NoTls).await.unwrap();
        tokio::spawn(connection);
        client
            .batch_execute(&format!(
                "drop schema if exists {schema} cascade;
                 create schema {schema};
                 create table {schema}.invoice (no text, customer int, total numeric, day date);
                 create table {schema}.payment (customer int, amount numeric);
                 insert into {schema}.invoice values ('A-1', 7, 90501.00, '2026-12-24');
                 insert into {schema}.payment values (7, 0.10), (7, 1234567890123.45);"
            ))
            .await
            .unwrap();
        url.parse().unwrap()
    }

    fn report(queries: &[(&str, &str, &str)]) -> Report {
        let folder = tempfile::tempdir().unwrap();
        let mut manifest = "connection = \"billing\"\n[params]\n\
            no = { type = \"text\", required = true }\n\
            since = { type = \"date\" }\n\
            [queries]\n"
            .to_owned();
        for (name, rows, sql) in queries {
            manifest.push_str(&format!(
                "{name} = {{ file = \"{name}.sql\", rows = \"{rows}\" }}\n"
            ));
            std::fs::write(folder.path().join(format!("{name}.sql")), sql).unwrap();
        }
        std::fs::write(folder.path().join(MANIFEST), manifest).unwrap();
        Report::load(folder.path()).unwrap().unwrap()
    }

    async fn ask(
        database: &tokio_postgres::Config,
        report: &Report,
        params: &str,
    ) -> Result<String, Error> {
        let given = serde_json::from_str(params).unwrap();
        let limits = Limits {
            rows: 2,
            timeout: Duration::from_secs(2),
        };
        let values = report.values(&given).unwrap();
        gather(report, &values, Origin::Url(database), limits).await
    }

    #[tokio::test]
    async fn queries_are_bound_read_only_and_limited() {
        let Ok(url) = std::env::var("TYPESMITH_TEST_POSTGRES") else {
            println!("skipped: TYPESMITH_TEST_POSTGRES is not set");
            return;
        };
        let database = setup(&url, "ts_queries").await;

        let both = report(&[
            (
                "invoice",
                "one",
                "select * from ts_queries.invoice where no = :no\n\
                 and (:since::date is null or day >= :since); -- the header",
            ),
            (
                "payments",
                "many",
                "select amount from ts_queries.payment\n\
                 where customer = :invoice.customer order by amount",
            ),
        ]);
        let data = ask(&database, &both, r#"{"no":"A-1"}"#).await.unwrap();
        assert_eq!(
            data,
            r#"{"no":"A-1","invoice":{"no":"A-1","customer":7,"total":90501.00,"day":"2026-12-24"},"payments":[{"amount":0.10},{"amount":1234567890123.45}]}"#
        );

        // A parameter is a value, whatever it says.
        let attack = r#"{"no":"x' or '1'='1"}"#;
        let failure = ask(&database, &both, attack).await.unwrap_err();
        assert_eq!(failure.kind, ErrorKind::NoData);

        let refused = [
            (
                "one",
                "select 1 as a from ts_queries.payment",
                ErrorKind::Template,
            ),
            (
                "many",
                "select generate_series(1, 3) as a",
                ErrorKind::TooLarge,
            ),
            (
                "many",
                "delete from ts_queries.payment returning *",
                ErrorKind::Source,
            ),
            ("many", "select nextval('nothing') as a", ErrorKind::Source),
            ("many", "select pg_sleep(10)::text as a", ErrorKind::Timeout),
            ("many", "select :no::int as a", ErrorKind::BadData),
        ];
        for (rows, sql, expected) in refused {
            let failure = ask(&database, &report(&[("q", rows, sql)]), r#"{"no":"A-1"}"#)
                .await
                .unwrap_err();
            // The database may give up a moment before this does.
            let slow = expected == ErrorKind::Timeout && failure.kind == ErrorKind::Source;
            assert!(failure.kind == expected || slow, "{sql}: {failure:?}");
        }
        assert!(ask(&database, &both, r#"{"no":"A-1"}"#).await.is_ok());
    }

    #[tokio::test]
    async fn a_file_gives_each_entry_its_rows() {
        let source = Source::Json {
            path: String::new(),
            text: r#"{"head":{"total":12.5},"items":[1,2]}"#.into(),
        };
        let manifest = "connection = \"f\"\n[params]\nno = { type = \"text\", default = \"a\" }\n\
            [queries]\nhead = { rows = \"one\", records = \"head\" }\n\
            items = { rows = \"many\", records = \"items\" }";
        let report = Report::parse(manifest, |_| Err("no files".into())).unwrap();
        let values = report.values(&BTreeMap::new()).unwrap();
        let limits = Limits {
            rows: 2,
            timeout: Duration::from_secs(2),
        };
        let origin = Origin::Saved(&source, None);
        let data = gather(&report, &values, origin, limits).await.unwrap();
        assert_eq!(data, r#"{"no":"a","head":{"total":12.5},"items":[1,2]}"#);
        let limits = Limits { rows: 1, ..limits };
        let origin = Origin::Saved(&source, None);
        let many = gather(&report, &values, origin, limits).await.unwrap_err();
        assert_eq!(many.kind, ErrorKind::TooLarge);
    }
}
