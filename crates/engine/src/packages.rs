//! Packages from Typst Universe, kept where the Typst command line tool keeps
//! them. Nothing is downloaded unless it is asked for.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use typst_kit::downloader::SystemDownloader;
use typst_kit::packages::{FsPackages, SystemPackages, UniversePackages};
use typst_syntax::package::PackageSpec;
use typst_syntax::{Source, SyntaxKind, SyntaxNode, ast};

const AGENT: &str = concat!("typesmith/", env!("CARGO_PKG_VERSION"));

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
fn joined(root: &Path, from: &Path, path: &str) -> Option<PathBuf> {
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
fn entry(folder: &Path) -> Option<PathBuf> {
    let manifest = std::fs::read_to_string(folder.join("typst.toml")).ok()?;
    let name = manifest.lines().find_map(|line| {
        let value = line.trim().strip_prefix("entrypoint")?.trim_start();
        Some(value.strip_prefix('=')?.trim().trim_matches(['"', '\'']))
    })?;
    joined(folder, &folder.join("typst.toml"), name)
}
