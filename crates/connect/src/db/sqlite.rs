//! Rows from a SQLite database file, opened so that it cannot be written.

use std::sync::{Arc, Mutex};

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

use super::{Bound, Fault, asks, float, hex, object, text};
use crate::Limits;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sqlite {
    pub path: String,
}

fn fault(error: rusqlite::Error) -> Fault {
    let busy = matches!(
        error.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    );
    Fault {
        passing: busy,
        ..Fault::source(error.to_string())
    }
}

/// Work on the file, which blocks, off the threads that must not.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Fault> + Send + 'static,
) -> Result<T, Fault> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| Fault::source(e.to_string()))?
}

/// One transaction, which sees the data at one moment.
pub(crate) struct Session {
    conn: Arc<Mutex<Connection>>,
    limits: Limits,
}

impl Session {
    pub(super) async fn open(file: &Sqlite, limits: Limits) -> Result<Self, Fault> {
        let path = file.path.trim().to_owned();
        if path.is_empty() {
            return Err(Fault::source("Choose a database file."));
        }
        let conn = blocking(move || {
            let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
            let conn = Connection::open_with_flags(&path, flags)
                .map_err(|e| Fault::source(format!("Cannot open {path}: {e}")))?;
            conn.busy_timeout(limits.timeout).map_err(fault)?;
            // Reading the list of tables finds out whether it is a database.
            conn.execute_batch("begin; select count(*) from sqlite_master")
                .map_err(fault)?;
            Ok(conn)
        })
        .await?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            limits,
        })
    }

    pub(super) async fn rows(
        &mut self,
        query: &str,
        values: &[Bound],
        most: usize,
    ) -> Result<Vec<String>, Fault> {
        asks(query)?;
        let (conn, query) = (self.conn.clone(), query.to_owned());
        let values: Vec<rusqlite::types::Value> = values.iter().map(bound).collect();
        // Giving up on the answer does not stop the work, so it is told to stop.
        let stop = conn
            .lock()
            .map_err(|e| Fault::source(e.to_string()))?
            .get_interrupt_handle();
        let limit = self.limits.timeout;
        let watch = tokio::spawn(async move {
            tokio::time::sleep(limit).await;
            stop.interrupt();
        });
        let found = blocking(move || {
            let conn = conn.lock().map_err(|e| Fault::source(e.to_string()))?;
            let mut statement = conn.prepare(&query).map_err(fault)?;
            if !statement.readonly() {
                return Err(Fault::source("Write a query that only reads."));
            }
            let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
            let mut found = statement
                .query(rusqlite::params_from_iter(values))
                .map_err(fault)?;
            let mut rows = Vec::new();
            while rows.len() < most {
                let Some(row) = found.next().map_err(fault)? else {
                    break;
                };
                let mut columns = Vec::new();
                for (i, name) in names.iter().enumerate() {
                    let value = match row.get_ref(i).map_err(fault)? {
                        ValueRef::Null => "null".into(),
                        ValueRef::Integer(n) => n.to_string(),
                        ValueRef::Real(n) => float(n),
                        ValueRef::Text(t) => text(&String::from_utf8_lossy(t)),
                        ValueRef::Blob(b) => text(&hex(b)),
                    };
                    columns.push((name.clone(), value));
                }
                rows.push(object(columns)?);
            }
            Ok(rows)
        })
        .await;
        watch.abort();
        found
    }
}

fn bound(value: &Bound) -> rusqlite::types::Value {
    use rusqlite::types::Value;
    match value {
        Bound::Null => Value::Null,
        Bound::Bool(b) => Value::Integer(i64::from(*b)),
        Bound::Number(n) => match (n.parse(), n.parse()) {
            (Ok(whole), _) => Value::Integer(whole),
            (_, Ok(part)) => Value::Real(part),
            _ => Value::Text(n.clone()),
        },
        Bound::Text(t) => Value::Text(t.clone()),
    }
}
