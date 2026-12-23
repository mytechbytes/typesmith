//! Open documents and their files. Nothing here depends on the desktop shell.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use typesmith_engine::Document;

const BOM: &str = "\u{feff}";
const RECENT_LIMIT: usize = 10;

pub struct Tab {
    pub id: u32,
    pub document: Document,
    path: Option<PathBuf>,
    untitled: String,
    bom: bool,
    /// The file's bytes when last read or written, to notice outside changes.
    disk: Option<Vec<u8>>,
    /// The text held in the recovery file, if one exists.
    recovered: Option<String>,
}

impl Tab {
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn name(&self) -> String {
        self.path.as_deref().and_then(Path::file_name).map_or_else(
            || self.untitled.clone(),
            |n| n.to_string_lossy().into_owned(),
        )
    }
}

#[derive(Debug)]
pub enum Error {
    /// The file was changed by another program since it was read.
    ChangedOnDisk,
    /// The target is open in another tab.
    OpenElsewhere,
    NoSuchTab,
    /// The tab has never been saved and no path was given.
    NoPath,
    Failed(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ChangedOnDisk => f.write_str("The file was changed by another program."),
            Self::OpenElsewhere => f.write_str("That file is open in another tab."),
            Self::NoSuchTab => f.write_str("That document is no longer open."),
            Self::NoPath => f.write_str("Choose where to save the document."),
            Self::Failed(message) => f.write_str(message),
        }
    }
}

/// What a recovery file holds.
#[derive(Serialize, Deserialize)]
struct Recovery {
    path: Option<PathBuf>,
    untitled: String,
    bom: bool,
    text: String,
    saved: String,
}

pub struct Workspace {
    tabs: Vec<Tab>,
    active: Option<u32>,
    next_id: u32,
    /// Where recovery files and the recent list are kept.
    data: Option<PathBuf>,
    recent: Vec<PathBuf>,
}

impl Workspace {
    /// Opens the workspace and brings back documents that were not saved.
    pub fn new(data: Option<PathBuf>) -> Self {
        let recent = data
            .as_ref()
            .and_then(|d| fs::read(d.join("recent.json")).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let mut workspace = Self {
            tabs: Vec::new(),
            active: None,
            next_id: 1,
            data,
            recent,
        };
        workspace.restore();
        workspace
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn active(&self) -> Option<u32> {
        self.active
    }

    pub fn recent(&self) -> &[PathBuf] {
        &self.recent
    }

    pub fn tab(&self, id: u32) -> Result<&Tab, Error> {
        self.tabs
            .iter()
            .find(|t| t.id == id)
            .ok_or(Error::NoSuchTab)
    }

    pub fn tab_mut(&mut self, id: u32) -> Result<&mut Tab, Error> {
        self.tabs
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(Error::NoSuchTab)
    }

    pub fn activate(&mut self, id: u32) -> Result<(), Error> {
        self.tab(id)?;
        self.active = Some(id);
        Ok(())
    }

    /// A blank document named `untitle-NN.typ`, using the first free number.
    pub fn new_tab(&mut self) -> u32 {
        let untitled = (1..)
            .map(|n| format!("untitle-{n:02}.typ"))
            .find(|name| self.tabs.iter().all(|t| &t.name() != name))
            .expect("the numbers never run out");
        self.push(Tab {
            id: 0,
            document: Document::new(String::new()),
            path: None,
            untitled,
            bom: false,
            disk: None,
            recovered: None,
        })
    }

    /// Opens a file, or selects its tab if it is already open.
    pub fn open(&mut self, path: &Path) -> Result<u32, Error> {
        let failed =
            |e: io::Error| Error::Failed(format!("Could not open {}: {e}", path.display()));
        // Following links here means saving updates the real file.
        let path = fs::canonicalize(path).map_err(failed)?;
        if let Some(tab) = self.tabs.iter().find(|t| t.path.as_deref() == Some(&path)) {
            let id = tab.id;
            self.active = Some(id);
            return Ok(id);
        }
        let bytes = fs::read(&path).map_err(failed)?;
        let text = String::from_utf8(bytes.clone())
            .map_err(|_| Error::Failed(format!("{} is not a UTF-8 text file.", path.display())))?;
        let (bom, text) = match text.strip_prefix(BOM) {
            Some(rest) => (true, rest.to_owned()),
            None => (false, text),
        };
        self.remember(&path);
        Ok(self.push(Tab {
            id: 0,
            document: Document::new(text),
            path: Some(path),
            untitled: String::new(),
            bom,
            disk: Some(bytes),
            recovered: None,
        }))
    }

    /// Saves to the tab's file, or to `to` for Save As. `overwrite` accepts
    /// changes made to the file by another program.
    pub fn save(&mut self, id: u32, to: Option<&Path>, overwrite: bool) -> Result<(), Error> {
        let tab = self.tab(id)?;
        let path = match to {
            Some(to) => fs::canonicalize(to).unwrap_or_else(|_| to.to_owned()),
            None => tab.path.clone().ok_or(Error::NoPath)?,
        };
        if self
            .tabs
            .iter()
            .any(|t| t.id != id && t.path.as_deref() == Some(&path))
        {
            return Err(Error::OpenElsewhere);
        }
        if !overwrite && tab.path.as_deref() == Some(&path) {
            // A deleted file is simply written again.
            if let (Ok(now), Some(before)) = (fs::read(&path), &tab.disk)
                && &now != before
            {
                return Err(Error::ChangedOnDisk);
            }
        }
        let prefix = if tab.bom { BOM } else { "" };
        let bytes = format!("{prefix}{}", tab.document.text()).into_bytes();
        write_safely(&path, &bytes)
            .map_err(|e| Error::Failed(format!("Could not save {}: {e}", path.display())))?;
        // Pictures are found beside the document, so they move with it.
        let old = tab.path.as_deref().and_then(Path::parent);
        if let (Some(old), Some(new)) = (old, path.parent())
            && old != new
        {
            copy_assets(tab.document.text(), old, new)
                .map_err(|e| Error::Failed(format!("Could not copy the pictures: {e}")))?;
        }
        self.remember(&path);
        let tab = self.tab_mut(id)?;
        tab.path = Some(path);
        tab.disk = Some(bytes);
        tab.document.mark_saved();
        self.persist_recovery();
        Ok(())
    }

    /// Closes a tab, discarding unsaved changes. Callers ask the user first.
    pub fn close(&mut self, id: u32) -> Result<(), Error> {
        let index = self
            .tabs
            .iter()
            .position(|t| t.id == id)
            .ok_or(Error::NoSuchTab)?;
        self.tabs.remove(index);
        if let Some(file) = self.recovery_file(id) {
            let _ = fs::remove_file(file);
        }
        if self.active == Some(id) {
            self.active = self
                .tabs
                .get(index)
                .or_else(|| self.tabs.last())
                .map(|t| t.id);
        }
        Ok(())
    }

    /// Writes unsaved documents to recovery files and removes stale ones.
    /// Only changed documents are written.
    pub fn persist_recovery(&mut self) {
        let Some(folder) = self.data.as_ref().map(|d| d.join("recovery")) else {
            return;
        };
        for tab in &mut self.tabs {
            let file = folder.join(format!("{}.json", tab.id));
            if !tab.document.is_dirty() {
                if tab.recovered.take().is_some() {
                    let _ = fs::remove_file(file);
                }
                continue;
            }
            if tab.recovered.as_deref() == Some(tab.document.text()) {
                continue;
            }
            let saved = tab
                .disk
                .as_deref()
                .and_then(|b| std::str::from_utf8(b).ok())
                .map_or("", |t| t.strip_prefix(BOM).unwrap_or(t));
            let recovery = Recovery {
                path: tab.path.clone(),
                untitled: tab.untitled.clone(),
                bom: tab.bom,
                text: tab.document.text().to_owned(),
                saved: saved.to_owned(),
            };
            let written = fs::create_dir_all(&folder).and_then(|()| {
                let bytes = serde_json::to_vec(&recovery)?;
                write_safely(&file, &bytes)
            });
            if written.is_ok() {
                tab.recovered = Some(recovery.text);
            }
        }
    }

    fn restore(&mut self) {
        let Some(folder) = self.data.as_ref().map(|d| d.join("recovery")) else {
            return;
        };
        let mut found: Vec<(u32, PathBuf)> = fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                (path.extension()? == "json").then_some(())?;
                Some((path.file_stem()?.to_str()?.parse().ok()?, path))
            })
            .collect();
        found.sort();
        // New ids must not collide with files that could not be read.
        self.next_id = found.last().map_or(1, |(n, _)| n + 1);
        for (number, file) in found {
            let Ok(recovery) =
                fs::read(&file).and_then(|b| Ok(serde_json::from_slice::<Recovery>(&b)?))
            else {
                continue;
            };
            // The bytes we last saw, so a later outside change is noticed.
            let prefix = if recovery.bom { BOM } else { "" };
            let disk = recovery
                .path
                .is_some()
                .then(|| format!("{prefix}{}", recovery.saved).into_bytes());
            self.tabs.push(Tab {
                id: number,
                document: Document::restored(recovery.text.clone(), recovery.saved),
                path: recovery.path,
                untitled: recovery.untitled,
                bom: recovery.bom,
                disk,
                recovered: Some(recovery.text),
            });
        }
        self.active = self.tabs.first().map(|t| t.id);
    }

    fn push(&mut self, mut tab: Tab) -> u32 {
        tab.id = self.next_id;
        self.next_id += 1;
        let id = tab.id;
        self.tabs.push(tab);
        self.active = Some(id);
        id
    }

    fn recovery_file(&self, id: u32) -> Option<PathBuf> {
        Some(
            self.data
                .as_ref()?
                .join("recovery")
                .join(format!("{id}.json")),
        )
    }

    fn remember(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(RECENT_LIMIT);
        if let Some(data) = &self.data {
            // Losing the recent list is harmless, so failures are ignored.
            let _ = fs::create_dir_all(data).and_then(|()| {
                write_safely(
                    &data.join("recent.json"),
                    &serde_json::to_vec(&self.recent)?,
                )
            });
        }
    }
}

/// The folder, beside a document, that its pictures are copied into.
const ASSETS: &str = "assets";

/// Copies a picture beside the document and returns the path to write in it.
pub fn add_asset(folder: &Path, picture: &Path) -> io::Result<String> {
    let bytes = fs::read(picture)?;
    let part = |value: Option<&std::ffi::OsStr>| value.and_then(|v| v.to_str()).map(str::to_owned);
    let stem = part(picture.file_stem()).unwrap_or_else(|| "picture".into());
    let extension = part(picture.extension()).unwrap_or_default().to_lowercase();
    fs::create_dir_all(folder.join(ASSETS))?;
    // The same picture is kept once; a different one gets a number.
    for number in 1.. {
        let name = match number {
            1 => format!("{stem}.{extension}"),
            _ => format!("{stem}-{number}.{extension}"),
        };
        let target = folder.join(ASSETS).join(&name);
        match fs::read(&target) {
            Ok(existing) if existing == bytes => {}
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::NotFound => write_safely(&target, &bytes)?,
            Err(e) => return Err(e),
        }
        return Ok(format!("{ASSETS}/{name}"));
    }
    unreachable!("a free name is always found")
}

/// Copies the pictures a document uses to a new folder. Files already there are
/// left as they are.
fn copy_assets(text: &str, from: &Path, to: &Path) -> io::Result<()> {
    for part in text.split("\"assets/").skip(1) {
        let Some(name) = part.split('"').next() else {
            continue;
        };
        // Only files directly in the folder are ours.
        if name.contains(['/', '\\']) || name == ".." {
            continue;
        }
        let (source, target) = (from.join(ASSETS).join(name), to.join(ASSETS).join(name));
        if source.is_file() && !target.exists() {
            fs::create_dir_all(to.join(ASSETS))?;
            fs::copy(source, target)?;
        }
    }
    Ok(())
}

/// Writes through a temporary file so a failed save keeps the old content.
pub fn write_safely(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!(".{}.saving", std::process::id()));
    let temporary = PathBuf::from(temporary);
    let result = fs::File::create(&temporary).and_then(|mut file| {
        if let Ok(existing) = fs::metadata(path) {
            file.set_permissions(existing.permissions())?;
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    });
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}
