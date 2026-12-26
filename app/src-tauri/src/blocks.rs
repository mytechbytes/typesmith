//! Shared blocks: pieces of Typst kept in Studio's library and copied beside
//! each report that uses them, so that a published report carries its own.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager};
use typesmith_workspace::write_safely;

use crate::{App, Data, Snapshot, current};

const FOLDER: &str = "blocks";
/// The first line of a copy. Only such files are brought up to date.
const MARK: &str = "// TypeSmith shared block: ";
const MOST: usize = 200_000;

#[derive(Debug, PartialEq, Serialize)]
pub struct Block {
    name: String,
    text: String,
}

/// A name is also a file name.
fn file_of(name: &str) -> Result<String, String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if name.is_empty() || name.len() > 60 || !name.chars().all(plain) {
        return Err("Name a block with letters, digits, - and _ only.".into());
    }
    Ok(format!("{name}.typ"))
}

fn failed(path: &Path, error: impl std::fmt::Display) -> String {
    format!("Cannot use {}: {error}", path.display())
}

/// The blocks of the library, by name.
fn list(library: &Path) -> Result<Vec<Block>, String> {
    let entries = match std::fs::read_dir(library) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(failed(library, e)),
    };
    let mut blocks = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| failed(library, e))?.path();
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if path.extension().is_some_and(|e| e == "typ") && file_of(name).is_ok() {
            let text = std::fs::read_to_string(&path).map_err(|e| failed(&path, e))?;
            blocks.push(Block {
                name: name.to_owned(),
                text,
            });
        }
    }
    blocks.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(blocks)
}

fn save(library: &Path, name: &str, text: &str) -> Result<(), String> {
    let path = library.join(file_of(name)?);
    if text.len() > MOST {
        return Err("That is too long for a block.".into());
    }
    std::fs::create_dir_all(library).map_err(|e| failed(library, e))?;
    write_safely(&path, text.as_bytes()).map_err(|e| failed(&path, e))
}

fn copy_of(name: &str, text: &str) -> String {
    format!("{MARK}{name}\n{text}")
}

/// Puts the block beside a document. A file of the user's own is left alone.
fn copy_into(library: &Path, name: &str, folder: &Path) -> Result<(), String> {
    let file = file_of(name)?;
    let from = library.join(&file);
    let text = std::fs::read_to_string(&from).map_err(|e| failed(&from, e))?;
    let folder = folder.join(FOLDER);
    std::fs::create_dir_all(&folder).map_err(|e| failed(&folder, e))?;
    let path = folder.join(file);
    if std::fs::read_to_string(&path).is_ok_and(|held| !held.starts_with(MARK)) {
        return Err(format!(
            "{} is a file of your own. Give the block another name.",
            path.display()
        ));
    }
    write_safely(&path, copy_of(name, &text).as_bytes()).map_err(|e| failed(&path, e))
}

/// Brings the copies beside a document up to date with the library. A block
/// that is no longer in the library keeps its copy.
fn refresh(library: &Path, folder: &Path) -> Result<(), String> {
    for block in list(library)? {
        let path = folder.join(FOLDER).join(file_of(&block.name)?);
        let Ok(held) = std::fs::read_to_string(&path) else {
            continue;
        };
        let wanted = copy_of(&block.name, &block.text);
        if held.starts_with(MARK) && held != wanted {
            write_safely(&path, wanted.as_bytes()).map_err(|e| failed(&path, e))?;
        }
    }
    Ok(())
}

fn library(handle: &AppHandle) -> Option<PathBuf> {
    handle.state::<Data>().0.as_ref().map(|d| d.join(FOLDER))
}

/// Before a document is opened, published or exported.
pub fn update(handle: &AppHandle, folder: &Path) -> Result<(), String> {
    match library(handle) {
        Some(library) => refresh(&library, folder),
        None => Ok(()),
    }
}

#[tauri::command]
pub fn block_list(handle: AppHandle) -> Result<Vec<Block>, String> {
    library(&handle).map_or(Ok(Vec::new()), |library| list(&library))
}

/// Keeps a block, and brings the copies of the open documents up to date.
#[tauri::command]
pub fn block_save(handle: AppHandle, name: String, text: String) -> Result<Vec<Block>, String> {
    let library = library(&handle).ok_or("There is nowhere to keep blocks.")?;
    save(&library, &name, &text)?;
    let folders: Vec<PathBuf> = {
        let app = handle.state::<App>();
        let workspace = app.workspace.lock().unwrap();
        let paths = workspace.tabs().iter().filter_map(|t| t.path());
        paths
            .filter_map(|p| p.parent().map(Path::to_owned))
            .collect()
    };
    for folder in folders {
        refresh(&library, &folder)?;
    }
    list(&library)
}

/// Takes a block out of the library. Reports keep their copies.
#[tauri::command]
pub fn block_delete(handle: AppHandle, name: String) -> Result<Vec<Block>, String> {
    let library = library(&handle).ok_or("There is nowhere to keep blocks.")?;
    let path = library.join(file_of(&name)?);
    std::fs::remove_file(&path).map_err(|e| failed(&path, e))?;
    list(&library)
}

#[tauri::command]
pub async fn block_insert(
    handle: AppHandle,
    id: u32,
    at: usize,
    name: String,
) -> Result<Snapshot, String> {
    let app = handle.state::<App>();
    if !crate::data::saved(&handle, id)? {
        return Ok(current(&app, None));
    }
    let library = library(&handle).ok_or("There is nowhere to keep blocks.")?;
    let file = file_of(&name)?;
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    let folder = tab.path().and_then(Path::parent);
    copy_into(&library, &name, folder.ok_or("Save the document first.")?)?;
    let to = tab
        .document
        .insert_include(at, &format!("{FOLDER}/{file}"))
        .map_err(|_| "A block cannot go here. Click in the body of the page, outside its header and footer.")?;
    Ok(crate::snapshot(&workspace, Some(to)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_follows_the_library_and_a_file_of_ones_own_is_left() {
        let folder = tempfile::tempdir().unwrap();
        let (library, report) = (folder.path().join("library"), folder.path().join("report"));
        assert!(save(&library, "../x", "a").is_err());
        save(&library, "footer", "one").unwrap();
        save(&library, "letterhead", "mine").unwrap();
        std::fs::create_dir_all(report.join(FOLDER)).unwrap();
        std::fs::write(report.join("blocks/letterhead.typ"), "own").unwrap();
        assert!(copy_into(&library, "letterhead", &report).is_err());
        copy_into(&library, "footer", &report).unwrap();
        save(&library, "footer", "two").unwrap();
        refresh(&library, &report).unwrap();
        let read = |name: &str| std::fs::read_to_string(report.join(name)).unwrap();
        assert_eq!(
            read("blocks/footer.typ"),
            "// TypeSmith shared block: footer\ntwo"
        );
        assert_eq!(read("blocks/letterhead.typ"), "own");
        assert_eq!(list(&library).unwrap().len(), 2);
    }
}
