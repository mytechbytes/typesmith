//! Packages a document imports, downloaded only when the user says so.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager, State};
use typesmith_engine::{CodeItem, Packages, ReferenceOp, References, Settings, Template};

use crate::{App, Snapshot, current, data, files, home, snapshot};

fn contents(app: &App, id: u32) -> Result<(String, Option<PathBuf>), String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    let root = tab.path().and_then(Path::parent).map(Path::to_owned);
    Ok((tab.document.text().to_owned(), root))
}

#[tauri::command]
pub fn missing_packages(app: State<App>, id: u32) -> Result<Vec<String>, String> {
    let (text, root) = contents(&app, id)?;
    Ok(Packages::default().missing(&text, root.as_deref()))
}

/// Fetches what the document is missing and returns the packages downloaded.
#[tauri::command]
pub async fn download_packages(handle: AppHandle, id: u32) -> Result<Vec<String>, String> {
    let (text, root) = contents(&handle.state::<App>(), id)?;
    tauri::async_runtime::spawn_blocking(move || Packages::default().fetch(&text, root.as_deref()))
        .await
        .map_err(|e| e.to_string())?
}

/// The sample that needs no package.
const SAMPLE: &str = "gst-invoice";

/// Every template on Typst Universe.
#[tauri::command]
pub async fn template_list() -> Result<Vec<Template>, String> {
    tauri::async_runtime::spawn_blocking(typesmith_engine::templates)
        .await
        .map_err(|e| e.to_string())?
}

/// Asks for a name, makes a folder of it from the template, and opens the
/// document in it.
#[tauri::command]
pub async fn new_from_template(handle: AppHandle, template: String) -> Result<Snapshot, String> {
    let app = handle.state::<App>();
    let name = match template.strip_prefix("@preview/") {
        Some(package) => package.split(':').next().unwrap_or(package),
        None => &template,
    };
    let mut dialog = files(&handle).set_file_name(name);
    if let Some(home) = home(&handle) {
        dialog = dialog.set_directory(home);
    }
    let Some(chosen) = dialog.blocking_save_file() else {
        return Ok(current(&app, None));
    };
    let mut folder = chosen.into_path().map_err(|e| e.to_string())?;
    if folder.extension().is_some_and(|e| e == "typ") {
        folder.set_extension("");
    }
    let document = tauri::async_runtime::spawn_blocking(move || {
        if template == SAMPLE {
            data::sample_in(&folder)
        } else {
            Packages::default().create(&template, &folder)
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    let mut workspace = app.workspace.lock().unwrap();
    workspace.open(&document).map_err(|e| e.to_string())?;
    Ok(snapshot(&workspace, Some(0)))
}

/// The settings of the open document's template, if it has one installed.
#[tauri::command]
pub fn template_settings(app: State<App>, id: u32) -> Result<Option<Settings>, String> {
    let (text, _) = contents(&app, id)?;
    Ok(typesmith_engine::template_settings(
        &text,
        &Packages::default(),
    ))
}

#[tauri::command]
pub fn set_setting(
    app: State<App>,
    id: u32,
    path: Vec<String>,
    value: Option<String>,
    cursor: usize,
) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    let cursor = tab
        .document
        .set_setting(&path, value.as_deref(), cursor, &Packages::default())
        .map_err(|_| "That value does not suit this setting.")?;
    Ok(snapshot(&workspace, Some(cursor)))
}

#[tauri::command]
pub fn code_items(app: State<App>, id: u32) -> Result<Vec<CodeItem>, String> {
    Ok(typesmith_engine::code_items(&contents(&app, id)?.0))
}

/// A change made from the Code panel.
#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum ScriptOp {
    Change {
        at: usize,
        code: String,
    },
    Field {
        at: usize,
        name: String,
        value: String,
    },
    Insert {
        code: String,
    },
}

#[tauri::command]
pub fn script(app: State<App>, id: u32, op: ScriptOp, cursor: usize) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let document = &mut workspace.tab_mut(id).map_err(|e| e.to_string())?.document;
    let cursor = match &op {
        ScriptOp::Change { at, code } => document.change_code(*at, code, cursor),
        ScriptOp::Field { at, name, value } => document.set_code_field(*at, name, value, cursor),
        ScriptOp::Insert { code } => document.insert_code(cursor, code),
    }
    .map_err(|_| "That code is not complete, or cannot go here.")?;
    Ok(snapshot(&workspace, Some(cursor)))
}

#[tauri::command]
pub fn references(app: State<App>, id: u32) -> Result<References, String> {
    Ok(typesmith_engine::references(&contents(&app, id)?.0))
}

#[tauri::command]
pub fn reference(
    app: State<App>,
    id: u32,
    op: ReferenceOp,
    cursor: usize,
) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let document = &mut workspace.tab_mut(id).map_err(|e| e.to_string())?.document;
    let cursor = document
        .reference(&op, cursor)
        .map_err(|_| "That cannot go here.")?;
    Ok(snapshot(&workspace, Some(cursor)))
}
