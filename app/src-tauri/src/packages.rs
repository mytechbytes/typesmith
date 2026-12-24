//! Packages a document imports, downloaded only when the user says so.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager, State};
use typesmith_engine::Packages;

use crate::App;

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
