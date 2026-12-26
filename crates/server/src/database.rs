//! The server's connections. A report names one, and never says how to reach
//! it: that is only ever what is set here.
//!
//! A connection is written in the settings file (a database), or added by an
//! admin and kept in `connections.json` in the data folder, with its password.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::RwLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use typesmith_connect::report::{Report, Value};
use typesmith_connect::{Error, ErrorKind, Limits, Origin, Source, gather, is_name, test};

use crate::config::Connection;
use crate::render::{Failure, Kind};

const FILE: &str = "connections.json";

/// The only folder a JSON or CSV connection reads from, in the data folder, so
/// that adding one over HTTP cannot read the rest of the server.
pub const FILES: &str = "connection-files";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Stored {
    #[serde(flatten)]
    pub source: Source,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
}

/// What is said of a connection. Never its password.
#[derive(Debug, Serialize)]
pub struct Listed {
    pub name: String,
    /// `settings` for one in the settings file, which is changed there.
    pub from: &'static str,
    pub source: Option<Source>,
    pub has_secret: bool,
}

pub struct Database {
    filed: BTreeMap<String, tokio_postgres::Config>,
    added: RwLock<BTreeMap<String, Stored>>,
    data_dir: PathBuf,
    pub timeout: Duration,
    pub max_rows: usize,
}

fn read(data_dir: &Path) -> Result<BTreeMap<String, Stored>, String> {
    let path = data_dir.join(FILE);
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(format!("Cannot read {}: {e}", path.display())),
    }
}

/// It holds passwords, so only the server's user may read it.
fn write(data_dir: &Path, list: &BTreeMap<String, Stored>) -> Result<(), String> {
    use std::io::Write;
    let text = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let path = data_dir.join(FILE);
    let part = data_dir.join("connections.json.part");
    let failed = |e| format!("Cannot write {}: {e}", path.display());
    let _ = std::fs::remove_file(&part);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&part).map_err(failed)?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .and_then(|()| std::fs::rename(&part, &path))
        .map_err(failed)
}

fn failure(error: Error) -> Failure {
    let kind = match error.kind {
        ErrorKind::Template => Kind::TemplateError,
        ErrorKind::BadData => Kind::BadData,
        ErrorKind::NoData => Kind::NoData,
        ErrorKind::Source => Kind::Database,
        ErrorKind::Timeout => Kind::Timeout,
        ErrorKind::TooLarge => Kind::TooLarge,
    };
    let mut failure = Failure::new(kind, error.message);
    failure.detail = error.detail;
    failure.passing = error.passing;
    failure
}

impl Database {
    /// Reads the passwords, so that a missing one is known at once.
    pub fn new(
        connections: &BTreeMap<String, Connection>,
        data_dir: &Path,
        timeout: Duration,
        max_rows: usize,
    ) -> Result<Self, String> {
        let filed = connections
            .iter()
            .map(|(name, connection)| {
                let settings = connection
                    .settings()
                    .map_err(|e| format!("Connection {name}: {e}"))?;
                Ok((name.clone(), settings))
            })
            .collect::<Result<_, String>>()?;
        Ok(Self {
            filed,
            added: RwLock::new(read(data_dir)?),
            data_dir: data_dir.to_owned(),
            timeout,
            max_rows,
        })
    }

    pub fn has(&self, connection: &str) -> bool {
        self.filed.contains_key(connection)
            || self
                .added
                .read()
                .is_ok_and(|added| added.contains_key(connection))
    }

    fn added(&self) -> Result<BTreeMap<String, Stored>, String> {
        let added = self.added.read().map_err(|e| e.to_string())?;
        Ok(added.clone())
    }

    pub fn list(&self) -> Result<Vec<Listed>, String> {
        let mut list: Vec<Listed> = self
            .filed
            .keys()
            .map(|name| Listed {
                name: name.clone(),
                from: "settings",
                source: None,
                has_secret: true,
            })
            .collect();
        for (name, stored) in self.added()? {
            if !self.filed.contains_key(&name) {
                list.push(Listed {
                    name,
                    from: "admin",
                    has_secret: stored.secret.is_some(),
                    source: Some(stored.source),
                });
            }
        }
        list.sort_by_key(|c| c.name.to_lowercase());
        Ok(list)
    }

    /// A file connection's path, inside the files folder.
    fn placed(&self, source: &Source) -> Result<Source, String> {
        let inside = |path: &str| -> Result<String, String> {
            let relative = Path::new(path);
            if !relative
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
            {
                return Err(format!(
                    "Give a file in the server's {FILES} folder, such as sales.csv."
                ));
            }
            let folder = self.data_dir.join(FILES);
            let found = folder.join(relative);
            // A link in the folder must not lead out of it.
            if let (Ok(found), Ok(folder)) = (found.canonicalize(), folder.canonicalize())
                && !found.starts_with(folder)
            {
                return Err(format!("{path} is outside the {FILES} folder."));
            }
            Ok(found.to_string_lossy().into_owned())
        };
        let mut source = source.clone();
        match &mut source {
            Source::Json { path, .. } if !path.is_empty() => *path = inside(path)?,
            Source::Csv { path, .. } => *path = inside(path)?,
            Source::Sqlite(file) => file.path = inside(&file.path)?,
            Source::Postgres(postgres) if !postgres.ca_file.is_empty() => {
                postgres.ca_file = inside(&postgres.ca_file)?;
            }
            Source::Mysql(server) | Source::Sqlserver(server) | Source::Oracle(server)
                if !server.ca_file.is_empty() =>
            {
                server.ca_file = inside(&server.ca_file)?;
            }
            Source::Mongodb(mongo) if !mongo.ca_file.is_empty() => {
                mongo.ca_file = inside(&mongo.ca_file)?;
            }
            _ => {}
        }
        Ok(source)
    }

    /// Adds or changes a connection. A password not given is the one kept, if
    /// it still goes to the same place.
    pub fn save(&self, name: &str, source: Source, secret: Option<String>) -> Result<(), String> {
        if !is_name(name) {
            return Err("A name is letters, digits, - and _, such as billing.".into());
        }
        if self.filed.contains_key(name) {
            return Err(format!(
                "{name} is in the server's settings file, and is changed there."
            ));
        }
        self.placed(&source)?;
        let mut added = self.added.write().map_err(|e| e.to_string())?;
        let kept = added
            .get(name)
            .filter(|old| old.source.destination() == source.destination())
            .and_then(|old| old.secret.clone());
        let secret = source.takes_secret().then(|| secret.or(kept)).flatten();
        let mut next = added.clone();
        next.insert(name.to_owned(), Stored { source, secret });
        write(&self.data_dir, &next)?;
        *added = next;
        Ok(())
    }

    pub fn delete(&self, name: &str) -> Result<(), String> {
        let mut added = self.added.write().map_err(|e| e.to_string())?;
        let mut next = added.clone();
        if next.remove(name).is_none() {
            return Err(format!("There is no connection {name} to remove."));
        }
        write(&self.data_dir, &next)?;
        *added = next;
        Ok(())
    }

    fn limits(&self) -> Limits {
        Limits {
            rows: self.max_rows,
            timeout: self.timeout,
        }
    }

    /// Whether a saved or given connection answers. A password not given is the
    /// one kept, for the same place only.
    pub async fn try_out(
        &self,
        name: &str,
        source: Option<Source>,
        secret: Option<String>,
    ) -> Result<(), String> {
        if let Some(settings) = self.filed.get(name).filter(|_| source.is_none()) {
            let connected =
                tokio::time::timeout(self.timeout, settings.connect(tokio_postgres::NoTls))
                    .await
                    .map_err(|_| "It took too long to answer.".to_owned())?;
            return connected.map(drop).map_err(|e| e.to_string());
        }
        let stored = self.added()?.remove(name);
        let source = source
            .or_else(|| stored.as_ref().map(|s| s.source.clone()))
            .ok_or(format!("There is no connection {name}."))?;
        let secret = secret.or_else(|| {
            stored
                .filter(|s| s.source.destination() == source.destination())
                .and_then(|s| s.secret)
        });
        test(&self.placed(&source)?, secret.as_deref(), self.limits()).await
    }

    /// The report's data as JSON: its parameters, then each entry by name.
    pub async fn gather(
        &self,
        report: &Report,
        values: &[(String, Value)],
    ) -> Result<String, Failure> {
        let name = &report.connection;
        let limits = self.limits();
        if let Some(settings) = self.filed.get(name) {
            return gather(report, values, Origin::Url(settings), limits)
                .await
                .map_err(failure);
        }
        let Some(stored) = self
            .added()
            .map_err(|e| Failure::new(Kind::Internal, e))?
            .remove(name)
        else {
            return Err(Failure::new(
                Kind::TemplateError,
                format!("The server has no connection called {name}."),
            ));
        };
        let source = self
            .placed(&stored.source)
            .map_err(|e| Failure::new(Kind::TemplateError, e))?;
        let origin = Origin::Saved(&source, stored.secret.as_deref());
        gather(report, values, origin, limits)
            .await
            .map_err(failure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database(data_dir: &Path) -> Database {
        Database::new(&BTreeMap::new(), data_dir, Duration::from_secs(5), 10).unwrap()
    }

    fn postgres(host: &str) -> Source {
        serde_json::from_str(&format!(
            r#"{{"type":"postgres","host":"{host}","database":"b","user":"r"}}"#
        ))
        .unwrap()
    }

    #[tokio::test]
    async fn what_an_admin_adds_is_kept_and_its_password_stays_put() {
        let folder = tempfile::tempdir().unwrap();
        let first = database(folder.path());
        first
            .save("billing", postgres("db"), Some("made-up".into()))
            .unwrap();
        // Saved again for the same place, the password stays.
        first.save("billing", postgres("db"), None).unwrap();
        let kept = database(folder.path()).added().unwrap();
        assert_eq!(kept["billing"].secret.as_deref(), Some("made-up"));
        let listed = serde_json::to_string(&first.list().unwrap()).unwrap();
        assert!(!listed.contains("made-up"), "{listed}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(folder.path().join(FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // For another place it does not.
        first.save("billing", postgres("elsewhere"), None).unwrap();
        assert_eq!(first.added().unwrap()["billing"].secret, None);
        first.delete("billing").unwrap();
        assert!(!first.has("billing"));
    }

    #[tokio::test]
    async fn a_file_connection_reads_only_the_files_folder() {
        let folder = tempfile::tempdir().unwrap();
        let database = database(folder.path());
        let file = |path: &str| Source::Json {
            path: path.into(),
            text: String::new(),
        };
        for path in ["/etc/hosts", "../connections.json", "a/../../b"] {
            assert!(database.save("f", file(path), None).is_err(), "{path}");
        }
        std::fs::create_dir(folder.path().join(FILES)).unwrap();
        std::fs::write(folder.path().join(FILES).join("a.json"), "[1]").unwrap();
        database.save("f", file("a.json"), None).unwrap();
        database.try_out("f", None, None).await.unwrap();
        let report = Report::parse(
            "connection = \"f\"\n[queries]\nn = { rows = \"many\" }",
            |_| Err("no files".into()),
        )
        .unwrap();
        let data = database.gather(&report, &[]).await.unwrap();
        assert_eq!(data, r#"{"n":[1]}"#);
    }
}
