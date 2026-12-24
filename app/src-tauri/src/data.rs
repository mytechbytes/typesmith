//! The JSON file beside a document that its fields are read from.

use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use typesmith_engine::{DataField, DataOp, Edit, data_fields, data_file, typed_field};
use typesmith_workspace::{Tab, write_safely};

use crate::{App, Snapshot, current, files, home, save_tab, snapshot};

#[derive(Serialize)]
pub struct DataInfo {
    /// The data file's name, once the document has or could have one.
    file: Option<String>,
    /// What it holds.
    text: Option<String>,
    fields: Vec<DataField>,
}

/// Only a plain file beside the document is ever read or written.
fn beside(tab: &Tab, file: &str) -> Option<PathBuf> {
    let mut parts = Path::new(file).components();
    let plain = matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none();
    let folder = tab.path()?.parent()?;
    plain.then(|| folder.join(file))
}

/// The file the document names, or the one it would.
fn name_of(tab: &Tab) -> Option<String> {
    data_file(tab.document.text()).or_else(|| {
        let stem = tab.path()?.file_stem()?.to_string_lossy().into_owned();
        Some(format!("{stem}.data.json"))
    })
}

fn checked(text: &str) -> Result<(), String> {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(serde_json::Value::Object(_)) => Ok(()),
        Ok(_) => Err("The data must be a JSON object: { \"name\": value, … }".into()),
        Err(error) => Err(format!("That is not valid JSON: {error}")),
    }
}

fn store(tab: &Tab, text: &str) -> Result<(), String> {
    checked(text)?;
    let path = name_of(tab)
        .and_then(|file| beside(tab, &file))
        .ok_or("This document's data file cannot be changed here.")?;
    write_safely(&path, text.as_bytes())
        .map_err(|e| format!("Could not save {}: {e}", path.display()))
}

#[tauri::command]
pub fn data_info(app: State<App>, id: u32) -> Result<DataInfo, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    let file = name_of(tab);
    let text = file
        .as_deref()
        .and_then(|f| beside(tab, f))
        .and_then(|path| std::fs::read_to_string(path).ok());
    Ok(DataInfo {
        file,
        text,
        fields: data_fields(tab.document.text()),
    })
}

/// Data lives beside the document, so it needs a folder first.
fn saved(handle: &AppHandle, id: u32) -> Result<bool, String> {
    let has_folder = || -> Result<bool, String> {
        let app = handle.state::<App>();
        let workspace = app.workspace.lock().unwrap();
        Ok(workspace
            .tab(id)
            .map_err(|e| e.to_string())?
            .path()
            .is_some())
    };
    Ok(has_folder()? || save_tab(handle, id, false)? && has_folder()?)
}

#[tauri::command]
pub async fn data_field(handle: AppHandle, id: u32, mut op: DataOp) -> Result<Snapshot, String> {
    let app = handle.state::<App>();
    if matches!(op, DataOp::Insert { .. }) && !saved(&handle, id)? {
        return Ok(current(&app, None));
    }
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    if let DataOp::Insert { file, .. } = &mut op {
        *file = name_of(tab).ok_or("Save the document first.")?;
        // A document that names a missing file cannot be laid out.
        if beside(tab, file).is_some_and(|path| !path.exists()) {
            store(tab, "{}\n")?;
        }
    }
    let (_, to) = tab
        .document
        .data_field(&op)
        .map_err(|_| "A field cannot go or be changed here.".to_owned())?;
    Ok(snapshot(&workspace, Some(to)))
}

#[tauri::command]
pub fn save_data(app: State<App>, id: u32, text: String) -> Result<(), String> {
    let workspace = app.workspace.lock().unwrap();
    store(workspace.tab(id).map_err(|e| e.to_string())?, &text)
}

/// Copies a chosen JSON file over the document's data.
#[tauri::command]
pub async fn load_data(handle: AppHandle, id: u32) -> Result<(), String> {
    if !saved(&handle, id)? {
        return Ok(());
    }
    let mut dialog = files(&handle).add_filter("JSON", &["json"]);
    if let Some(home) = home(&handle) {
        dialog = dialog.set_directory(home);
    }
    let Some(file) = dialog.blocking_pick_file() else {
        return Ok(());
    };
    let picked = file.into_path().map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(&picked)
        .map_err(|e| format!("Could not read {}: {e}", picked.display()))?;
    save_data(handle.state::<App>(), id, text)
}

/// Turns `{{path}}`, typed or pasted, into a field. Each is its own undo step,
/// so that undo gives the braces back. An unsaved document keeps the text.
pub fn bind_typed(tab: &mut Tab, edit: &Edit, cursor: usize) -> usize {
    let from = match edit {
        Edit::Insert { at, text } if text.ends_with('}') => *at,
        Edit::Paste { from, .. } => *from,
        _ => return cursor,
    };
    let Some(file) = name_of(tab) else {
        return cursor;
    };
    let mut cursor = cursor;
    let mut end = cursor;
    while end > from {
        let Some(at) = tab.document.text()[..end].rfind("}}").map(|i| i + 2) else {
            break;
        };
        if at <= from {
            break;
        }
        end = at - 2;
        let Some(found) = typed_field(tab.document.text(), at) else {
            continue;
        };
        if beside(tab, &file).is_some_and(|path| !path.exists()) && store(tab, "{}\n").is_err() {
            break;
        }
        let length = tab.document.text().len();
        let op = DataOp::Insert {
            from: found.from,
            to: found.to,
            path: found.path,
            file: file.clone(),
        };
        if tab.document.data_field(&op).is_ok() {
            // Everything from the field on moved by the change in length.
            cursor = (cursor + tab.document.text().len()).saturating_sub(length);
            end = found.from + tab.document.text().len().saturating_sub(length);
        }
    }
    cursor
}

/// Takes the data along when a document is saved somewhere else.
pub fn carry(app: &App, id: u32, before: Option<&Path>, chosen: &Path) {
    let workspace = app.workspace.lock().unwrap();
    let Ok(tab) = workspace.tab(id) else { return };
    let Some(file) = data_file(tab.document.text()) else {
        return;
    };
    if let (Some(before), Some(target)) = (before, beside(tab, &file))
        && chosen.parent() != Some(before)
        && !target.exists()
    {
        // A missing source leaves the problem for the page to report.
        let _ = std::fs::copy(before.join(&file), target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use typesmith_workspace::Workspace;

    fn paths(tab: &Tab) -> Vec<String> {
        data_fields(tab.document.text())
            .into_iter()
            .map(|f| f.path)
            .collect()
    }

    #[test]
    fn typed_and_pasted_braces_become_fields() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("letter.typ");
        std::fs::write(&file, "Hi {{name} and {{a}}, {{b.c}}.").unwrap();
        let mut workspace = Workspace::new(None);
        let id = workspace.open(&file).unwrap();
        let tab = workspace.tab_mut(id).unwrap();

        let typed = Edit::Insert {
            at: 10,
            text: "}".into(),
        };
        let cursor = tab.document.apply(&typed).unwrap();
        let cursor = bind_typed(tab, &typed, cursor);
        assert_eq!(paths(tab), ["name"]);
        assert!(tab.document.text()[..cursor].ends_with("#data-field(\"name\")"));
        assert!(folder.path().join("letter.data.json").exists());

        // A paste binds every pair of braces in what was pasted.
        let start = tab.document.text().rfind(" and ").unwrap();
        let end = tab.document.text().len();
        let pasted = Edit::Paste {
            from: start,
            to: end,
            blocks: typesmith_engine::fragment("x {{a}} y {{b.c}} z", 0, 19),
        };
        let cursor = tab.document.apply(&pasted).unwrap();
        let cursor = bind_typed(tab, &pasted, cursor);
        assert_eq!(paths(tab), ["name", "a", "b.c"]);
        assert!(
            tab.document.text()[..cursor].ends_with(" z"),
            "{}",
            tab.document.text()
        );
    }
}
