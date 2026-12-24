//! A file of sources, BibTeX or Hayagriva YAML. A record is changed in place,
//! field by field, so that whatever the form does not show is left as written.

use std::collections::BTreeMap;
use std::ops::Range;

use hayagriva::io::{from_biblatex_str, from_yaml_str, to_yaml_str};
use serde::Serialize;
use serde_yaml::{Mapping, Value};

/// What the form edits. `type` comes besides.
pub const FIELDS: [&str; 10] = [
    "title",
    "author",
    "year",
    "publisher",
    "journal",
    "volume",
    "issue",
    "pages",
    "url",
    "doi",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Bib,
    Yaml,
}

impl Format {
    pub fn of(file: &str) -> Option<Self> {
        let extension = file.rsplit_once('.')?.1.to_ascii_lowercase();
        match extension.as_str() {
            "bib" => Some(Format::Bib),
            "yml" | "yaml" => Some(Format::Yaml),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SourceRecord {
    pub key: String,
    /// The form's fields that the record holds, and `type`. Several authors
    /// are separated by `; `.
    pub fields: BTreeMap<String, String>,
}

/// Checks that Typst will be able to read the whole file.
fn check(text: &str, format: Format) -> Result<(), String> {
    if text.trim().is_empty() {
        return Ok(());
    }
    match format {
        Format::Yaml => from_yaml_str(text).map(drop).map_err(|e| e.to_string()),
        Format::Bib => from_biblatex_str(text).map(drop).map_err(|errors| {
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ")
        }),
    }
}

/// The keys of a file's records, in the order written.
pub fn keys(text: &str, format: Format) -> Vec<String> {
    records(text, format).into_iter().map(|r| r.key).collect()
}

struct Record {
    key: String,
    range: Range<usize>,
}

fn records(text: &str, format: Format) -> Vec<Record> {
    match format {
        Format::Yaml => yaml_records(text),
        Format::Bib => bib_records(text).into_iter().map(|r| r.record).collect(),
    }
}

/// Every source in the file.
pub fn sources(text: &str, format: Format) -> Result<Vec<SourceRecord>, String> {
    check(text, format)?;
    Ok(match format {
        Format::Yaml => yaml_records(text)
            .into_iter()
            .filter_map(|r| yaml_fields(&text[r.range]).map(|fields| (r.key, fields)))
            .map(|(key, fields)| SourceRecord { key, fields })
            .collect(),
        Format::Bib => bib_records(text)
            .into_iter()
            .map(|r| SourceRecord {
                key: r.record.key.clone(),
                fields: r.shown(text),
            })
            .collect(),
    })
}

/// A key from the first author and the year, unlike those in use.
pub fn new_key(fields: &BTreeMap<String, String>, used: &[String]) -> String {
    let get = |name: &str| fields.get(name).map_or("", String::as_str);
    let author = get("author").split(';').next().unwrap_or_default();
    let name = match author.split_once(',') {
        Some((family, _)) => family,
        None => author.split_whitespace().next_back().unwrap_or_default(),
    };
    let plain = |s: &str| {
        s.chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_lowercase()
    };
    let mut stem = plain(name);
    if stem.is_empty() {
        stem = plain(get("title").split_whitespace().next().unwrap_or_default());
    }
    if stem.is_empty() {
        stem = "source".into();
    }
    stem.push_str(&plain(get("year")));
    std::iter::once(stem.clone())
        .chain((b'a'..=b'z').map(|c| format!("{stem}{}", c as char)))
        .chain((2..).map(|n| format!("{stem}-{n}")))
        .find(|key| !used.contains(key))
        .expect("numbers do not run out")
}

/// Writes the changed fields of the record `key`, or adds a record when there is
/// no key. An empty value removes a field. Returns the file and the key.
pub fn save(
    text: &str,
    format: Format,
    key: Option<&str>,
    fields: &BTreeMap<String, String>,
) -> Result<(String, String), String> {
    check(text, format)?;
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let found = sources(text, format)?;
    let (mut out, key) = match key {
        Some(key) => {
            let old = found
                .iter()
                .find(|s| s.key == key)
                .ok_or("That source is no longer in the file.")?;
            let mut out = text.to_owned();
            for name in ["type"].into_iter().chain(FIELDS) {
                let Some(value) = fields.get(name).map(|v| v.trim()) else {
                    continue;
                };
                if old.fields.get(name).map_or("", String::as_str) == value {
                    continue;
                }
                out = match format {
                    Format::Yaml => yaml_set(&out, key, name, value)?,
                    Format::Bib => bib_set(&out, key, name, value)?,
                };
            }
            (out, key.to_owned())
        }
        None => {
            if fields.get("title").is_none_or(|t| t.trim().is_empty()) {
                return Err("A source needs a title.".into());
            }
            let key = new_key(fields, &keys(text, format));
            let gap = match text {
                "" => String::new(),
                t if t.ends_with('\n') => eol.to_owned(),
                _ => eol.repeat(2),
            };
            let kind = fields.get("type").map_or("misc", String::as_str);
            let record = match format {
                Format::Yaml => {
                    let mut record = format!("{key}:\n  type: {}\n", yaml_kind(kind));
                    let mut mapping = Mapping::new();
                    for name in FIELDS {
                        let value = fields.get(name).map_or("", |v| v.trim());
                        yaml_put(&mut mapping, name, value, kind);
                    }
                    if !mapping.is_empty() {
                        let body = serde_yaml::to_string(&mapping).map_err(|e| e.to_string())?;
                        for line in body.lines() {
                            record.push_str(&format!("  {line}\n"));
                        }
                    }
                    record
                }
                Format::Bib => {
                    let mut record = format!("@{}{{{key},\n", bib_kind(kind));
                    for name in FIELDS {
                        let value = fields.get(name).map_or("", |v| v.trim());
                        if !value.is_empty() {
                            let field = bib_name(name, kind);
                            record.push_str(&format!(
                                "  {field} = {{{}}},\n",
                                bib_value(name, value)
                            ));
                        }
                    }
                    record.push_str("}\n");
                    record
                }
            };
            (format!("{text}{gap}{}", record.replace('\n', eol)), key)
        }
    };
    check(&out, format).map_err(|e| format!("The source could not be written: {e}"))?;
    if !out.ends_with('\n') {
        out.push_str(eol);
    }
    Ok((out, key))
}

/// The file without the record `key`.
pub fn remove(text: &str, format: Format, key: &str) -> Result<String, String> {
    let record = records(text, format)
        .into_iter()
        .find(|r| r.key == key)
        .ok_or("That source is no longer in the file.")?;
    let mut range = record.range;
    let rest = &text[range.end..];
    range.end += rest.len() - rest.trim_start_matches(['\r', '\n']).len();
    let mut out = text.to_owned();
    out.replace_range(range, "");
    check(&out, format)?;
    Ok(out)
}

/// Adds the records of another file whose keys are not already here. Returns the
/// file and how many were added.
pub fn merge(
    text: &str,
    format: Format,
    other: &str,
    other_format: Format,
) -> Result<(String, usize), String> {
    check(text, format)?;
    check(other, other_format)?;
    let used = keys(text, format);
    let added: Vec<String> = match (format, other_format) {
        (Format::Yaml, Format::Bib) => {
            let library = from_biblatex_str(other).map_err(|_| "That file could not be read.")?;
            let converted = to_yaml_str(&library).map_err(|e| e.to_string())?;
            return merge(text, format, &converted, Format::Yaml);
        }
        (Format::Bib, Format::Yaml) => {
            return Err("This document's sources are BibTeX; YAML cannot be added to them.".into());
        }
        _ => records(other, other_format)
            .into_iter()
            .filter(|r| !used.contains(&r.key))
            .map(|r| other[r.range].trim_end().to_owned())
            .collect(),
    };
    let mut out = text.trim_end().to_owned();
    for record in &added {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(record);
    }
    out.push('\n');
    check(&out, format)?;
    Ok((out, added.len()))
}

// Hayagriva YAML. A record is a key at the margin and the lines indented below.

fn yaml_records(text: &str) -> Vec<Record> {
    let mut out: Vec<Record> = Vec::new();
    let mut open: Option<(String, usize, usize)> = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with([' ', '\t']) {
            if let Some(record) = &mut open {
                record.2 = offset;
            }
            continue;
        }
        if let Some((key, from, to)) = open.take() {
            out.push(Record {
                key,
                range: from..to,
            });
        }
        if line.starts_with('#') || line.starts_with("---") {
            continue;
        }
        if let Some((key, _)) = line.split_once(':') {
            let key = key.trim().trim_matches(['"', '\'']).to_owned();
            open = Some((key, start, offset));
        }
    }
    if let Some((key, from, to)) = open {
        out.push(Record {
            key,
            range: from..to,
        });
    }
    out
}

fn mapping_of(record: &str) -> Option<Mapping> {
    match serde_yaml::from_str::<Value>(record).ok()? {
        Value::Mapping(top) => match top.into_iter().next()?.1 {
            Value::Mapping(fields) => Some(fields),
            _ => None,
        },
        _ => None,
    }
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Mapping(m) => m.get("name").or_else(|| m.get("value")).and_then(scalar),
        _ => None,
    }
}

fn person(value: &Value) -> Option<String> {
    if let Value::Mapping(m) = value {
        let name = m.get("name").and_then(scalar)?;
        return Some(match m.get("given-name").and_then(scalar) {
            Some(given) => format!("{name}, {given}"),
            None => name,
        });
    }
    scalar(value)
}

fn yaml_value(fields: &Mapping, name: &str) -> Option<String> {
    let parent = || match fields.get("parent")? {
        Value::Mapping(m) => Some(m),
        _ => None,
    };
    match name {
        "type" => fields
            .get("type")
            .and_then(scalar)
            .map(|k| k.to_lowercase()),
        "author" => match fields.get("author")? {
            Value::Sequence(all) => {
                Some(all.iter().filter_map(person).collect::<Vec<_>>().join("; "))
            }
            one => person(one),
        },
        "year" => fields
            .get("date")
            .and_then(scalar)
            .map(|d| d.chars().take(4).collect()),
        "journal" => parent()?.get("title").and_then(scalar),
        "volume" | "issue" => parent()
            .and_then(|p| p.get(name))
            .or_else(|| fields.get(name))
            .and_then(scalar),
        "pages" => fields.get("page-range").and_then(scalar),
        "doi" => match fields.get("serial-number")? {
            Value::Mapping(m) => m.get("doi").and_then(scalar),
            _ => None,
        },
        _ => fields.get(name).and_then(scalar),
    }
}

fn yaml_fields(record: &str) -> Option<BTreeMap<String, String>> {
    let fields = mapping_of(record)?;
    Some(
        ["type"]
            .into_iter()
            .chain(FIELDS)
            .filter_map(|name| Some((name.to_owned(), yaml_value(&fields, name)?)))
            .collect(),
    )
}

fn yaml_kind(kind: &str) -> String {
    let mut chars = kind.chars();
    chars
        .next()
        .map(|c| c.to_ascii_uppercase().to_string() + chars.as_str())
        .unwrap_or_default()
}

/// The key a form field is kept under.
fn yaml_key<'a>(fields: &Mapping, name: &'a str) -> &'a str {
    let in_parent = matches!(fields.get("parent"), Some(Value::Mapping(_)));
    match name {
        "year" => "date",
        "pages" => "page-range",
        "doi" => "serial-number",
        "journal" => "parent",
        "volume" | "issue" if in_parent => "parent",
        _ => name,
    }
}

/// Puts a form field's value into a record's mapping.
fn yaml_put(fields: &mut Mapping, name: &str, value: &str, kind: &str) {
    let key = yaml_key(fields, name);
    let text = |v: &str| Value::String(v.to_owned());
    let written = match name {
        "author" => {
            let people: Vec<Value> = value
                .split(';')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(text)
                .collect();
            match people.len() {
                0 => None,
                1 => people.into_iter().next(),
                _ => Some(Value::Sequence(people)),
            }
        }
        _ => (!value.is_empty()).then(|| {
            value
                .parse::<u32>()
                .ok()
                .filter(|_| matches!(name, "year" | "volume" | "issue"))
                .map_or_else(|| text(value), |n| Value::Number(n.into()))
        }),
    };
    // Some fields sit inside a mapping of their own.
    let inner = match key {
        "parent" => Some(if name == "journal" { "title" } else { name }),
        "serial-number" => Some("doi"),
        _ => None,
    };
    let Some(inner) = inner else {
        match written {
            Some(written) => fields.insert(text(key), written),
            None => fields.remove(key),
        };
        return;
    };
    let mut within = match fields.get(key) {
        Some(Value::Mapping(m)) => m.clone(),
        _ => Mapping::new(),
    };
    match written {
        Some(written) => {
            if key == "parent" && within.is_empty() {
                let of = if kind == "article" {
                    "periodical"
                } else {
                    "book"
                };
                within.insert(text("type"), text(of));
            }
            within.insert(text(inner), written);
        }
        None => {
            within.remove(inner);
        }
    }
    if within.is_empty() || within.len() == 1 && within.contains_key("type") {
        fields.remove(key);
    } else {
        fields.insert(text(key), Value::Mapping(within));
    }
}

/// Rewrites the lines of one field within one record.
fn yaml_set(text: &str, key: &str, name: &str, value: &str) -> Result<String, String> {
    let record = yaml_records(text)
        .into_iter()
        .find(|r| r.key == key)
        .ok_or("That source is no longer in the file.")?;
    let body = &text[record.range.clone()];
    let mut fields =
        mapping_of(body).ok_or("This source is written in a way the form cannot change.")?;
    let target = yaml_key(&fields, name).to_owned();
    let kind = yaml_value(&fields, "type").unwrap_or_default();
    if name == "type" {
        fields.insert("type".into(), yaml_kind(value).into());
    } else {
        yaml_put(&mut fields, name, value, &kind);
    }

    let lines: Vec<&str> = body.split_inclusive('\n').collect();
    let indent_of = |line: &str| line.len() - line.trim_start_matches(' ').len();
    let indent = lines
        .iter()
        .skip(1)
        .find(|l| !l.trim().is_empty())
        .map(|l| indent_of(l))
        .filter(|&i| i > 0)
        .ok_or("This source is written in a way the form cannot change.")?;
    // Where the field's own lines are, if it has any.
    let mut offset = 0;
    let mut span: Option<Range<usize>> = None;
    for line in &lines {
        let start = offset;
        offset += line.len();
        let level = indent_of(line);
        let rest = line.trim();
        let starts = level == indent
            && rest
                .split_once(':')
                .is_some_and(|(k, _)| k.trim_matches(['"', '\'']) == target);
        match &mut span {
            None if starts => span = Some(start..offset),
            Some(found)
                if found.end == start
                    && (level > indent
                        || level == indent && rest.starts_with('-')
                        || rest.is_empty()) =>
            {
                found.end = offset;
            }
            _ => {}
        }
    }
    let eol = if body.contains("\r\n") { "\r\n" } else { "\n" };
    let mut written = String::new();
    if let Some(new) = fields.get(target.as_str()) {
        let mut one = Mapping::new();
        one.insert(target.as_str().into(), new.clone());
        for line in serde_yaml::to_string(&one)
            .map_err(|e| e.to_string())?
            .lines()
        {
            written.push_str(&format!("{}{line}{eol}", " ".repeat(indent)));
        }
    }
    let span = span.unwrap_or(body.len()..body.len());
    let mut changed = body.to_owned();
    if span.start == body.len() && !body.ends_with('\n') {
        written.insert_str(0, eol);
    }
    changed.replace_range(span, &written);
    let mut out = text.to_owned();
    out.replace_range(record.range, &changed);
    Ok(out)
}

// BibTeX. `@type{key, name = {value}, …}`.

struct BibField {
    name: String,
    /// The whole field, its comma included.
    whole: Range<usize>,
    value: Range<usize>,
}

struct BibRecord {
    record: Record,
    kind: String,
    kind_range: Range<usize>,
    fields: Vec<BibField>,
    /// The closing brace.
    close: usize,
}

/// Where a value starting at `at` ends.
fn value_end(text: &str, at: usize) -> usize {
    let mut depth = 0i32;
    let mut quoted = false;
    let mut escaped = false;
    for (i, c) in text[at..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' if depth == 0 => return at + i,
            '}' => depth -= 1,
            '"' if depth == 0 => quoted = !quoted,
            ',' if depth == 0 && !quoted => return at + i,
            _ => {}
        }
    }
    text.len()
}

fn bib_records(text: &str) -> Vec<BibRecord> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(found) = text[at..].find('@') {
        let start = at + found;
        at = start + 1;
        let Some(open) = text[at..].find(['{', '(']).map(|i| at + i) else {
            break;
        };
        let kind = text[at..open].trim().to_lowercase();
        if kind.is_empty() || !kind.chars().all(char::is_alphabetic) {
            continue;
        }
        if matches!(kind.as_str(), "string" | "preamble" | "comment") {
            continue;
        }
        let Some(comma) = text[open..].find(',').map(|i| open + i) else {
            break;
        };
        let key = text[open + 1..comma].trim().to_owned();
        let mut fields = Vec::new();
        let mut next = comma + 1;
        let close = loop {
            let rest = &text[next..];
            let skipped = rest.len() - rest.trim_start().len();
            let from = next + skipped;
            if text[from..].starts_with(['}', ')']) || from >= text.len() {
                break from;
            }
            let Some(equals) = text[from..].find('=').map(|i| from + i) else {
                break text.len();
            };
            let name = text[from..equals].trim().to_lowercase();
            let after = &text[equals + 1..];
            let value_start = equals + 1 + after.len() - after.trim_start().len();
            let end = value_end(text, value_start);
            let value = value_start..value_start + text[value_start..end].trim_end().len();
            next = end + usize::from(text[end..].starts_with(','));
            fields.push(BibField {
                name,
                whole: from..next,
                value,
            });
        };
        if close >= text.len() {
            break;
        }
        at = close + 1;
        out.push(BibRecord {
            record: Record {
                key,
                range: start..close + 1,
            },
            kind,
            kind_range: start + 1..open,
            fields,
            close,
        });
    }
    out
}

/// A value as words: without its delimiters, braces or escapes.
fn bib_plain(raw: &str) -> String {
    let inner = raw
        .strip_prefix('{')
        .and_then(|r| r.strip_suffix('}'))
        .or_else(|| raw.strip_prefix('"').and_then(|r| r.strip_suffix('"')))
        .unwrap_or(raw);
    let mut out = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek().is_some_and(|n| "&%#$_{}".contains(*n)) => {
                out.extend(chars.next());
            }
            '{' | '}' => {}
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn bib_value(name: &str, value: &str) -> String {
    let value = match name {
        "author" => value
            .split(';')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(" and "),
        _ => value.to_owned(),
    };
    // Addresses are taken as they are.
    let verbatim = matches!(name, "url" | "doi");
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '{' | '}' => {}
            '&' | '%' | '#' | '$' | '_' if !verbatim => out.extend(['\\', c]),
            _ => out.push(c),
        }
    }
    out
}

fn bib_kind(kind: &str) -> &str {
    match kind {
        "web" => "online",
        "chapter" => "inbook",
        other => other,
    }
}

fn bib_name<'a>(name: &'a str, kind: &str) -> &'a str {
    match name {
        "issue" => "number",
        "journal" if kind == "article" => "journal",
        "journal" => "booktitle",
        other => other,
    }
}

impl BibRecord {
    fn field(&self, name: &str) -> Option<&BibField> {
        let names: &[&str] = match name {
            "year" => &["year", "date"],
            "journal" => &["journal", "journaltitle", "booktitle"],
            "issue" => &["number", "issue"],
            other => &[other],
        };
        names
            .iter()
            .find_map(|n| self.fields.iter().find(|f| f.name == *n))
    }

    fn shown(&self, text: &str) -> BTreeMap<String, String> {
        let kind = match self.kind.as_str() {
            "online" => "web",
            "inbook" | "incollection" => "chapter",
            "techreport" => "report",
            "phdthesis" | "mastersthesis" => "thesis",
            other => other,
        };
        let mut out = BTreeMap::from([("type".to_owned(), kind.to_owned())]);
        for name in FIELDS {
            let Some(field) = self.field(name) else {
                continue;
            };
            let mut value = bib_plain(&text[field.value.clone()]);
            if name == "author" {
                value = value.split(" and ").collect::<Vec<_>>().join("; ");
            }
            if name == "year" {
                value = value.chars().take(4).collect();
            }
            out.insert(name.to_owned(), value);
        }
        out
    }
}

fn bib_set(text: &str, key: &str, name: &str, value: &str) -> Result<String, String> {
    let record = bib_records(text)
        .into_iter()
        .find(|r| r.record.key == key)
        .ok_or("That source is no longer in the file.")?;
    let mut out = text.to_owned();
    if name == "type" {
        out.replace_range(record.kind_range.clone(), bib_kind(value));
        return Ok(out);
    }
    match (record.field(name), value.is_empty()) {
        (Some(field), false) => {
            let written = format!("{{{}}}", bib_value(name, value));
            out.replace_range(field.value.clone(), &written);
        }
        (Some(field), true) => {
            // With the line it has to itself.
            let line = text[..field.whole.start].rfind('\n').map_or(0, |i| i + 1);
            let mut range = field.whole.clone();
            if text[line..range.start].trim().is_empty() {
                range.start = line;
                let rest = &text[range.end..];
                range.end += rest.find('\n').map_or(0, |i| i + 1);
            }
            out.replace_range(range, "");
        }
        (None, false) => {
            let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
            let body = text[..record.close].trim_end();
            let comma = if body.ends_with(',') { "" } else { "," };
            let field = bib_name(name, &record.kind);
            let added = format!("{comma}{eol}  {field} = {{{}}},", bib_value(name, value));
            out.replace_range(body.len()..body.len(), &added);
        }
        (None, true) => {}
    }
    Ok(out)
}
