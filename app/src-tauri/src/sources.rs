//! The file of sources beside a document, which its citations are read from.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use typesmith_engine::{
    Citation, CiteOp, Format, SourceRecord, citations, merge_sources, remove_source, save_source,
    sources,
};
use typesmith_workspace::{Tab, write_safely};

use crate::data::{beside, saved};
use crate::{App, Snapshot, current, files, home, snapshot};

#[derive(Serialize)]
pub struct SourcesInfo {
    file: Option<String>,
    sources: Vec<SourceRecord>,
    cites: Vec<Citation>,
    style: Option<String>,
    problem: Option<String>,
}

/// The file the document names, or the one it would.
fn name_of(tab: &Tab) -> Option<String> {
    citations(tab.document.text()).file.or_else(|| {
        let stem = tab.path()?.file_stem()?.to_string_lossy().into_owned();
        let bib = format!("{stem}.sources.bib");
        Some(match beside(tab, &bib) {
            Some(path) if path.exists() => bib,
            _ => format!("{stem}.sources.yml"),
        })
    })
}

struct Library {
    name: String,
    path: PathBuf,
    format: Format,
    text: String,
}

fn open(tab: &Tab) -> Result<Library, String> {
    let name = name_of(tab).ok_or("Save the document first.")?;
    let elsewhere = || format!("{name} is not a .bib or .yml file beside the document.");
    let path = beside(tab, &name).ok_or_else(elsewhere)?;
    let format = Format::of(&name).ok_or_else(elsewhere)?;
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("Could not read {name}: {error}")),
    };
    Ok(Library {
        name,
        path,
        format,
        text,
    })
}

fn store(library: &Library, text: &str) -> Result<(), String> {
    write_safely(&library.path, text.as_bytes())
        .map_err(|e| format!("Could not save {}: {e}", library.path.display()))
}

#[tauri::command]
pub fn sources_info(app: State<App>, id: u32) -> Result<SourcesInfo, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    let found = citations(tab.document.text());
    let read =
        name_of(tab).map(|_| open(tab).and_then(|library| sources(&library.text, library.format)));
    let (sources, problem) = match read {
        Some(Ok(sources)) => (sources, None),
        Some(Err(problem)) => (Vec::new(), Some(problem)),
        None => (Vec::new(), None),
    };
    Ok(SourcesInfo {
        file: name_of(tab),
        sources,
        cites: found.cites,
        style: found.style,
        problem,
    })
}

#[tauri::command]
pub async fn write_source(
    handle: AppHandle,
    id: u32,
    key: Option<String>,
    fields: BTreeMap<String, String>,
) -> Result<bool, String> {
    if !saved(&handle, id)? {
        return Ok(false);
    }
    let app = handle.state::<App>();
    let workspace = app.workspace.lock().unwrap();
    let library = open(workspace.tab(id).map_err(|e| e.to_string())?)?;
    let (text, _) = save_source(&library.text, library.format, key.as_deref(), &fields)?;
    store(&library, &text)?;
    Ok(true)
}

#[tauri::command]
pub fn delete_source(app: State<App>, id: u32, key: String) -> Result<(), String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    if citations(tab.document.text())
        .cites
        .iter()
        .any(|c| c.key == key)
    {
        return Err("The document cites this source. Remove those citations first.".into());
    }
    let library = open(tab)?;
    let text = remove_source(&library.text, library.format, &key)?;
    // Typst cannot read a list of nothing that a document still names.
    if text.trim().is_empty() && citations(tab.document.text()).file.is_some() {
        return Err("This is the only source, and the document lists it.".into());
    }
    store(&library, &text)
}

/// Brings in a chosen file: as the document's sources if it has none yet,
/// otherwise the records that are not already there.
#[tauri::command]
pub async fn import_sources(handle: AppHandle, id: u32) -> Result<Option<usize>, String> {
    if !saved(&handle, id)? {
        return Ok(None);
    }
    let mut dialog = files(&handle).add_filter("Sources", &["bib", "yml", "yaml"]);
    if let Some(home) = home(&handle) {
        dialog = dialog.set_directory(home);
    }
    let Some(file) = dialog.blocking_pick_file() else {
        return Ok(None);
    };
    let picked = file.into_path().map_err(|e| e.to_string())?;
    let other = std::fs::read_to_string(&picked)
        .map_err(|e| format!("Could not read {}: {e}", picked.display()))?;
    let other_format = picked
        .to_str()
        .and_then(Format::of)
        .ok_or("Choose a .bib or .yml file.")?;

    let app = handle.state::<App>();
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    let mut library = open(tab)?;
    // With nothing to keep, the file is taken as it is, in its own format.
    if library.text.trim().is_empty() && citations(tab.document.text()).file.is_none() {
        let added = sources(&other, other_format)?.len();
        if other_format == Format::Bib {
            let stem = library.name.trim_end_matches(".sources.yml").to_owned();
            library.path = beside(tab, &format!("{stem}.sources.bib"))
                .ok_or("The sources cannot be saved here.")?;
        }
        store(&library, &other)?;
        return Ok(Some(added));
    }
    let (text, added) = merge_sources(&library.text, library.format, &other, other_format)?;
    store(&library, &text)?;
    Ok(Some(added))
}

#[tauri::command]
pub async fn cite(
    handle: AppHandle,
    id: u32,
    mut op: CiteOp,
    cursor: usize,
) -> Result<Snapshot, String> {
    let app = handle.state::<App>();
    if matches!(op, CiteOp::Cite { .. }) && !saved(&handle, id)? {
        return Ok(current(&app, None));
    }
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    if let CiteOp::Cite { key, file, .. } = &mut op {
        let library = open(tab)?;
        if !sources(&library.text, library.format)?
            .iter()
            .any(|s| s.key == *key)
        {
            return Err("That source is no longer in the file.".into());
        }
        *file = library.name;
    }
    let cursor = tab
        .document
        .cite(&op, cursor)
        .map_err(|_| "A citation cannot go here, or its page is not written properly.")?;
    Ok(snapshot(&workspace, Some(cursor)))
}
