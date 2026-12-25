//! Running a report's queries. The connections are the server's own: a
//! template names one, and never holds its address or password.
//!
//! All of a report's queries run in one read-only transaction, so that they
//! see the database at the same moment.

use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::time::Duration;

use serde_json::value::RawValue;
use tokio_postgres::types::private::BytesMut;
use tokio_postgres::types::{Format, IsNull, ToSql, Type, to_sql_checked};
use tokio_postgres::{IsolationLevel, NoTls};

use crate::config::Connection;
use crate::render::{Failure, Kind};
use crate::report::{Report, Rows, Source, Value};

/// A value sent as text, which PostgreSQL reads as the type the query needs.
#[derive(Debug)]
struct Text(Option<String>);

impl ToSql for Text {
    fn to_sql(&self, _: &Type, out: &mut BytesMut) -> Result<IsNull, Box<dyn Error + Sync + Send>> {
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

pub struct Database {
    connections: BTreeMap<String, tokio_postgres::Config>,
    pub timeout: Duration,
    pub max_rows: usize,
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
    serde_json::Value::from(name).to_string()
}

impl Database {
    /// Reads the passwords, so that a missing one is known at once.
    pub fn new(
        connections: &BTreeMap<String, Connection>,
        timeout: Duration,
        max_rows: usize,
    ) -> Result<Self, String> {
        let connections = connections
            .iter()
            .map(|(name, connection)| {
                let settings = connection
                    .settings()
                    .map_err(|e| format!("Connection {name}: {e}"))?;
                Ok((name.clone(), settings))
            })
            .collect::<Result<_, String>>()?;
        Ok(Self {
            connections,
            timeout,
            max_rows,
        })
    }

    pub fn has(&self, connection: &str) -> bool {
        self.connections.contains_key(connection)
    }

    /// The report's data as JSON: its parameters, then each query by name.
    pub async fn gather(
        &self,
        report: &Report,
        values: &[(String, Value)],
    ) -> Result<String, Failure> {
        tokio::time::timeout(self.timeout, self.run(report, values))
            .await
            .unwrap_or_else(|_| Err(Failure::new(Kind::Timeout, "The queries took too long.")))
    }

    async fn run(&self, report: &Report, values: &[(String, Value)]) -> Result<String, Failure> {
        let name = &report.connection;
        let settings = self.connections.get(name).ok_or_else(|| {
            Failure::new(
                Kind::TemplateError,
                format!("The server has no connection called {name}."),
            )
        })?;
        // The database's words go to the log, not to whoever asked.
        let failed = |what: String, error: tokio_postgres::Error| {
            let detail = error
                .as_db_error()
                .map_or_else(|| error.to_string(), |e| e.message().to_owned());
            // Class 22 is a value that the database cannot read as its type.
            let kind = match error.code() {
                Some(code) if code.code().starts_with("22") => Kind::BadData,
                _ => Kind::Database,
            };
            // No code is a lost connection. The classes are a broken connection,
            // a full server, a shutdown, and two transactions in each other's way.
            let passing = error.code().is_none_or(|code| {
                ["08", "53", "57", "40"]
                    .iter()
                    .any(|class| code.code().starts_with(class))
            });
            let mut failure = Failure::new(kind, what);
            failure.passing = passing && kind == Kind::Database;
            failure.detail = Some(detail);
            failure
        };
        let (mut client, connection) = settings
            .connect(NoTls)
            .await
            .map_err(|e| failed(format!("Cannot connect to {name}."), e))?;
        tokio::spawn(connection);
        let unstarted = |e| failed(format!("Cannot read from {name}."), e);
        let transaction = client
            .build_transaction()
            .isolation_level(IsolationLevel::RepeatableRead)
            .read_only(true)
            .start()
            .await
            .map_err(unstarted)?;
        let limit = self.timeout.as_millis();
        transaction
            .batch_execute(&format!("set local statement_timeout = {limit}"))
            .await
            .map_err(unstarted)?;

        let mut data: Vec<String> = values
            .iter()
            .map(|(name, value)| format!("{}:{}", key(name), value.json))
            .collect();
        let mut singles: HashMap<&str, Row> = HashMap::new();
        for query in &report.queries {
            let what = || format!("The query {} failed.", query.name);
            let mut bound = Vec::new();
            for source in &query.sources {
                let value = match source {
                    Source::Param(param) => values
                        .iter()
                        .find(|(name, _)| name == param)
                        .map(|(_, value)| value.text.clone()),
                    Source::Column { query, column: c } => column(singles.get(query.as_str()), c)
                        .map_err(|e| {
                        Failure::new(Kind::TemplateError, format!("{} {e}", what()))
                    })?,
                };
                bound.push(Text(value));
            }
            let bound: Vec<&(dyn ToSql + Sync)> =
                bound.iter().map(|b| b as &(dyn ToSql + Sync)).collect();
            // Wrapping it allows one SELECT only, and lets the database write
            // the JSON, so that exact numbers keep their digits.
            let sql = format!(
                "select row_to_json(report_row)::text from (\n{}\n) as report_row limit {}",
                query.sql,
                self.max_rows + 1
            );
            let found = transaction
                .query(&sql, &bound)
                .await
                .map_err(|e| failed(what(), e))?;
            if found.len() > self.max_rows {
                return Err(Failure::new(
                    Kind::TooLarge,
                    format!("The query {} returns too many rows.", query.name),
                ));
            }
            let rows: Vec<String> = found.iter().map(|row| row.get(0)).collect();
            let json = match query.rows {
                Rows::Many => format!("[{}]", rows.join(",")),
                Rows::One => match rows.as_slice() {
                    [row] => {
                        let parsed = serde_json::from_str(row)
                            .map_err(|e| Failure::new(Kind::Internal, format!("{} {e}", what())))?;
                        singles.insert(&query.name, parsed);
                        row.clone()
                    }
                    [] => {
                        return Err(Failure::new(
                            Kind::NoData,
                            format!("The query {} found nothing.", query.name),
                        ));
                    }
                    _ => {
                        return Err(Failure::new(
                            Kind::TemplateError,
                            format!("The query {} must return one row.", query.name),
                        ));
                    }
                },
            };
            data.push(format!("{}:{json}", key(&query.name)));
        }
        Ok(format!("{{{}}}", data.join(",")))
    }
}

/// These need a PostgreSQL to run against, named by
/// `TYPESMITH_TEST_POSTGRES`, and pass without doing anything otherwise.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::MANIFEST;

    async fn setup(url: &str, schema: &str) -> Database {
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
        let connection: Connection =
            toml::from_str(&format!("url = {}", toml::Value::from(url))).unwrap();
        let connections = BTreeMap::from([("billing".to_owned(), connection)]);
        Database::new(&connections, Duration::from_secs(2), 2).unwrap()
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

    async fn ask(database: &Database, report: &Report, params: &str) -> Result<String, Failure> {
        let given = serde_json::from_str(params).unwrap();
        database
            .gather(report, &report.values(&given).unwrap())
            .await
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
        assert_eq!(failure.kind, Kind::NoData);

        let refused = [
            (
                "one",
                "select 1 as a from ts_queries.payment",
                Kind::TemplateError,
            ),
            ("many", "select generate_series(1, 3) as a", Kind::TooLarge),
            (
                "many",
                "delete from ts_queries.payment returning *",
                Kind::Database,
            ),
            ("many", "select nextval('nothing') as a", Kind::Database),
            ("many", "select pg_sleep(10)::text as a", Kind::Timeout),
            ("many", "select :no::int as a", Kind::BadData),
        ];
        for (rows, sql, expected) in refused {
            let failure = ask(&database, &report(&[("q", rows, sql)]), r#"{"no":"A-1"}"#)
                .await
                .unwrap_err();
            // The database may give up a moment before the server does.
            let slow = expected == Kind::Timeout && failure.kind == Kind::Database;
            assert!(failure.kind == expected || slow, "{sql}: {failure:?}");
        }
        assert!(ask(&database, &both, r#"{"no":"A-1"}"#).await.is_ok());
    }
}
