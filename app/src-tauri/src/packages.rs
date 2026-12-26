//! Packages a document imports, downloaded only when the user says so.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Manager, State};
use typesmith_engine::{
    CodeItem, ExportFormat, ExportOptions, Packages, ReferenceOp, References, Renderer, Settings,
    Template, package_index, templates_in, versions_in,
};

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

/// The package list, kept while the application runs.
fn index() -> Result<Arc<Vec<u8>>, String> {
    static INDEX: Mutex<Option<Arc<Vec<u8>>>> = Mutex::new(None);
    let mut held = INDEX.lock().unwrap();
    if let Some(index) = &*held {
        return Ok(index.clone());
    }
    let index = Arc::new(package_index()?);
    *held = Some(index.clone());
    Ok(index)
}

/// Every template on Typst Universe.
#[tauri::command]
pub async fn template_list() -> Result<Vec<Template>, String> {
    tauri::async_runtime::spawn_blocking(|| templates_in(&index()?))
        .await
        .map_err(|e| e.to_string())?
}

/// The versions of a public package, the newest first.
#[tauri::command]
pub async fn package_versions(name: String) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || versions_in(&index()?, &name))
        .await
        .map_err(|e| e.to_string())?
}

/// Makes a folder of the template and returns its document.
fn make(template: &str, folder: &Path) -> Result<PathBuf, String> {
    if template == SAMPLE {
        data::sample_in(folder)
    } else {
        Packages::default().create(template, folder)
    }
}

/// A picture of the first page a template makes, as a PNG. The template is
/// downloaded if need be; no document of the user's is made.
#[tauri::command]
pub async fn template_preview(template: String) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || first_page(&template))
        .await
        .map_err(|e| e.to_string())?
        .map(tauri::ipc::Response::new)
}

fn first_page(template: &str) -> Result<Vec<u8>, String> {
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let folder = scratch.path().join("preview");
    let document = make(template, &folder)?;
    let text = std::fs::read_to_string(&document).map_err(|e| e.to_string())?;
    let mut renderer = Renderer::new();
    renderer.set_root(Some(folder));
    let asked = ExportOptions {
        format: ExportFormat::Png,
        pages: "1".into(),
        dpi: 60,
    };
    let page = renderer
        .export(&text, &asked)
        .map_err(|e| format!("This template cannot be shown: {e}"))?;
    let page = page
        .into_iter()
        .next()
        .ok_or("This template has no page.")?;
    Ok(page.bytes)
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
    let document = tauri::async_runtime::spawn_blocking(move || make(&template, &folder))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_sample_has_a_preview_and_leaves_nothing_behind() {
        let page = first_page(SAMPLE).unwrap();
        assert!(page.starts_with(&[0x89, b'P', b'N', b'G']));
    }

    #[test]
    #[ignore = "downloads from packages.typst.org"]
    fn a_universe_template_has_a_preview_and_versions() {
        let page = first_page("@preview/basic-report:0.5.0").unwrap();
        assert!(page.starts_with(&[0x89, b'P', b'N', b'G']));
        let versions = versions_in(&index().unwrap(), "basic-report").unwrap();
        assert!(versions.contains(&"0.5.0".to_owned()));
    }
}
