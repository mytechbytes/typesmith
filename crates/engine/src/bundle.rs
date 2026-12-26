//! Gathering what a document needs to be laid out somewhere else: the files it
//! reads, the packages and fonts it uses, and its report queries.
//!
//! What is read is found by laying the document out, so a file that only other
//! data would reach is not found.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use typst::World;
use typst::layout::{Frame, FrameItem};
use typst::syntax::{VirtualPath, VirtualRoot};
use typst::text::Font;

use crate::data::data_setup;
use crate::layout::{Renderer, carried_families, read};

/// The names the server looks for.
const ENTRY: &str = "report.typ";
const MANIFEST: &str = "report.toml";
/// Where a report file keeps the connections it was designed with.
pub const CONNECTIONS: &str = "connections.toml";

/// A document and what it needs, as the files of a template folder.
#[derive(Debug, Default)]
pub struct Bundle {
    pub files: Vec<(String, Vec<u8>)>,
    /// Fonts of this computer that the document uses, and so are included.
    pub fonts: Vec<String>,
    pub packages: Vec<String>,
}

fn used_fonts(frame: &Frame, out: &mut Vec<Font>) {
    for (_, item) in frame.items() {
        match item {
            FrameItem::Group(group) => used_fonts(&group.frame, out),
            FrameItem::Text(text) if !out.contains(text.font.font()) => {
                out.push(text.font.font().clone())
            }
            _ => {}
        }
    }
}

/// Every file under `folder`, by its path from there. Hidden ones are left.
fn all_files(
    folder: &Path,
    prefix: &str,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("Cannot read {}: {e}", folder.display());
    for entry in std::fs::read_dir(folder).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = format!("{prefix}/{name}");
        let kind = entry.file_type().map_err(failed)?;
        if kind.is_dir() {
            all_files(&entry.path(), &path, out)?;
        } else if kind.is_file() {
            out.insert(path, std::fs::read(entry.path()).map_err(failed)?);
        }
    }
    Ok(())
}

/// A file named beside the document, which must be inside its folder.
fn beside(root: &Path, name: &str) -> Result<Vec<u8>, String> {
    let path = VirtualPath::new(name).map_err(|_| format!("{name} is outside the folder."))?;
    let bytes = read(root, &path).map_err(|e| format!("Cannot read {name}: {e}"))?;
    Ok(bytes.to_vec())
}

/// The report queries beside the document, and their SQL files.
fn queries(root: &Path, out: &mut BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let text = match std::fs::read_to_string(root.join(MANIFEST)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("Cannot read {MANIFEST}: {e}")),
    };
    let manifest: toml::Table = text.parse().map_err(|e| format!("{MANIFEST}: {e}"))?;
    let entries = manifest.get("queries").and_then(|q| q.as_table());
    let batch = manifest.get("batch");
    for entry in entries.into_iter().flat_map(|t| t.values()).chain(batch) {
        if let Some(file) = entry.get("file").and_then(|f| f.as_str()) {
            out.insert(
                file.trim_start_matches("./").to_owned(),
                beside(root, file)?,
            );
        }
    }
    out.insert(MANIFEST.to_owned(), text.into_bytes());
    Ok(())
}

impl Renderer {
    /// What `text`, a document in the root folder, needs to be published.
    pub fn bundle(&mut self, text: &str) -> Result<Bundle, String> {
        let root = self.root().ok_or("Save the document first.")?;
        // Cached work would not ask for its files again.
        comemo::evict(0);
        self.record();
        let (document, problems) = self.compile(text);
        let read_files = self.recorded();
        let Some(document) = document else {
            let first = problems.iter().find(|d| d.error);
            return Err(format!(
                "The document has errors: {}",
                first.map_or("unknown error", |d| d.message.as_str())
            ));
        };

        let data = data_setup(text).map(|setup| setup.file);
        let mut files = BTreeMap::new();
        let mut packages = BTreeMap::new();
        for id in read_files {
            let path = id.get();
            if let VirtualRoot::Package(spec) = path.root() {
                packages.insert(spec.to_string(), spec.clone());
                continue;
            }
            let name = path.vpath().get_without_slash().to_owned();
            // The data is a sample. The server gets real data with each request.
            if id == self.main() || data.as_deref() == Some(name.as_str()) {
                continue;
            }
            if name == ENTRY {
                return Err(format!(
                    "The document reads {ENTRY}, the name the server gives the document."
                ));
            }
            // The drawing package the engine carries need not be on disk.
            if let Ok(bytes) = read(&root, path.vpath()) {
                files.insert(name, bytes.to_vec());
            }
        }

        for spec in packages.values() {
            let folder = self
                .package_folder(spec)
                .ok_or(format!("{spec} is not installed."))?;
            let prefix = format!("packages/{}/{}/{}", spec.namespace, spec.name, spec.version);
            all_files(&folder, &prefix, &mut files)?;
        }
        if root.join("fonts").is_dir() {
            all_files(&root.join("fonts"), "fonts", &mut files)?;
        }
        if let Some(data) = &data {
            let stem = data.strip_suffix(".json").unwrap_or(data);
            let schema = format!("{}.schema.json", stem.strip_suffix(".data").unwrap_or(stem));
            if root.join(&schema).is_file() {
                files.insert(schema.clone(), beside(&root, &schema)?);
            }
        }
        queries(&root, &mut files)?;

        let carried = carried_families();
        let mut used = Vec::new();
        for page in document.pages() {
            used_fonts(&page.frame, &mut used);
        }
        let mut fonts = BTreeSet::new();
        for font in used.iter().filter(|f| !carried.contains(&f.info().family)) {
            fonts.insert(font.info().family.clone());
            // Several fonts may come from one collection file.
            let bytes: &[u8] = font.data();
            let there = files
                .iter()
                .any(|(name, held)| name.starts_with("fonts/") && held.as_slice() == bytes);
            if there {
                continue;
            }
            let extension = match bytes.get(..4) {
                Some(b"OTTO") => "otf",
                Some(b"ttcf") => "ttc",
                _ => "ttf",
            };
            // Never over a font the folder already has.
            let free = (1..)
                .find(|n| {
                    let start = format!("fonts/system-{n}.");
                    !files.keys().any(|name| name.starts_with(&start))
                })
                .unwrap_or_default();
            files.insert(format!("fonts/system-{free}.{extension}"), bytes.to_vec());
        }

        files.insert(ENTRY.to_owned(), text.as_bytes().to_vec());
        Ok(Bundle {
            files: files.into_iter().collect(),
            fonts: fonts.into_iter().collect(),
            packages: packages.into_keys().collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_document_reads_is_gathered_and_the_sample_data_is_not() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let text =
            crate::gst_invoice("bill.data.json").unwrap() + "\n#include \"parts/note.typ\"\n";
        std::fs::create_dir(root.join("parts")).unwrap();
        std::fs::write(root.join("parts/note.typ"), "Thank you.").unwrap();
        std::fs::write(root.join("bill.data.json"), crate::GST_INVOICE_DATA).unwrap();
        std::fs::write(root.join("bill.schema.json"), "{}").unwrap();
        std::fs::write(root.join("unused.txt"), "private").unwrap();
        std::fs::write(
            root.join(MANIFEST),
            "connection = \"c\"\n[queries]\nitems = { file = \"items.sql\", rows = \"many\" }",
        )
        .unwrap();
        std::fs::write(root.join("items.sql"), "select 1").unwrap();

        let mut renderer = Renderer::new();
        renderer.set_root(Some(root.to_owned()));
        // Laid out once before, so that cached work does not hide what is read.
        renderer.render(&text);
        let bundle = renderer.bundle(&text).unwrap();
        let names: Vec<&str> = bundle.files.iter().map(|(n, _)| n.as_str()).collect();
        for expected in [
            ENTRY,
            MANIFEST,
            "items.sql",
            "parts/note.typ",
            "bill.schema.json",
        ] {
            assert!(names.contains(&expected), "{expected} not in {names:?}");
        }
        assert!(!names.contains(&"bill.data.json"), "{names:?}");
        assert!(!names.contains(&"unused.txt"), "{names:?}");
        assert!(bundle.fonts.is_empty(), "{:?}", bundle.fonts);
    }
}
