//! Review comments, and the copy of a document without them.

use std::path::Path;

use tauri::{AppHandle, Manager, State};
use typesmith_engine::{Comment, CommentOp, comments, without_comments};
use typesmith_workspace::write_safely;

use crate::{App, Snapshot, files, home, snapshot};

#[tauri::command]
pub fn comments_list(app: State<App>, id: u32) -> Result<Vec<Comment>, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    Ok(comments(tab.document.text()))
}

#[tauri::command]
pub fn comment(app: State<App>, id: u32, op: CommentOp, cursor: usize) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    let cursor = tab
        .document
        .comment(&op, cursor)
        .map_err(|_| "A comment cannot go here. Select words in the text.")?;
    Ok(snapshot(&workspace, Some(cursor)))
}

/// Writes the document without its comments to a chosen file.
#[tauri::command]
pub async fn save_clean_copy(handle: AppHandle, id: u32) -> Result<bool, String> {
    let app = handle.state::<App>();
    let (text, name, path) = {
        let workspace = app.workspace.lock().unwrap();
        let tab = workspace.tab(id).map_err(|e| e.to_string())?;
        let path = tab.path().map(Path::to_owned);
        (without_comments(tab.document.text()), tab.name(), path)
    };
    let stem = Path::new(&name)
        .file_stem()
        .map_or_else(|| "document".into(), |s| s.to_string_lossy().into_owned());
    let mut dialog = files(&handle)
        .add_filter("Typst", &["typ"])
        .set_file_name(format!("{stem}-clean.typ"));
    let folder = path.as_deref().and_then(Path::parent).map(Path::to_owned);
    if let Some(folder) = folder.or_else(|| home(&handle)) {
        dialog = dialog.set_directory(folder);
    }
    let Some(file) = dialog.blocking_save_file() else {
        return Ok(false);
    };
    let chosen = file.into_path().map_err(|e| e.to_string())?;
    // The document itself must keep its comments.
    if path.is_some_and(|p| p.canonicalize().ok() == chosen.canonicalize().ok()) {
        return Err("Choose another name: this is the document itself.".into());
    }
    write_safely(&chosen, text.as_bytes())
        .map_err(|e| format!("Could not save {}: {e}", chosen.display()))?;
    Ok(true)
}
