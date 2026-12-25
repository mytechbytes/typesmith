//! `report.toml`: the queries that make a report's data, and its parameters.
//!
//! A query is written with `:name` for a parameter, and `:query.column` for a
//! value of an earlier query that returns one row. Values are sent to the
//! database apart from the SQL, never pasted into it.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;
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
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Text,
    Number,
    Boolean,
    Date,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ParamEntry {
    #[serde(rename = "type")]
    kind: Kind,
    #[serde(default)]
    required: bool,
    default: Option<toml::Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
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
    file: String,
    rows: Rows,
}

/// Where a placeholder's value comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Param(String),
    Column { query: String, column: String },
}

#[derive(Debug)]
pub struct Query {
    pub name: String,
    pub rows: Rows,
    /// With `$1`, `$2` … in place of the names.
    pub sql: String,
    pub sources: Vec<Source>,
}

#[derive(Debug)]
struct Param {
    name: String,
    kind: Kind,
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
}

#[derive(Debug)]
pub struct Report {
    pub connection: String,
    params: Vec<Param>,
    pub queries: Vec<Query>,
}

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
fn is_over(sql: &str, mut at: usize) -> bool {
    let bytes = sql.as_bytes();
    while at < bytes.len() {
        let comment = sql[at..].starts_with("--") || sql[at..].starts_with("/*");
        match skipped(sql, at).filter(|_| comment) {
            Some(end) => at = end,
            None if bytes[at] == b';' || bytes[at].is_ascii_whitespace() => at += 1,
            None => return false,
        }
    }
    true
}

/// Replaces each `:name` with `$n`, noting where each value comes from.
fn placeholders(sql: &str) -> Result<(String, Vec<Source>), String> {
    let bytes = sql.as_bytes();
    let word_end = |from: usize| from + bytes[from..].iter().take_while(|b| is_word(**b)).count();
    let mut out = String::new();
    let mut sources: Vec<Source> = Vec::new();
    let (mut copied, mut at, mut end_of_sql) = (0, 0, sql.len());
    while at < bytes.len() {
        if let Some(end) = skipped(sql, at) {
            at = end;
        } else if bytes[at] == b';' {
            // The query goes inside another, so it cannot keep its end.
            if !is_over(sql, at) {
                return Err("Write one SELECT in each file.".into());
            }
            end_of_sql = at;
            break;
        } else if bytes[at..].starts_with(b"::") {
            at += 2;
        } else if bytes[at] == b':'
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
            let number = match sources.iter().position(|s| *s == source) {
                Some(found) => found + 1,
                None => {
                    sources.push(source);
                    sources.len()
                }
            };
            out.push_str(&sql[copied..at]);
            out.push_str(&format!("${number}"));
            (copied, at) = (end, end);
        } else if bytes[at] == b'$' && bytes.get(at + 1).is_some_and(u8::is_ascii_digit) {
            return Err("Write :name for a value, not $1.".into());
        } else {
            at += 1;
        }
    }
    out.push_str(&sql[copied..end_of_sql]);
    Ok((out, sources))
}

/// A default written in the manifest.
fn defaulted(kind: Kind, value: &toml::Value) -> Option<Value> {
    let text = match (kind, value) {
        (Kind::Text, toml::Value::String(s)) => s.clone(),
        (Kind::Date, toml::Value::String(s)) if is_date(s) => s.clone(),
        (Kind::Date, toml::Value::Datetime(d)) if is_date(&d.to_string()) => d.to_string(),
        (Kind::Number, toml::Value::Integer(n)) => n.to_string(),
        (Kind::Number, toml::Value::Float(n)) if n.is_finite() => n.to_string(),
        (Kind::Boolean, toml::Value::Boolean(b)) => b.to_string(),
        _ => return None,
    };
    let json = match kind {
        Kind::Text | Kind::Date => serde_json::to_string(&text).ok()?,
        Kind::Number | Kind::Boolean => text.clone(),
    };
    Some(Value { text, json })
}

/// A value sent with a request. Numbers keep the digits they were sent with.
fn sent(kind: Kind, raw: &RawValue) -> Option<Value> {
    let json = raw.get().to_owned();
    let text = match kind {
        Kind::Text => serde_json::from_str(&json).ok()?,
        Kind::Date => serde_json::from_str::<String>(&json)
            .ok()
            .filter(|d| is_date(d))?,
        Kind::Number => json
            .starts_with(|c: char| c == '-' || c.is_ascii_digit())
            .then(|| json.clone())?,
        Kind::Boolean => matches!(json.as_str(), "true" | "false").then(|| json.clone())?,
    };
    Some(Value { text, json })
}

impl Report {
    /// The report of a template folder, `None` if it has no queries.
    pub fn load(folder: &Path) -> Result<Option<Self>, String> {
        let text = match std::fs::read_to_string(folder.join(MANIFEST)) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("Cannot read {MANIFEST}: {e}")),
        };
        let manifest: Manifest = toml::from_str(&text).map_err(|e| format!("{MANIFEST}: {e}"))?;
        let inside = folder.canonicalize().map_err(|e| e.to_string())?;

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
            let unreadable = |e| format!("Cannot read {}: {e}", entry.file);
            let file = folder
                .join(&entry.file)
                .canonicalize()
                .map_err(unreadable)?;
            if !file.starts_with(&inside) {
                return Err(format!("{} is outside the template.", entry.file));
            }
            let text = std::fs::read_to_string(file).map_err(unreadable)?;
            let (sql, sources) = placeholders(&text).map_err(|e| format!("{}: {e}", entry.file))?;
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
                    return Err(format!("{}: {what}.", entry.file));
                }
            }
            queries.push(Query {
                name,
                rows: entry.rows,
                sql,
                sources,
            });
        }
        if queries.is_empty() {
            return Err(format!("{MANIFEST} has no queries."));
        }
        Ok(Some(Self {
            connection: manifest.connection,
            params,
            queries,
        }))
    }

    /// Each parameter, with a value to show where it goes.
    pub fn parameters(&self) -> Vec<Parameter> {
        self.params
            .iter()
            .map(|p| {
                let (kind, sample) = match p.kind {
                    Kind::Text => ("text", "\"text\""),
                    Kind::Number => ("number", "0"),
                    Kind::Boolean => ("boolean", "false"),
                    Kind::Date => ("date", "\"2026-01-31\""),
                };
                let value = p.default.as_ref().map_or(sample, |d| d.json.as_str());
                Parameter {
                    name: p.name.clone(),
                    kind,
                    required: p.required,
                    sample: value.to_owned(),
                }
            })
            .collect()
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
                            Kind::Text => "text",
                            Kind::Number => "a number",
                            Kind::Boolean => "true or false",
                            Kind::Date => "a date written as 2026-12-23",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_numbers_outside_strings_and_comments() {
        let (sql, sources) = placeholders(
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
        assert!(placeholders("select $1").is_err());
        let ended = placeholders("select 1 ; -- done\n/* and */\n").unwrap();
        assert_eq!(ended.0, "select 1 ");
        assert!(placeholders("select 1; delete from t").is_err());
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
}
