//! What a document reads from a connection: `report.toml` and its SQL files,
//! beside the document. The same code runs them here and on the server.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use indexmap::IndexMap;
use serde::Serialize;
use serde_json::value::RawValue;
use tauri::{AppHandle, Manager};
use typesmith_connect::report::{MANIFEST, ParamKind};
use typesmith_connect::{Connection, Definition, Limits, Origin, Report, gather};
use typesmith_workspace::write_safely;

use crate::{App, connections, data, package};

const LIMITS: Limits = Limits {
    rows: 10_000,
    timeout: Duration::from_secs(60),
};

/// New SQL files go here.
const QUERIES: &str = "queries";

#[derive(Serialize)]
pub struct Info {
    definition: Option<Definition>,
    /// Why it could not be read.
    problem: Option<String>,
    /// The connection a report file brought, when there is none of its name
    /// here.
    carried: Option<package::Offered>,
    /// The document was opened from a single report file.
    from_file: bool,
}

/// The folder of a document that has been saved.
pub(crate) fn folder(app: &App, id: u32) -> Result<Option<PathBuf>, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    Ok(tab.path().and_then(Path::parent).map(Path::to_owned))
}

#[tauri::command]
pub async fn report_info(handle: AppHandle, id: u32) -> Result<Info, String> {
    let mut info = Info {
        definition: None,
        problem: None,
        carried: None,
        from_file: false,
    };
    let Some(folder) = folder(&handle.state::<App>(), id)? else {
        return Ok(info);
    };
    match Definition::read(&folder, MANIFEST) {
        Ok(definition) => info.definition = definition,
        Err(problem) => info.problem = Some(problem),
    }
    info.from_file = package::is_unpacked(&folder);
    if let Some(definition) = &info.definition
        && connections::ready(&handle, &definition.connection)?.is_none()
    {
        info.carried = package::offered(&folder, &definition.connection)?;
    }
    Ok(info)
}

/// Writes the definition beside the document. One that reads nothing removes
/// what was there.
fn write(folder: &Path, definition: &Definition) -> Result<(), String> {
    let before = Definition::read(folder, MANIFEST).ok().flatten();
    let empty = definition.connection.is_empty() && definition.entries.is_empty();
    let files = if empty {
        match std::fs::remove_file(folder.join(MANIFEST)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("Could not remove {MANIFEST}: {e}"));
            }
            _ => Vec::new(),
        }
    } else {
        let (manifest, files) = definition.written(QUERIES)?;
        let save = |name: &str, text: &str| {
            let path = folder.join(name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            write_safely(&path, text.as_bytes()).map_err(|e| format!("Could not save {name}: {e}"))
        };
        for (name, sql) in &files {
            save(name, sql)?;
        }
        save(MANIFEST, &manifest)?;
        files
    };
    // Only our own SQL files that are no longer named are removed.
    for entry in before.into_iter().flat_map(|d| d.entries) {
        let ours = entry.file == format!("{QUERIES}/{}.sql", entry.name);
        if ours && !files.iter().any(|(name, _)| *name == entry.file) {
            let _ = std::fs::remove_file(folder.join(&entry.file));
        }
    }
    Ok(())
}

/// `false` when the document was not saved, so has nowhere to keep it.
#[tauri::command]
pub async fn report_save(
    handle: AppHandle,
    id: u32,
    definition: Definition,
) -> Result<bool, String> {
    if !data::saved(&handle, id)? {
        return Ok(false);
    }
    let folder = folder(&handle.state::<App>(), id)?.ok_or("Save the document first.")?;
    write(&folder, &definition)?;
    package::keep(&handle, id)?;
    Ok(true)
}

/// What was typed for each parameter, as the values a request would send.
fn given(
    definition: &Definition,
    typed: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, Box<RawValue>>, String> {
    let mut values = BTreeMap::new();
    for param in &definition.params {
        let Some(text) = typed.get(&param.name).map(|t| t.trim()) else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        let json = match param.kind {
            ParamKind::Text | ParamKind::Date => serde_json::to_string(text),
            ParamKind::Number | ParamKind::Boolean => Ok(text.to_owned()),
        }
        .map_err(|e| e.to_string())?;
        let raw = RawValue::from_string(json)
            .map_err(|_| format!("The parameter {} does not suit its type.", param.name))?;
        values.insert(param.name.clone(), raw);
    }
    Ok(values)
}

/// JSON set out to be read, with every number as it was written.
fn pretty(json: &str) -> String {
    let mut out = String::with_capacity(json.len() * 2);
    let (mut depth, mut quoted, mut escaped) = (0_usize, false, false);
    let line = |out: &mut String, depth| {
        out.push('\n');
        out.extend(std::iter::repeat_n("  ", depth));
    };
    let mut chars = json.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            out.push(c);
            quoted = escaped || c != '"';
            escaped = !escaped && c == '\\';
            continue;
        }
        match c {
            '"' => {
                quoted = true;
                out.push(c);
            }
            '{' | '[' => {
                out.push(c);
                while chars.next_if(|c| c.is_whitespace()).is_some() {}
                if let Some(end) = chars.next_if(|c| matches!(c, '}' | ']')) {
                    out.push(end);
                } else {
                    depth += 1;
                    line(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                line(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                line(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    out
}

type Object = IndexMap<String, Box<RawValue>>;

/// The document's data with what was fetched put into it; other names stay.
fn merged(old: Option<&str>, fetched: &str) -> Result<String, String> {
    let mut data: Object = match old.map(str::trim).filter(|t| !t.is_empty()) {
        Some(text) => serde_json::from_str(text).map_err(|_| {
            "The document's data file is not a JSON object. Correct it first.".to_owned()
        })?,
        None => Object::new(),
    };
    let new: Object = serde_json::from_str(fetched).map_err(|e| e.to_string())?;
    data.extend(new);
    let text = serde_json::to_string(&data).map_err(|e| e.to_string())?;
    Ok(format!("{}\n", pretty(&text)))
}

/// Reads the data as the server would. With `fill` it is also put into the
/// document's data.
#[tauri::command]
pub async fn report_data(
    handle: AppHandle,
    id: u32,
    definition: Definition,
    values: BTreeMap<String, String>,
    fill: bool,
) -> Result<Option<String>, String> {
    let (manifest, files) = definition.written(QUERIES)?;
    let report = Report::parse(&manifest, |name| {
        files
            .iter()
            .find(|(file, _)| file == name)
            .map(|(_, sql)| sql.clone())
            .ok_or(format!("Cannot read {name}."))
    })?;
    let (Connection { source, .. }, secret) = connections::ready(&handle, &report.connection)?
        .ok_or(format!(
            "There is no connection called {} on this computer.",
            report.connection
        ))?;
    let values = report
        .values(&given(&definition, &values)?)
        .map_err(|problems| problems.join(" "))?;
    if fill && !data::saved(&handle, id)? {
        return Ok(None);
    }
    let origin = Origin::Saved(&source, secret.as_deref());
    let found = gather(&report, &values, origin, LIMITS)
        .await
        .map_err(|e| match e.detail {
            // It is the user's own connection, so its words are theirs to see.
            Some(detail) => format!("{} {detail}", e.message),
            None => e.message,
        })?;
    if !fill {
        return Ok(Some(pretty(&found)));
    }
    let app = handle.state::<App>();
    let folder = folder(&app, id)?.ok_or("Save the document first.")?;
    write(&folder, &definition)?;
    let text = merged(data::text(&app, id)?.as_deref(), &found)?;
    data::write_data(&app, id, &text)?;
    package::keep(&handle, id)?;
    Ok(Some(pretty(&found)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use typesmith_connect::report::{EntryDefinition, Rows};

    #[test]
    fn numbers_and_other_names_stay_as_written() {
        let old = r#"{"note": "a, {b}", "total": 1.50, "items": []}"#;
        let new = r#"{"items":[{"q":1234567890123.45}],"none":{}}"#;
        assert_eq!(
            merged(Some(old), new).unwrap(),
            "{\n  \"note\": \"a, {b}\",\n  \"total\": 1.50,\n  \"items\": [\n    {\n      \
             \"q\": 1234567890123.45\n    }\n  ],\n  \"none\": {}\n}\n"
        );
        assert!(merged(Some("[1]"), new).is_err());
    }

    #[test]
    fn a_saved_definition_leaves_no_old_query_behind() {
        let folder = tempfile::tempdir().unwrap();
        let entry = |name: &str| EntryDefinition {
            name: name.into(),
            rows: Rows::Many,
            sql: "select 1".into(),
            records: String::new(),
            path: String::new(),
            file: String::new(),
            email: String::new(),
            password: String::new(),
        };
        let mut definition = Definition {
            connection: "c".into(),
            params: Vec::new(),
            entries: vec![entry("a"), entry("b")],
            batch: None,
        };
        write(folder.path(), &definition).unwrap();
        let there = |name: &str| folder.path().join(name).exists();
        assert!(there("queries/a.sql") && there("queries/b.sql"));
        definition.entries.remove(0);
        write(folder.path(), &definition).unwrap();
        assert!(!there("queries/a.sql") && there("queries/b.sql"));
        write(folder.path(), &Definition::default()).unwrap();
        assert!(!there(MANIFEST) && !there("queries/b.sql"));
    }
}
