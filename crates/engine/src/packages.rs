//! Packages from Typst Universe, kept where the Typst command line tool keeps
//! them. Nothing is downloaded unless it is asked for.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use typst_kit::downloader::{Downloader, SystemDownloader};
use typst_kit::packages::{FsPackages, SystemPackages, UniversePackages};
use typst_syntax::package::{PackageManifest, PackageSpec};
use typst_syntax::{Source, SyntaxKind, SyntaxNode, ast};

const AGENT: &str = concat!("typesmith/", env!("CARGO_PKG_VERSION"));

/// The compiler this is built on.
const TYPST: &str = "0.15.1";

/// The only namespace that can be downloaded.
const PUBLIC: &str = "preview";

#[derive(Debug, Clone)]
pub struct Packages {
    /// Packages installed by hand.
    data: Option<PathBuf>,
    /// Downloaded packages.
    cache: Option<PathBuf>,
}

impl Default for Packages {
    fn default() -> Self {
        Self {
            data: FsPackages::system_data().map(|p| p.path().to_owned()),
            cache: FsPackages::system_cache().map(|p| p.path().to_owned()),
        }
    }
}

/// The paths a file imports or includes.
fn imports(text: &str) -> Vec<String> {
    fn walk(node: &SyntaxNode, out: &mut Vec<String>) {
        let source = match node.kind() {
            SyntaxKind::ModuleImport => node.cast::<ast::ModuleImport>().map(|i| i.source()),
            SyntaxKind::ModuleInclude => node.cast::<ast::ModuleInclude>().map(|i| i.source()),
            _ => None,
        };
        if let Some(ast::Expr::Str(path)) = source {
            out.push(path.get().to_string());
        }
        for child in node.children() {
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    if text.contains("import") || text.contains("include") {
        walk(Source::detached(text).root(), &mut out);
    }
    out
}

/// `path` as imported by the file `from`, within `root`.
pub(crate) fn joined(root: &Path, from: &Path, path: &str) -> Option<PathBuf> {
    let mut out = match path.strip_prefix('/') {
        Some(_) => root.to_owned(),
        None => from.parent()?.to_owned(),
    };
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if out == root || !out.pop() {
                    return None;
                }
            }
            name => out.push(name),
        }
    }
    out.starts_with(root).then_some(out)
}

impl Packages {
    pub fn new(data: Option<PathBuf>, cache: Option<PathBuf>) -> Self {
        Self { data, cache }
    }

    /// The folder of an installed package.
    pub(crate) fn find(&self, spec: &PackageSpec) -> Option<PathBuf> {
        let inside = format!("{}/{}/{}", spec.namespace, spec.name, spec.version);
        [&self.data, &self.cache]
            .into_iter()
            .flatten()
            .map(|base| base.join(&inside))
            .find(|folder| folder.join("typst.toml").is_file())
    }

    /// Follows the imports of `text`, and of the files it imports, noting the
    /// packages that are not here.
    fn follow(
        &self,
        root: Option<&Path>,
        file: PathBuf,
        text: &str,
        seen: &mut BTreeSet<PathBuf>,
        packages: &mut BTreeSet<String>,
        missing: &mut BTreeSet<String>,
    ) {
        for path in imports(text) {
            if path.starts_with('@') {
                let Ok(spec) = PackageSpec::from_str(&path) else {
                    continue;
                };
                if !packages.insert(path.clone()) {
                    continue;
                }
                match self.find(&spec) {
                    Some(folder) => {
                        if let Some(entry) = entry(&folder)
                            && let Ok(text) = std::fs::read_to_string(&entry)
                        {
                            self.follow(Some(&folder), entry, &text, seen, packages, missing);
                        }
                    }
                    None => {
                        missing.insert(path);
                    }
                }
            } else if let Some(root) = root
                && let Some(next) = joined(root, &file, &path)
                && seen.insert(next.clone())
                && let Ok(text) = std::fs::read_to_string(&next)
            {
                self.follow(Some(root), next, &text, seen, packages, missing);
            }
        }
    }

    /// The packages a document needs that are not installed. Those a missing
    /// package needs are only known once it is here.
    pub fn missing(&self, text: &str, root: Option<&Path>) -> Vec<String> {
        let mut missing = BTreeSet::new();
        let file = root.map(|r| r.join("main.typ")).unwrap_or_default();
        self.follow(
            root,
            file,
            text,
            &mut BTreeSet::new(),
            &mut BTreeSet::new(),
            &mut missing,
        );
        missing.into_iter().collect()
    }

    /// Downloads what a document is missing, and what that needs in turn.
    /// Returns the packages fetched.
    pub fn fetch(&self, text: &str, root: Option<&Path>) -> Result<Vec<String>, String> {
        let system = SystemPackages::from_parts(
            None,
            self.cache.clone().map(FsPackages::new),
            UniversePackages::new(SystemDownloader::new(AGENT)),
        );
        let mut fetched: Vec<String> = Vec::new();
        loop {
            let missing = self.missing(text, root);
            if missing.is_empty() {
                return Ok(fetched);
            }
            for name in missing {
                let spec = PackageSpec::from_str(&name).map_err(|e| e.to_string())?;
                if spec.namespace != PUBLIC {
                    return Err(format!(
                        "{name} is not a public package; install it by hand."
                    ));
                }
                // A package that stays missing would be asked for for ever.
                if fetched.contains(&name) {
                    return Err(format!("{name} was downloaded but cannot be read."));
                }
                system
                    .obtain(&spec)
                    .map_err(|e| format!("Could not download {name}: {e}"))?;
                fetched.push(name);
            }
        }
    }
}

/// The file a package is imported through.
pub(crate) fn entry(folder: &Path) -> Option<PathBuf> {
    let manifest = manifest(folder)?;
    joined(
        folder,
        &folder.join("typst.toml"),
        &manifest.package.entrypoint,
    )
}

fn manifest(folder: &Path) -> Option<PackageManifest> {
    toml::from_str(&std::fs::read_to_string(folder.join("typst.toml")).ok()?).ok()
}

/// A version such as `0.14.0`, to compare.
fn version(text: &str) -> Option<(u32, u32, u32)> {
    let mut parts = text.split('.').map(|p| p.parse().ok());
    Some((
        parts.next()??,
        parts.next().unwrap_or(Some(0))?,
        parts.next().unwrap_or(Some(0))?,
    ))
}

/// A template published on Typst Universe.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Template {
    pub name: String,
    pub version: String,
    pub license: String,
    pub description: String,
    /// The versions this compiler can lay out, the newest first.
    pub versions: Vec<String>,
}

#[derive(Deserialize)]
struct Entry {
    name: String,
    version: String,
    #[serde(default)]
    license: String,
    #[serde(default)]
    description: String,
    compiler: Option<String>,
    template: Option<serde_json::Value>,
}

/// The entries of a package index this compiler can lay out, the oldest
/// version of each package first.
fn entries(index: &[u8]) -> Result<Vec<Entry>, String> {
    let mut entries: Vec<Entry> = serde_json::from_slice(index)
        .map_err(|e| format!("The package list could not be read: {e}"))?;
    let newest_compiler = version(TYPST);
    entries.retain(|entry| {
        let needs = entry.compiler.as_deref().and_then(version);
        version(&entry.version).is_some() && needs <= newest_compiler
    });
    entries.sort_by_key(|entry| version(&entry.version));
    Ok(entries)
}

/// The versions of a package that can be chosen, the newest first.
pub fn versions_in(index: &[u8], name: &str) -> Result<Vec<String>, String> {
    let found = entries(index)?.into_iter().rev();
    Ok(found
        .filter(|entry| entry.name == name)
        .map(|entry| entry.version)
        .collect())
}

/// The templates of a package index: the newest version of each that this
/// compiler can lay out.
pub fn templates_in(index: &[u8]) -> Result<Vec<Template>, String> {
    let mut found: BTreeMap<String, Template> = BTreeMap::new();
    for entry in entries(index)? {
        if entry.template.is_none() {
            continue;
        }
        let mut versions = found
            .remove(&entry.name)
            .map_or_else(Vec::new, |held| held.versions);
        versions.insert(0, entry.version.clone());
        let template = Template {
            name: entry.name.clone(),
            version: entry.version,
            license: entry.license,
            description: entry.description,
            versions,
        };
        found.insert(entry.name, template);
    }
    Ok(found.into_values().collect())
}

/// The list of every package on Typst Universe, downloaded.
pub fn package_index() -> Result<Vec<u8>, String> {
    let url = "https://packages.typst.org/preview/index.json";
    SystemDownloader::new(AGENT)
        .download(&"package index", url)
        .map_err(|e| format!("Could not download the package list: {e}"))
}

/// Every template on Typst Universe. Downloads the package list.
pub fn templates() -> Result<Vec<Template>, String> {
    templates_in(&package_index()?)
}

/// Copies plain files and folders, never links.
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for item in std::fs::read_dir(from)? {
        let item = item?;
        let target = to.join(item.file_name());
        let kind = item.file_type()?;
        if kind.is_dir() {
            copy(&item.path(), &target)?;
        } else if kind.is_file() {
            std::fs::copy(item.path(), target)?;
        }
    }
    Ok(())
}

/// Gives the template's main file the name of its folder, unless another file
/// refers to it.
fn renamed(folder: &Path, main: &str) -> PathBuf {
    let old = folder.join(main);
    let Some(name) = folder.file_name() else {
        return old;
    };
    let new = folder.join(format!("{}.typ", name.to_string_lossy()));
    let referred = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|f| f.path() != old)
        .filter_map(|f| std::fs::read_to_string(f.path()).ok())
        .any(|text| imports(&text).iter().any(|path| path.ends_with(main)));
    if referred || new.exists() || std::fs::rename(&old, &new).is_err() {
        old
    } else {
        new
    }
}

impl Packages {
    /// Makes the folder `destination` from a template, downloading it if need
    /// be. Returns the document to open. The folder must not exist yet.
    pub fn create(&self, package: &str, destination: &Path) -> Result<PathBuf, String> {
        let spec = PackageSpec::from_str(package).map_err(|e| e.to_string())?;
        if destination.exists() {
            return Err(format!(
                "{} is already there. Choose another name.",
                destination.display()
            ));
        }
        self.fetch(&format!("#import \"{package}\"\n"), None)?;
        let folder = self
            .find(&spec)
            .ok_or_else(|| format!("{package} could not be read."))?;
        let none = || format!("{package} is not a template.");
        let template = manifest(&folder)
            .and_then(|m| m.template)
            .ok_or_else(none)?;
        let root = folder.join("typst.toml");
        let source = joined(&folder, &root, &template.path).ok_or_else(none)?;
        let main = template.entrypoint.to_string();
        joined(&source, &source.join("typst.toml"), &main)
            .filter(|f| f.is_file())
            .ok_or_else(none)?;
        std::fs::create_dir(destination)
            .map_err(|e| format!("Could not make {}: {e}", destination.display()))?;
        if let Err(error) = copy(&source, destination) {
            // The folder was made just now, so nothing of the user's is in it.
            let _ = std::fs::remove_dir_all(destination);
            return Err(format!("Could not copy the template: {error}"));
        }
        let document = renamed(destination, &main);
        if let Ok(text) = std::fs::read_to_string(&document) {
            // What the template's files import besides; if this fails, the
            // document says what it is missing when it opens.
            let _ = self.fetch(&text, Some(destination));
        }
        Ok(document)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_holds_the_newest_template_this_compiler_can_lay_out() {
        let index = br#"[
            {"name": "a", "version": "0.2.0", "template": {}},
            {"name": "a", "version": "0.10.0", "template": {}},
            {"name": "a", "version": "0.11.0", "template": {}, "compiler": "0.99.0"},
            {"name": "library", "version": "1.0.0"}
        ]"#;
        let found = templates_in(index).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].version, "0.10.0");
        assert_eq!(found[0].versions, ["0.10.0", "0.2.0"]);
        assert_eq!(versions_in(index, "a").unwrap(), ["0.10.0", "0.2.0"]);
        assert_eq!(versions_in(index, "library").unwrap(), ["1.0.0"]);
    }
}
