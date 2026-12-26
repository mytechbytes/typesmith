//! A report as one file (`.tsreport`, a ZIP): the document, what it reads, its
//! data queries and the connection they use. It opens in Studio, and a server
//! takes it as it is.
//!
//! An open one is unpacked into a folder of the app's own, and packed again
//! each time something in it is saved.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use typesmith_connect::report::MANIFEST;
use typesmith_connect::{Connection, Definition, Source};
use typesmith_engine::{CONNECTIONS, data_setup, unpack, zip};
use typesmith_workspace::write_safely;

use crate::{App, connections, datasets, files, home};

pub const EXTENSION: &str = "tsreport";

/// The document's name inside the file, which a server looks for.
const ENTRY: &str = "report.typ";
/// Says which file a folder was unpacked from. Hidden, so never packed.
const SOURCE: &str = ".tsreport.json";
const MAX_BYTES: usize = 200_000_000;

#[derive(Serialize, Deserialize)]
struct Origin {
    file: PathBuf,
    /// The document's name in the folder.
    document: String,
    /// The file as last read or written, to notice another program's changes.
    stamp: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Carried {
    #[serde(default)]
    connections: BTreeMap<String, Held>,
}

#[derive(Serialize, Deserialize)]
struct Held {
    #[serde(flatten)]
    source: Source,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    secret: Option<String>,
}

/// A connection that a report file can add here.
#[derive(Serialize)]
pub struct Offered {
    name: String,
    kind: &'static str,
    /// A password or token is needed, and the file does not bring it.
    ask: bool,
}

/// FNV-1a: the same on every run and computer.
fn stamp(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn origin(folder: &Path) -> Option<Origin> {
    serde_json::from_str(&std::fs::read_to_string(folder.join(SOURCE)).ok()?).ok()
}

pub fn is_unpacked(folder: &Path) -> bool {
    origin(folder).is_some()
}

fn remember(folder: &Path, origin: &Origin) -> Result<(), String> {
    let text = serde_json::to_string(origin).map_err(|e| e.to_string())?;
    write_safely(&folder.join(SOURCE), text.as_bytes()).map_err(|e| e.to_string())
}

fn carried(folder: &Path) -> Result<Carried, String> {
    match std::fs::read_to_string(folder.join(CONNECTIONS)) {
        Ok(text) => toml::from_str(&text).map_err(|e| format!("{CONNECTIONS}: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Carried::default()),
        Err(e) => Err(format!("Cannot read {CONNECTIONS}: {e}")),
    }
}

/// Where the report file at `file` is unpacked to, and its document there.
fn place(data: &Path, file: &Path) -> (PathBuf, String) {
    let stem = file
        .file_stem()
        .map_or_else(|| "report".into(), |s| s.to_string_lossy().into_owned());
    let key = stamp(file.to_string_lossy().as_bytes());
    (
        data.join("reports").join(format!("{stem}-{key:016x}")),
        format!("{stem}.typ"),
    )
}

/// Unpacks a report file, and gives the document to open.
pub fn open(data: &Path, file: &Path, already_open: &[PathBuf]) -> Result<PathBuf, String> {
    let file = file
        .canonicalize()
        .map_err(|e| format!("Cannot read {}: {e}", file.display()))?;
    let (folder, document) = place(data, &file);
    let target = folder.join(&document);
    // Unsaved work in an open one is not thrown away.
    if already_open.contains(&target) {
        return Ok(target);
    }
    let packed =
        std::fs::read(&file).map_err(|e| format!("Cannot read {}: {e}", file.display()))?;
    let fresh = folder.with_extension("opening");
    let _ = std::fs::remove_dir_all(&fresh);
    let unpacked = unpack(&packed, &fresh, MAX_BYTES).and_then(|()| {
        std::fs::rename(fresh.join(ENTRY), fresh.join(&document))
            .map_err(|_| format!("{} is not a report file.", file.display()))?;
        remember(
            &fresh,
            &Origin {
                file: file.clone(),
                document: document.clone(),
                stamp: stamp(&packed),
            },
        )
    });
    let placed = unpacked.and_then(|()| {
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::rename(&fresh, &folder).map_err(|e| e.to_string())
    });
    let _ = std::fs::remove_dir_all(&fresh);
    placed.map(|()| target)
}

/// Every file of a folder, by its path from there. Hidden ones are left.
fn all(folder: &Path, prefix: &str, out: &mut BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("Cannot read {}: {e}", folder.display());
    for entry in std::fs::read_dir(folder).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = format!("{prefix}{name}");
        let kind = entry.file_type().map_err(failed)?;
        if kind.is_dir() {
            all(&entry.path(), &format!("{path}/"), out)?;
        } else if kind.is_file() {
            out.insert(path, std::fs::read(entry.path()).map_err(failed)?);
        }
    }
    Ok(())
}

/// Writes the connection that the folder's report names into `connections`,
/// from this computer's list. What was there for it stays otherwise.
fn carry(
    handle: &AppHandle,
    folder: &Path,
    held: &mut Carried,
    include_secret: bool,
) -> Result<(), String> {
    let Some(definition) = Definition::read(folder, MANIFEST)? else {
        return Ok(());
    };
    let name = definition.connection;
    held.connections.retain(|held, _| *held == name);
    if let Some((Connection { source, .. }, secret)) = connections::ready(handle, &name)? {
        let secret = secret.filter(|_| include_secret);
        held.connections.insert(name, Held { source, secret });
    } else if !include_secret && let Some(kept) = held.connections.get_mut(&name) {
        kept.secret = None;
    }
    Ok(())
}

fn written(held: &Carried) -> Result<Vec<u8>, String> {
    toml::to_string(held)
        .map(String::into_bytes)
        .map_err(|e| format!("Cannot write {CONNECTIONS}: {e}"))
}

/// Packs the folder of an open report file back into it.
pub fn keep(handle: &AppHandle, id: u32) -> Result<(), String> {
    let app = handle.state::<App>();
    let Some(folder) = datasets::folder(&app, id)? else {
        return Ok(());
    };
    let Some(mut from) = origin(&folder) else {
        return Ok(());
    };
    let shown = from.file.display();
    match std::fs::read(&from.file) {
        Ok(now) if stamp(&now) != from.stamp => {
            return Err(format!(
                "{shown} was changed by another program. Export the report to a new file."
            ));
        }
        _ => {}
    }
    let mut packed = BTreeMap::new();
    all(&folder, "", &mut packed)?;
    let text = packed
        .remove(&from.document)
        .ok_or("The report's document is missing.")?;
    // Fonts and packages it has come to use since are added where the document
    // can be laid out.
    let bundle = {
        let mut renderer = app.renderer.lock().unwrap();
        renderer.set_root(Some(folder.clone()));
        renderer.bundle(&String::from_utf8_lossy(&text))
    };
    for (name, bytes) in bundle.map(|b| b.files).unwrap_or_default() {
        if name.starts_with("fonts/") || name.starts_with("packages/") {
            packed.entry(name).or_insert(bytes);
        }
    }
    packed.insert(ENTRY.to_owned(), text);
    // Whether the file has a password was chosen when it was exported.
    let mut held = carried(&folder)?;
    let had = Definition::read(&folder, MANIFEST)?
        .is_some_and(|d| !held.connections.contains_key(&d.connection));
    if had {
        carry(handle, &folder, &mut held, false)?;
        let text = written(&held)?;
        write_safely(&folder.join(CONNECTIONS), &text).map_err(|e| e.to_string())?;
        packed.insert(CONNECTIONS.to_owned(), text);
    }
    let files: Vec<(String, Vec<u8>)> = packed.into_iter().collect();
    let zipped = zip(&files)?;
    write_safely(&from.file, &zipped).map_err(|e| format!("Could not save {shown}: {e}"))?;
    from.stamp = stamp(&zipped);
    remember(&folder, &from)
}

/// The report file's connection of this name, to offer to save it here.
pub fn offered(folder: &Path, name: &str) -> Result<Option<Offered>, String> {
    Ok(carried(folder)?
        .connections
        .remove(name)
        .map(|held| Offered {
            name: name.to_owned(),
            kind: match held.source {
                Source::Json { .. } => "json",
                Source::Csv { .. } => "csv",
                Source::Rest(_) => "rest",
                Source::Postgres(_) => "postgres",
                Source::Mysql(_) => "mysql",
                Source::Sqlserver(_) => "sqlserver",
                Source::Sqlite(_) => "sqlite",
                Source::Mongodb(_) => "mongodb",
                Source::Oracle(_) => "oracle",
            },
            ask: held.source.takes_secret() && held.secret.is_none(),
        }))
}

/// Saves the connection a report file brought to this computer's list.
#[tauri::command]
pub async fn report_add_connection(
    handle: AppHandle,
    id: u32,
    name: String,
    secret: Option<String>,
) -> Result<(), String> {
    let folder = datasets::folder(&handle.state::<App>(), id)?.ok_or("Open the report first.")?;
    let held = carried(&folder)?
        .connections
        .remove(&name)
        .ok_or("The report file has no such connection.")?;
    let connection = Connection {
        name,
        source: held.source,
    };
    connections::add(&handle, connection, secret.or(held.secret))
}

/// The open document and all it needs, as one file.
#[tauri::command]
pub async fn export_report(
    handle: AppHandle,
    id: u32,
    include_secret: bool,
    include_data: bool,
) -> Result<Option<String>, String> {
    let app = handle.state::<App>();
    let (text, path) = {
        let workspace = app.workspace.lock().unwrap();
        let tab = workspace.tab(id).map_err(|e| e.to_string())?;
        (
            tab.document.text().to_owned(),
            tab.path().map(Path::to_owned),
        )
    };
    let path = path.ok_or("Save the document before exporting it.")?;
    let folder = path.parent().ok_or("Save the document first.")?.to_owned();
    crate::blocks::update(&handle, &folder)?;
    let bundle = {
        let mut renderer = app.renderer.lock().unwrap();
        renderer.set_root(Some(folder.clone()));
        renderer.bundle(&text)?
    };
    let mut packed: BTreeMap<String, Vec<u8>> = bundle.files.into_iter().collect();
    if let Some(setup) = data_setup(&text) {
        let data = include_data
            .then(|| crate::data::text(&app, id))
            .transpose()?
            .flatten();
        // The document cannot be laid out without its data file.
        packed.insert(
            setup.file,
            data.unwrap_or_else(|| "{}\n".into()).into_bytes(),
        );
    }
    let mut held = carried(&folder)?;
    carry(&handle, &folder, &mut held, include_secret)?;
    if !held.connections.is_empty() {
        packed.insert(CONNECTIONS.to_owned(), written(&held)?);
    }

    let stem = path
        .file_stem()
        .map_or_else(|| "report".into(), |s| s.to_string_lossy().into_owned());
    let mut dialog = files(&handle)
        .add_filter("TypeSmith report", &[EXTENSION])
        .set_file_name(format!("{stem}.{EXTENSION}"));
    if let Some(start) = home(&handle) {
        dialog = dialog.set_directory(start);
    }
    let Some(chosen) = dialog.blocking_save_file() else {
        return Ok(None);
    };
    let chosen = chosen.into_path().map_err(|e| e.to_string())?;
    let files: Vec<(String, Vec<u8>)> = packed.into_iter().collect();
    write_safely(&chosen, &zip(&files)?)
        .map_err(|e| format!("Could not save {}: {e}", chosen.display()))?;
    Ok(Some(chosen.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_file_opens_into_a_folder_of_its_own() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("bill.tsreport");
        let packed = zip(&[(ENTRY.into(), b"Hello".to_vec())]).unwrap();
        std::fs::write(&file, packed).unwrap();
        let data = folder.path().join("data");

        let document = open(&data, &file, &[]).unwrap();
        assert!(document.ends_with("bill.typ"));
        assert_eq!(std::fs::read_to_string(&document).unwrap(), "Hello");
        assert!(is_unpacked(document.parent().unwrap()));
        // One that is open keeps what is in its folder.
        std::fs::write(&document, "changed").unwrap();
        let again = open(&data, &file, std::slice::from_ref(&document)).unwrap();
        assert_eq!(std::fs::read_to_string(again).unwrap(), "changed");

        std::fs::write(&file, "not a zip").unwrap();
        assert!(open(&data, &file, &[]).is_err());
        assert_eq!(std::fs::read_to_string(&document).unwrap(), "changed");
    }

    #[test]
    fn a_connection_is_written_and_read_back() {
        let source: Source = serde_json::from_str(
            r#"{"type":"rest","url":"https://a.example/","headers":{"Accept":"b"},"auth":{"kind":"bearer"}}"#,
        )
        .unwrap();
        let database: Source =
            serde_json::from_str(r#"{"type":"postgres","host":"h","database":"d","user":"u"}"#)
                .unwrap();
        let mut held = Carried::default();
        held.connections.insert(
            "web".into(),
            Held {
                source: source.clone(),
                secret: Some("made-up".into()),
            },
        );
        held.connections.insert(
            "db".into(),
            Held {
                source: database.clone(),
                secret: None,
            },
        );
        let text = String::from_utf8(written(&held).unwrap()).unwrap();
        let mut read: Carried = toml::from_str(&text).unwrap();
        let web = read.connections.remove("web").unwrap();
        assert_eq!(
            (web.source, web.secret.as_deref()),
            (source, Some("made-up"))
        );
        assert_eq!(read.connections.remove("db").unwrap().source, database);
    }
}
