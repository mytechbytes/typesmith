//! `report.toml`: the connection a report reads, what it reads from it, and its
//! parameters. Studio and the server run it with the same code.
//!
//! A query is written with `:name` for a parameter, and `:query.column` for a
//! value of an earlier query that returns one row. Values are sent to the
//! database apart from the SQL, never pasted into it.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use typesmith_engine::is_date;

pub const MANIFEST: &str = "report.toml";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    connection: String,
    #[serde(default)]
    params: toml::Table,
    queries: toml::Table,
    /// The records of a batch.
    batch: Option<toml::Table>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchEntry {
    file: Option<String>,
    records: Option<String>,
    path: Option<String>,
    /// The column that names each record's PDF.
    name: Option<String>,
    /// The column with the addresses each record's PDF may be sent to.
    email: Option<String>,
    /// The column with the password that opens each record's PDF.
    password: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamKind {
    Text,
    Number,
    Boolean,
    Date,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ParamEntry {
    #[serde(rename = "type")]
    kind: ParamKind,
    #[serde(default)]
    required: bool,
    default: Option<toml::Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rows {
    /// Exactly one row, given as an object.
    One,
    /// Any number, given as a list.
    Many,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct QueryEntry {
    /// A file of SQL, for a database.
    file: Option<String>,
    rows: Rows,
    /// Where the rows are in what a file or web address gives.
    records: Option<String>,
    /// Added to a web connection's address.
    path: Option<String>,
}

/// Where a placeholder's value comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Param(String),
    Column { query: String, column: String },
}

#[derive(Debug, Clone)]
pub struct Query {
    pub name: String,
    pub rows: Rows,
    /// With `$1`, `$2` … in place of the names. None for a file or web address.
    pub sql: Option<String>,
    /// As written, for a database that marks values another way.
    pub text: String,
    pub sources: Vec<Source>,
    pub records: String,
    pub path: String,
}

#[derive(Debug, Clone)]
struct Param {
    name: String,
    kind: ParamKind,
    required: bool,
    default: Option<Value>,
}

/// A parameter's value, as text for the database and as JSON for the report.
#[derive(Debug, Clone, PartialEq)]
pub struct Value {
    pub text: String,
    pub json: String,
}

/// What a caller has to know about a parameter.
#[derive(Debug, serde::Serialize)]
pub struct Parameter {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub required: bool,
    /// Its default, or a made-up value of its type, as JSON.
    pub sample: String,
    /// What is used when none is given, as JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

#[derive(Debug)]
pub struct Report {
    pub connection: String,
    params: Vec<Param>,
    pub queries: Vec<Query>,
    batch: Option<Batch>,
}

/// The query whose rows each become one record of a batch.
#[derive(Debug, Clone)]
pub struct Batch {
    query: Query,
    /// The column that names each record's PDF, empty for none.
    pub name: String,
    /// The column of email addresses, empty for none.
    email: String,
    /// The column of passwords, empty for none.
    password: String,
}

/// The name the batch's rows go by when it is run.
pub const BATCH: &str = "batch";

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// A name that can be written after `:`.
fn is_identifier(name: &str) -> bool {
    name.bytes().next().is_some_and(|b| !b.is_ascii_digit()) && name.bytes().all(is_word)
}

/// The end of a string, comment or quoted name that starts at `at`.
fn skipped(sql: &str, at: usize) -> Option<usize> {
    let bytes = sql.as_bytes();
    let rest = &sql[at..];
    let found = |from: usize, end: &str| {
        sql[from..]
            .find(end)
            .map_or(sql.len(), |i| from + i + end.len())
    };
    match bytes[at] {
        quote @ (b'\'' | b'"') => {
            // `E'…'` alone takes a backslash to escape the next character.
            let escapes = quote == b'\''
                && at > 0
                && matches!(bytes[at - 1], b'e' | b'E')
                && (at < 2 || !is_word(bytes[at - 2]));
            let mut i = at + 1;
            while i < bytes.len() {
                if escapes && bytes[i] == b'\\' {
                    i += 2;
                } else if bytes[i] == quote {
                    return Some(i + 1);
                } else {
                    i += 1;
                }
            }
            Some(sql.len())
        }
        b'-' if rest.starts_with("--") => Some(found(at, "\n")),
        b'/' if rest.starts_with("/*") => {
            let (mut depth, mut i) = (1, at + 2);
            while i < bytes.len() && depth > 0 {
                if bytes[i..].starts_with(b"/*") {
                    (depth, i) = (depth + 1, i + 2);
                } else if bytes[i..].starts_with(b"*/") {
                    (depth, i) = (depth - 1, i + 2);
                } else {
                    i += 1;
                }
            }
            Some(i)
        }
        // `$tag$ … $tag$`, but not a `$` inside a name.
        b'$' if at == 0 || !is_word(bytes[at - 1]) => {
            let tag = rest[1..].bytes().take_while(|b| is_word(*b)).count();
            let end = 1 + tag;
            let opens =
                rest.as_bytes().get(end) == Some(&b'$') && !rest.as_bytes()[1].is_ascii_digit();
            opens.then(|| found(at + end + 1, &rest[..=end]))
        }
        _ => None,
    }
}

/// Whether there is nothing but space, comments and semicolons from `at` on.
fn over(sql: &str, mut at: usize, dialect: Dialect) -> bool {
    let bytes = sql.as_bytes();
    while at < bytes.len() {
        let comment = sql[at..].starts_with("--") || sql[at..].starts_with("/*");
        match passed(sql, at, dialect).filter(|_| comment || sql[at..].starts_with('#')) {
            Some(end) => at = end,
            None if bytes[at] == b';' || bytes[at].is_ascii_whitespace() => at += 1,
            None => return false,
        }
    }
    true
}

/// How a query is written, which decides what is skipped over and how a value's
/// place is marked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Dialect {
    Postgres,
    Mysql,
    SqlServer,
    Sqlite,
    Oracle,
    /// A MongoDB pipeline, which is JSON.
    Json,
}

/// The JSON key that stands where a pipeline's value goes.
pub(crate) const PLACE: &str = "$typesmithValue";

/// A pipeline starts with `{`, which SQL does not.
pub(crate) fn written_as(text: &str) -> Dialect {
    match text.trim_start().starts_with('{') {
        true => Dialect::Json,
        false => Dialect::Postgres,
    }
}

/// The end of a string, comment or quoted name that starts at `at`.
fn passed(sql: &str, at: usize, dialect: Dialect) -> Option<usize> {
    let bytes = sql.as_bytes();
    let rest = &sql[at..];
    let found = |end: &str| {
        sql[at..]
            .find(end)
            .map_or(sql.len(), |i| at + i + end.len())
    };
    let quoted = |close: u8, escapes: bool| {
        let mut i = at + 1;
        while i < bytes.len() {
            if escapes && bytes[i] == b'\\' {
                i += 2;
            } else if bytes[i] == close {
                return i + 1;
            } else {
                i += 1;
            }
        }
        sql.len()
    };
    match (dialect, bytes[at]) {
        (Dialect::Postgres, _) => skipped(sql, at),
        (Dialect::Json, b'"') => Some(quoted(b'"', true)),
        (Dialect::Json, _) => None,
        (Dialect::Mysql, quote @ (b'\'' | b'"')) => Some(quoted(quote, true)),
        (Dialect::SqlServer | Dialect::Sqlite | Dialect::Oracle, quote @ (b'\'' | b'"')) => {
            Some(quoted(quote, false))
        }
        (Dialect::Mysql | Dialect::Sqlite, b'`') => Some(quoted(b'`', false)),
        (Dialect::SqlServer | Dialect::Sqlite, b'[') => Some(quoted(b']', false)),
        (Dialect::Mysql, b'#') => Some(found("\n")),
        (_, b'-') if rest.starts_with("--") => Some(found("\n")),
        (_, b'/') if rest.starts_with("/*") => Some(found("*/")),
        _ => None,
    }
}

/// Replaces each `:name` with the database's mark for a value, noting where
/// each value comes from.
pub(crate) fn placeholders(sql: &str, dialect: Dialect) -> Result<(String, Vec<Source>), String> {
    let bytes = sql.as_bytes();
    let word_end = |from: usize| from + bytes[from..].iter().take_while(|b| is_word(**b)).count();
    let mut out = String::new();
    let mut sources: Vec<Source> = Vec::new();
    let (mut copied, mut at, mut end_of_sql) = (0, 0, sql.len());
    while at < bytes.len() {
        // In a pipeline a `:` also follows a key, so a value's `:` comes after
        // that, or after `[` or `,`.
        let in_place = dialect != Dialect::Json
            || matches!(
                sql[..at].trim_end().bytes().next_back(),
                Some(b':' | b'[' | b',')
            );
        if let Some(end) = passed(sql, at, dialect) {
            at = end;
        } else if bytes[at] == b';' && dialect != Dialect::Json {
            // The query may go inside another, so it cannot keep its end.
            if !over(sql, at, dialect) {
                return Err("Write one SELECT in each file.".into());
            }
            end_of_sql = at;
            break;
        } else if bytes[at..].starts_with(b"::") && dialect != Dialect::Json {
            at += 2;
        } else if bytes[at] == b':'
            && in_place
            && bytes
                .get(at + 1)
                .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        {
            let mut end = word_end(at + 1);
            let mut source = Source::Param(sql[at + 1..end].to_owned());
            if bytes.get(end) == Some(&b'.') {
                let after = word_end(end + 1);
                source = Source::Column {
                    query: sql[at + 1..end].to_owned(),
                    column: sql[end + 1..after].to_owned(),
                };
                end = after;
            }
            // MySQL's `?` takes a value each time it is written.
            let known = sources.iter().position(|s| *s == source);
            let number =
                match known.filter(|_| !matches!(dialect, Dialect::Mysql | Dialect::Oracle)) {
                    Some(found) => found + 1,
                    None => {
                        sources.push(source);
                        sources.len()
                    }
                };
            out.push_str(&sql[copied..at]);
            match dialect {
                Dialect::Postgres => out.push_str(&format!("${number}")),
                Dialect::Mysql => out.push('?'),
                Dialect::SqlServer => out.push_str(&format!("@P{number}")),
                Dialect::Sqlite => out.push_str(&format!("?{number}")),
                // Oracle counts each place it stands as a value of its own.
                Dialect::Oracle => out.push_str(&format!(":{number}")),
                Dialect::Json => out.push_str(&format!("{{\"{PLACE}\":{number}}}")),
            }
            (copied, at) = (end, end);
        } else if dialect == Dialect::Postgres
            && bytes[at] == b'$'
            && bytes.get(at + 1).is_some_and(u8::is_ascii_digit)
        {
            return Err("Write :name for a value, not $1.".into());
        } else {
            at += 1;
        }
    }
    out.push_str(&sql[copied..end_of_sql]);
    Ok((out, sources))
}

/// Reads `[batch]`, which may use the parameters but no other query.
fn batch(
    entry: toml::Table,
    params: &[Param],
    read: impl Fn(&str) -> Result<String, String>,
) -> Result<Batch, String> {
    let entry: BatchEntry = entry.try_into().map_err(|e| format!("[batch]: {e}"))?;
    if params.iter().any(|p| p.name == BATCH) {
        return Err(format!(
            "A report with [batch] cannot take a parameter {BATCH}."
        ));
    }
    let (sql, text, sources) = match &entry.file {
        Some(file) => {
            let text = read(file)?;
            let (sql, sources) =
                placeholders(&text, written_as(&text)).map_err(|e| format!("{file}: {e}"))?;
            (Some(sql), text, sources)
        }
        None => (None, String::new(), Vec::new()),
    };
    for source in &sources {
        match source {
            Source::Param(p) if params.iter().any(|known| known.name == *p) => {}
            Source::Param(p) => return Err(format!("[batch]: :{p} is not a parameter.")),
            Source::Column { .. } => {
                return Err("[batch] can use parameters only.".into());
            }
        }
    }
    Ok(Batch {
        query: Query {
            name: BATCH.into(),
            rows: Rows::Many,
            sql,
            text,
            sources,
            records: entry.records.unwrap_or_default(),
            path: entry.path.unwrap_or_default(),
        },
        name: entry.name.unwrap_or_default(),
        email: entry.email.unwrap_or_default(),
        password: entry.password.unwrap_or_default(),
    })
}

/// A default written in the manifest.
fn defaulted(kind: ParamKind, value: &toml::Value) -> Option<Value> {
    let text = match (kind, value) {
        (ParamKind::Text, toml::Value::String(s)) => s.clone(),
        (ParamKind::Date, toml::Value::String(s)) if is_date(s) => s.clone(),
        (ParamKind::Date, toml::Value::Datetime(d)) if is_date(&d.to_string()) => d.to_string(),
        (ParamKind::Number, toml::Value::Integer(n)) => n.to_string(),
        (ParamKind::Number, toml::Value::Float(n)) if n.is_finite() => n.to_string(),
        (ParamKind::Boolean, toml::Value::Boolean(b)) => b.to_string(),
        _ => return None,
    };
    let json = match kind {
        ParamKind::Text | ParamKind::Date => serde_json::to_string(&text).ok()?,
        ParamKind::Number | ParamKind::Boolean => text.clone(),
    };
    Some(Value { text, json })
}

/// A value sent with a request. Numbers keep the digits they were sent with.
fn sent(kind: ParamKind, raw: &RawValue) -> Option<Value> {
    let json = raw.get().to_owned();
    let text = match kind {
        ParamKind::Text => serde_json::from_str(&json).ok()?,
        ParamKind::Date => serde_json::from_str::<String>(&json)
            .ok()
            .filter(|d| is_date(d))?,
        ParamKind::Number => json
            .starts_with(|c: char| c == '-' || c.is_ascii_digit())
            .then(|| json.clone())?,
        ParamKind::Boolean => matches!(json.as_str(), "true" | "false").then(|| json.clone())?,
    };
    Some(Value { text, json })
}

impl Report {
    /// The report of a template folder, `None` if it has none.
    pub fn load(folder: &Path) -> Result<Option<Self>, String> {
        Self::load_named(folder, MANIFEST)
    }

    /// The same, from a manifest of another name.
    pub fn load_named(folder: &Path, manifest: &str) -> Result<Option<Self>, String> {
        let text = match std::fs::read_to_string(folder.join(manifest)) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("Cannot read {manifest}: {e}")),
        };
        let inside = folder.canonicalize().map_err(|e| e.to_string())?;
        Self::parse(&text, |file| {
            let unreadable = |e| format!("Cannot read {file}: {e}");
            let path = folder.join(file).canonicalize().map_err(unreadable)?;
            if !path.starts_with(&inside) {
                return Err(format!("{file} is outside the template."));
            }
            std::fs::read_to_string(path).map_err(unreadable)
        })
        .map(Some)
    }

    /// Reads a manifest, with `read` giving the text of the files it names.
    pub fn parse(
        text: &str,
        read: impl Fn(&str) -> Result<String, String>,
    ) -> Result<Self, String> {
        let manifest: Manifest = toml::from_str(text).map_err(|e| format!("{MANIFEST}: {e}"))?;

        let mut params = Vec::new();
        for (name, entry) in manifest.params {
            let entry: ParamEntry = entry
                .try_into()
                .map_err(|e| format!("Parameter {name}: {e}"))?;
            if !is_identifier(&name) {
                return Err(format!("{name} cannot be a parameter name."));
            }
            let default = match &entry.default {
                Some(value) => Some(
                    defaulted(entry.kind, value)
                        .ok_or(format!("The default of {name} does not suit its type."))?,
                ),
                None => None,
            };
            params.push(Param {
                name,
                kind: entry.kind,
                required: entry.required,
                default,
            });
        }

        let mut queries: Vec<Query> = Vec::new();
        for (name, entry) in manifest.queries {
            let entry: QueryEntry = entry.try_into().map_err(|e| format!("Query {name}: {e}"))?;
            if !is_identifier(&name) {
                return Err(format!("{name} cannot be a query name."));
            }
            if params.iter().any(|p| p.name == name) {
                return Err(format!("{name} is both a parameter and a query."));
            }
            let (sql, text, sources) = match &entry.file {
                Some(file) => {
                    let text = read(file)?;
                    let (sql, sources) = placeholders(&text, written_as(&text))
                        .map_err(|e| format!("{file}: {e}"))?;
                    (Some(sql), text, sources)
                }
                None => (None, String::new(), Vec::new()),
            };
            let file = entry.file.as_deref().unwrap_or_default();
            for source in &sources {
                let known = match source {
                    Source::Param(p) => params.iter().any(|known| known.name == *p),
                    Source::Column { query, .. } => queries
                        .iter()
                        .any(|q| q.name == *query && q.rows == Rows::One),
                };
                if !known {
                    let what = match source {
                        Source::Param(p) => format!(":{p} is not a parameter"),
                        Source::Column { query, .. } => {
                            format!("{query} is not an earlier query of one row")
                        }
                    };
                    return Err(format!("{file}: {what}."));
                }
            }
            queries.push(Query {
                name,
                rows: entry.rows,
                sql,
                text,
                sources,
                records: entry.records.unwrap_or_default(),
                path: entry.path.unwrap_or_default(),
            });
        }
        if queries.is_empty() {
            return Err(format!("{MANIFEST} has no queries."));
        }
        let batch = match manifest.batch {
            Some(entry) => Some(batch(entry, &params, read)?),
            None => None,
        };
        Ok(Self {
            connection: manifest.connection,
            params,
            queries,
            batch,
        })
    }

    pub fn has_batch(&self) -> bool {
        self.batch.is_some()
    }

    /// The column of the batch's rows that holds email addresses.
    pub fn batch_email(&self) -> Option<&str> {
        let batch = self.batch.as_ref()?;
        Some(batch.email.as_str()).filter(|column| !column.is_empty())
    }

    /// The column of the batch's rows that holds each record's password.
    pub fn batch_password(&self) -> Option<&str> {
        let batch = self.batch.as_ref()?;
        Some(batch.password.as_str()).filter(|column| !column.is_empty())
    }

    /// The report that lists a batch's records, under [`BATCH`], and the column
    /// that names them. Only what its query reads has to be given.
    pub fn batch(&self) -> Option<(Report, &str)> {
        let batch = self.batch.as_ref()?;
        let read = |name: &str| {
            let placed = format!("{{{name}}}");
            batch.query.path.contains(&placed)
                || batch
                    .query
                    .sources
                    .iter()
                    .any(|s| *s == Source::Param(name.to_owned()))
        };
        let params = self.params.iter().map(|p| Param {
            required: p.required && read(&p.name),
            ..p.clone()
        });
        let report = Report {
            connection: self.connection.clone(),
            params: params.collect(),
            queries: vec![batch.query.clone()],
            batch: None,
        };
        Some((report, &batch.name))
    }

    /// Each parameter, with a value to show where it goes.
    pub fn parameters(&self) -> Vec<Parameter> {
        self.params
            .iter()
            .map(|p| {
                let (kind, sample) = match p.kind {
                    ParamKind::Text => ("text", "\"text\""),
                    ParamKind::Number => ("number", "0"),
                    ParamKind::Boolean => ("boolean", "false"),
                    ParamKind::Date => ("date", "\"2026-01-31\""),
                };
                let value = p.default.as_ref().map_or(sample, |d| d.json.as_str());
                Parameter {
                    name: p.name.clone(),
                    kind,
                    required: p.required,
                    sample: value.to_owned(),
                    default: p.default.as_ref().map(|d| d.json.clone()),
                }
            })
            .collect()
    }

    /// Whether `[batch]` lists records, and whether it gives their addresses.
    pub fn listing(&self) -> Option<bool> {
        self.batch.as_ref().map(|batch| !batch.email.is_empty())
    }

    /// The value of each parameter that has one. An error lists every problem.
    pub fn values(
        &self,
        given: &BTreeMap<String, Box<RawValue>>,
    ) -> Result<Vec<(String, Value)>, Vec<String>> {
        let mut problems: Vec<String> = given
            .keys()
            .filter(|name| !self.params.iter().any(|p| p.name == **name))
            .map(|name| format!("There is no parameter {name}."))
            .collect();
        let mut values = Vec::new();
        for param in &self.params {
            let name = &param.name;
            match given.get(name).filter(|raw| raw.get() != "null") {
                Some(raw) => match sent(param.kind, raw) {
                    Some(value) => values.push((name.clone(), value)),
                    None => problems.push(format!(
                        "Parameter {name} must be {}.",
                        match param.kind {
                            ParamKind::Text => "text",
                            ParamKind::Number => "a number",
                            ParamKind::Boolean => "true or false",
                            ParamKind::Date => "a date written as 2026-12-23",
                        }
                    )),
                },
                None => match &param.default {
                    Some(value) => values.push((name.clone(), value.clone())),
                    None if param.required => problems.push(format!("Give parameter {name}.")),
                    None => {}
                },
            }
        }
        match problems.is_empty() {
            true => Ok(values),
            false => Err(problems),
        }
    }
}

/// A report's data as it is edited: the manifest with its SQL in it.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Definition {
    pub connection: String,
    #[serde(default)]
    pub params: Vec<ParamDefinition>,
    #[serde(default)]
    pub entries: Vec<EntryDefinition>,
    /// The batch's query, kept as it is. Its `name` is the naming column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<EntryDefinition>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParamDefinition {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: ParamKind,
    #[serde(default)]
    pub required: bool,
    /// As typed; empty for none.
    #[serde(default)]
    pub default: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntryDefinition {
    pub name: String,
    pub rows: Rows,
    #[serde(default)]
    pub sql: String,
    #[serde(default)]
    pub records: String,
    #[serde(default)]
    pub path: String,
    /// The SQL file it was read from, kept when written again.
    #[serde(default)]
    pub file: String,
    /// The batch's column of email addresses; kept as it is.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub email: String,
    /// The batch's column of passwords; kept as it is.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub password: String,
}

impl Definition {
    /// Reads a manifest and its SQL files for editing. `None` if there is none.
    pub fn read(folder: &Path, manifest: &str) -> Result<Option<Self>, String> {
        // Checked first, so that nothing outside the folder is read.
        if Report::load_named(folder, manifest)?.is_none() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(folder.join(manifest))
            .map_err(|e| format!("Cannot read {manifest}: {e}"))?;
        let read: Manifest = toml::from_str(&text).map_err(|e| format!("{manifest}: {e}"))?;
        let params = read
            .params
            .into_iter()
            .map(|(name, entry)| {
                let entry: ParamEntry = entry.try_into().map_err(|e| format!("{name}: {e}"))?;
                let default = entry
                    .default
                    .as_ref()
                    .and_then(|v| defaulted(entry.kind, v))
                    .map(|v| v.text)
                    .unwrap_or_default();
                Ok(ParamDefinition {
                    name,
                    kind: entry.kind,
                    required: entry.required,
                    default,
                })
            })
            .collect::<Result<_, String>>()?;
        let entries = read
            .queries
            .into_iter()
            .map(|(name, entry)| {
                let entry: QueryEntry = entry.try_into().map_err(|e| format!("{name}: {e}"))?;
                let sql = match &entry.file {
                    Some(file) => std::fs::read_to_string(folder.join(file))
                        .map_err(|e| format!("Cannot read {file}: {e}"))?,
                    None => String::new(),
                };
                Ok(EntryDefinition {
                    name,
                    rows: entry.rows,
                    sql,
                    records: entry.records.unwrap_or_default(),
                    path: entry.path.unwrap_or_default(),
                    file: entry.file.unwrap_or_default(),
                    email: String::new(),
                    password: String::new(),
                })
            })
            .collect::<Result<_, String>>()?;
        let batch = read
            .batch
            .map(|entry| {
                let entry: BatchEntry = entry.try_into().map_err(|e| format!("[batch]: {e}"))?;
                let sql = match &entry.file {
                    Some(file) => std::fs::read_to_string(folder.join(file))
                        .map_err(|e| format!("Cannot read {file}: {e}"))?,
                    None => String::new(),
                };
                Ok::<_, String>(EntryDefinition {
                    name: entry.name.unwrap_or_default(),
                    rows: Rows::Many,
                    sql,
                    records: entry.records.unwrap_or_default(),
                    path: entry.path.unwrap_or_default(),
                    file: entry.file.unwrap_or_default(),
                    email: entry.email.unwrap_or_default(),
                    password: entry.password.unwrap_or_default(),
                })
            })
            .transpose()?;
        Ok(Some(Self {
            connection: read.connection,
            params,
            entries,
            batch,
        }))
    }

    /// The manifest, and each SQL file it names, checked as a whole. New SQL
    /// files go in the folder `queries`.
    pub fn written(&self, queries: &str) -> Result<(String, Vec<(String, String)>), String> {
        let text = |value: &str| toml::Value::from(value);
        let mut params = toml::Table::new();
        for param in &self.params {
            let mut entry = toml::Table::new();
            let kind = toml::Value::try_from(param.kind).map_err(|e| e.to_string())?;
            entry.insert("type".into(), kind);
            if param.required {
                entry.insert("required".into(), true.into());
            }
            let given = param.default.trim();
            if !given.is_empty() {
                let wrong = || format!("The default of {} does not suit its type.", param.name);
                let value = match param.kind {
                    ParamKind::Text | ParamKind::Date => text(given),
                    ParamKind::Number => match given.parse::<i64>() {
                        Ok(whole) => whole.into(),
                        Err(_) => given.parse::<f64>().map_err(|_| wrong())?.into(),
                    },
                    ParamKind::Boolean => given.parse::<bool>().map_err(|_| wrong())?.into(),
                };
                entry.insert("default".into(), value);
            }
            if params.insert(param.name.clone(), entry.into()).is_some() {
                return Err(format!("{} is there twice.", param.name));
            }
        }
        let mut entries = toml::Table::new();
        let mut files = Vec::new();
        for wanted in &self.entries {
            if !is_identifier(&wanted.name) {
                return Err(format!(
                    "\"{}\" cannot be a name: use letters, digits and _.",
                    wanted.name
                ));
            }
            let mut entry = toml::Table::new();
            if !wanted.sql.trim().is_empty() {
                let file = match wanted.file.is_empty() {
                    true => format!("{queries}/{}.sql", wanted.name),
                    false => wanted.file.clone(),
                };
                entry.insert("file".into(), text(&file));
                files.push((file, format!("{}\n", wanted.sql.trim_end())));
            }
            let rows = toml::Value::try_from(wanted.rows).map_err(|e| e.to_string())?;
            entry.insert("rows".into(), rows);
            for (key, value) in [("records", &wanted.records), ("path", &wanted.path)] {
                if !value.trim().is_empty() {
                    entry.insert(key.into(), text(value.trim()));
                }
            }
            if entries.insert(wanted.name.clone(), entry.into()).is_some() {
                return Err(format!("{} is there twice.", wanted.name));
            }
        }
        let mut manifest = toml::Table::new();
        manifest.insert("connection".into(), text(&self.connection));
        if !params.is_empty() {
            manifest.insert("params".into(), params.into());
        }
        manifest.insert("queries".into(), entries.into());
        if let Some(wanted) = &self.batch {
            let mut entry = toml::Table::new();
            if !wanted.sql.trim().is_empty() {
                let file = match wanted.file.is_empty() {
                    true => format!("{queries}/{BATCH}.sql"),
                    false => wanted.file.clone(),
                };
                if files.iter().any(|(taken, _)| *taken == file) {
                    return Err(format!("{file} is used by a query already."));
                }
                entry.insert("file".into(), text(&file));
                files.push((file, format!("{}\n", wanted.sql.trim_end())));
            }
            for (key, value) in [
                ("records", &wanted.records),
                ("path", &wanted.path),
                ("name", &wanted.name),
            ] {
                if !value.trim().is_empty() {
                    entry.insert(key.into(), text(value.trim()));
                }
            }
            if !wanted.password.trim().is_empty() {
                entry.insert("password".into(), text(wanted.password.trim()));
            }
            if !wanted.email.trim().is_empty() {
                entry.insert("email".into(), text(wanted.email.trim()));
            }
            manifest.insert("batch".into(), entry.into());
        }
        let manifest = toml::to_string(&manifest).map_err(|e| e.to_string())?;
        Report::parse(&manifest, |name| {
            files
                .iter()
                .find(|(file, _)| file == name)
                .map(|(_, sql)| sql.clone())
                .ok_or(format!("Cannot read {name}."))
        })?;
        Ok((manifest, files))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pg(sql: &str) -> Result<(String, Vec<Source>), String> {
        placeholders(sql, Dialect::Postgres)
    }

    #[test]
    fn a_batch_needs_only_what_its_query_reads_and_is_kept_when_edited() {
        let manifest = "connection = \"c\"
[params]
month = { type = \"text\", required = true }
id = { type = \"number\", required = true }
[queries.one]
file = \"one.sql\"
rows = \"one\"
[batch]
file = \"batch.sql\"
name = \"no\"
email = \"mail\"
password = \"dob\"
";
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("report.toml"), manifest).unwrap();
        std::fs::write(folder.path().join("one.sql"), "select :id as id").unwrap();
        std::fs::write(folder.path().join("batch.sql"), "select :month as month").unwrap();
        let report = Report::load(folder.path()).unwrap().unwrap();
        let (batch, name) = report.batch().unwrap();
        assert_eq!(name, "no");
        assert_eq!(report.batch_email(), Some("mail"));
        assert_eq!(report.batch_password(), Some("dob"));
        let given = |json: &str| serde_json::from_str::<BTreeMap<_, _>>(json).unwrap();
        assert!(batch.values(&given(r#"{"month":"May"}"#)).is_ok());
        assert!(batch.values(&given("{}")).is_err());
        assert!(report.values(&given(r#"{"month":"May"}"#)).is_err());

        let edited = Definition::read(folder.path(), "report.toml")
            .unwrap()
            .unwrap();
        let (written, files) = edited.written("queries").unwrap();
        assert!(written.contains("[batch]") && written.contains("name = \"no\""));
        assert!(written.contains("email = \"mail\""));
        assert!(files.iter().any(|(file, _)| file == "batch.sql"));
    }

    #[test]
    fn each_database_has_its_own_mark_and_quotes() {
        let marked = |sql, dialect| placeholders(sql, dialect).unwrap().0;
        let sql = "select ':no', :a, :b, :a -- :no\n";
        assert_eq!(
            marked(sql, Dialect::Mysql),
            "select ':no', ?, ?, ? -- :no\n"
        );
        assert_eq!(
            marked(sql, Dialect::SqlServer),
            "select ':no', @P1, @P2, @P1 -- :no\n"
        );
        assert_eq!(
            marked(sql, Dialect::Sqlite),
            "select ':no', ?1, ?2, ?1 -- :no\n"
        );
        assert_eq!(placeholders(sql, Dialect::Mysql).unwrap().1.len(), 3);
        assert_eq!(
            marked(sql, Dialect::Oracle),
            "select ':no', :1, :2, :3 -- :no\n"
        );
        assert_eq!(
            marked(r"select 'it\'s :no' # :no", Dialect::Mysql),
            r"select 'it\'s :no' # :no"
        );
        assert_eq!(
            marked("select [a:b], `:c` from t", Dialect::Sqlite),
            "select [a:b], `:c` from t"
        );
        assert!(placeholders("select 1; delete from t", Dialect::Mysql).is_err());
    }

    #[test]
    fn names_become_numbers_outside_strings_and_comments() {
        let (sql, sources) = pg(
            "select ':no', \":no\", $$ :no $$, $t$ :no $t$, E'\\':no', a::text -- :no\n\
             /* :no /* :no */ :no */ from t where a = :a and b = :inv.id or c = :a;\n",
        )
        .unwrap();
        assert!(
            sql.ends_with("from t where a = $1 and b = $2 or c = $1"),
            "{sql}"
        );
        assert_eq!(sql.matches(":no").count(), 9);
        assert!(sql.contains("a::text"));
        assert_eq!(sources.len(), 2);
        assert!(pg("select $1").is_err());
        let ended = pg("select 1 ; -- done\n/* and */\n").unwrap();
        assert_eq!(ended.0, "select 1 ");
        assert!(pg("select 1; delete from t").is_err());
    }

    fn folder(manifest: &str, sql: &str) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join(MANIFEST), manifest).unwrap();
        std::fs::write(folder.path().join("q.sql"), sql).unwrap();
        folder
    }

    #[test]
    fn a_manifest_is_checked_when_read() {
        let one = "connection = \"c\"\n[queries]\nz = { file = \"q.sql\", rows = \"one\" }\n\
                   a = { file = \"q.sql\", rows = \"many\" }";
        let report = Report::load(folder(one, "select 1").path())
            .unwrap()
            .unwrap();
        // In the order written, not by name.
        assert_eq!(report.queries[0].name, "z");
        let unknown = Report::load(folder(one, "select :who").path());
        assert!(unknown.unwrap_err().contains(":who is not a parameter"));
        let outside = one.replace(
            "\"q.sql\", rows = \"one\"",
            "\"/etc/hosts\", rows = \"one\"",
        );
        assert!(Report::load(folder(&outside, "select 1").path()).is_err());
        assert!(
            Report::load(tempfile::tempdir().unwrap().path())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn parameters_are_typed() {
        let manifest = "connection = \"c\"\n[params]\n\
            no = { type = \"text\", required = true }\n\
            rate = { type = \"number\", default = 18 }\n\
            on = { type = \"date\" }\n\
            [queries]\nq = { file = \"q.sql\", rows = \"many\" }";
        let report = Report::load(folder(manifest, "select :no").path())
            .unwrap()
            .unwrap();
        let given = |json: &str| serde_json::from_str(json).unwrap();
        let values = report.values(&given(r#"{"no":"A-1","on":null}"#)).unwrap();
        assert_eq!(values.len(), 2);
        assert_eq!(values[1].1.text, "18");
        let exact = report
            .values(&given(r#"{"no":"A","rate":45250.50}"#))
            .unwrap();
        assert_eq!(exact[1].1.json, "45250.50");
        let wrong = report.values(&given(r#"{"rate":"1","on":"today","x":1}"#));
        assert_eq!(wrong.unwrap_err().len(), 4);
    }

    #[test]
    fn a_definition_is_written_and_read_back() {
        let definition = Definition {
            batch: None,
            connection: "billing".into(),
            params: vec![ParamDefinition {
                name: "no".into(),
                kind: ParamKind::Number,
                required: true,
                default: "7".into(),
            }],
            entries: vec![
                EntryDefinition {
                    name: "invoice".into(),
                    rows: Rows::One,
                    sql: "select * from invoices where no = :no\n".into(),
                    records: String::new(),
                    path: String::new(),
                    file: "queries/invoice.sql".into(),
                    email: String::new(),
                    password: String::new(),
                },
                EntryDefinition {
                    name: "items".into(),
                    rows: Rows::Many,
                    sql: String::new(),
                    records: "data.items".into(),
                    path: "invoices/{no}".into(),
                    file: String::new(),
                    email: String::new(),
                    password: String::new(),
                },
            ],
        };
        let (manifest, files) = definition.written("queries").unwrap();
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("queries")).unwrap();
        std::fs::write(folder.path().join(MANIFEST), manifest).unwrap();
        for (file, sql) in files {
            std::fs::write(folder.path().join(file), sql).unwrap();
        }
        let read = Definition::read(folder.path(), MANIFEST).unwrap();
        assert_eq!(read, Some(definition.clone()));

        let mut wrong = definition;
        wrong.entries[0].sql = "select :who".into();
        assert!(wrong.written("queries").unwrap_err().contains(":who"));
    }
}
