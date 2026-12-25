//! Published templates: their files in the data folder, and in SQLite which
//! versions there are and which one is used.
//!
//! A published version is a copy that is never changed. A draft may be
//! published over, and is rendered only when asked for by its number.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use typesmith_engine::data_setup;

use crate::render::ENTRY;
use crate::report::Report;

/// Each step takes the database one version further.
const MIGRATIONS: [&str; 3] = [
    "
    create table versions (
        template text not null,
        version text not null,
        draft integer not null,
        folder text not null,
        published_at text not null default (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        primary key (template, version)
    );
    create table tags (
        template text not null,
        tag text not null,
        version text not null,
        primary key (template, tag)
    );
    -- The versions that have been made active. The last one is in use.
    create table activations (
        id integer primary key,
        template text not null,
        version text not null
    );
",
    "
    create table keys (
        id text primary key,
        hash text not null unique,
        scope text not null,
        name text not null,
        created_at text not null default (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        revoked_at text
    );
",
    "
    create table jobs (
        id text primary key,
        key_id text not null,
        template text not null,
        version text not null,
        data text,
        params text,
        status text not null default 'queued',
        attempts integer not null default 0,
        run_after integer not null default 0,
        failure text,
        created_at text not null default (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        finished integer
    );
    create index jobs_by_status on jobs (status);
",
];

pub struct Store {
    pub(crate) db: Connection,
    root: PathBuf,
}

#[derive(serde::Serialize)]
pub struct Listed {
    pub name: String,
    pub active: Option<String>,
    pub versions: u32,
}

#[derive(serde::Serialize)]
pub struct Version {
    pub version: String,
    pub draft: bool,
    pub active: bool,
    pub published_at: String,
    pub tags: Vec<String>,
}

/// The version to render.
#[derive(Debug)]
pub struct Found {
    pub version: String,
    pub folder: PathBuf,
}

/// Names that cannot point outside a folder.
pub fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A version or tag, such as `1.2.0` or `2026-04`.
pub fn is_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 64
        && label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.+".contains(&b))
}

pub(crate) fn database(error: rusqlite::Error) -> String {
    format!("The database failed: {error}")
}

/// Copies a template, leaving out hidden files and `skip`.
fn copy(from: &Path, to: &Path, skip: &[PathBuf]) -> Result<(), String> {
    let failed = |path: &Path, e: std::io::Error| format!("Cannot copy {}: {e}", path.display());
    std::fs::create_dir_all(to).map_err(|e| failed(to, e))?;
    for entry in std::fs::read_dir(from).map_err(|e| failed(from, e))? {
        let entry = entry.map_err(|e| failed(from, e))?;
        let path = entry.path();
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') || skip.contains(&path) {
            continue;
        }
        let kind = entry.file_type().map_err(|e| failed(&path, e))?;
        if kind.is_dir() {
            copy(&path, &to.join(name), skip)?;
        } else if kind.is_file() {
            std::fs::copy(&path, to.join(name)).map_err(|e| failed(&path, e))?;
        } else {
            return Err(format!(
                "{} is a link; copy the file itself into the template.",
                path.display()
            ));
        }
    }
    Ok(())
}

impl Store {
    pub fn open(root: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(root.join("files"))
            .map_err(|e| format!("Cannot make {}: {e}", root.display()))?;
        let mut db = Connection::open(root.join("typesmith.db")).map_err(database)?;
        db.busy_timeout(Duration::from_secs(5)).map_err(database)?;
        db.pragma_update(None, "journal_mode", "wal")
            .map_err(database)?;
        // An accepted job has to survive a power cut.
        db.pragma_update(None, "synchronous", "full")
            .map_err(database)?;
        let change = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(database)?;
        let done: u32 = change
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(database)?;
        if done as usize > MIGRATIONS.len() {
            return Err("The database is from a newer version of the server.".into());
        }
        for step in &MIGRATIONS[done as usize..] {
            change.execute_batch(step).map_err(database)?;
        }
        change
            .pragma_update(None, "user_version", MIGRATIONS.len() as u32)
            .map_err(database)?;
        change.commit().map_err(database)?;
        Ok(Self {
            db,
            root: root.to_owned(),
        })
    }

    fn active(&self, name: &str) -> Result<Option<String>, String> {
        self.db
            .query_row(
                "select version from activations where template = ?1 order by id desc limit 1",
                [name],
                |row| row.get(0),
            )
            .optional()
            .map_err(database)
    }

    /// Whether the version is a draft and where its files are.
    fn version(&self, name: &str, version: &str) -> Result<Option<(bool, String)>, String> {
        self.db
            .query_row(
                "select draft, folder from versions where template = ?1 and version = ?2",
                [name, version],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(database)
    }

    fn known(&self, name: &str, version: &str) -> Result<(bool, String), String> {
        self.version(name, version)?
            .ok_or(format!("There is no version {version} of {name}."))
    }

    /// Copies the template folder `source` in. A version that is not a draft
    /// becomes the active one.
    pub fn publish(
        &mut self,
        source: &Path,
        name: &str,
        version: &str,
        draft: bool,
    ) -> Result<(), String> {
        if !is_name(name) {
            return Err(format!(
                "{name} cannot be a template name: use letters, digits, - and _."
            ));
        }
        if !is_label(version) {
            return Err(format!("{version} cannot be a version number."));
        }
        let text = std::fs::read_to_string(source.join(ENTRY))
            .map_err(|e| format!("Cannot read {}: {e}", source.join(ENTRY).display()))?;

        // A report whose queries cannot be read is refused now, not when used.
        Report::load(source)?;

        // The data file beside a template is a sample, and is not published.
        let mut skip: Vec<PathBuf> = data_setup(&text)
            .map(|setup| source.join(setup.file))
            .into_iter()
            .collect();
        // Nor is the data folder, if it is inside the template.
        if let (Ok(from), Ok(root)) = (source.canonicalize(), self.root.canonicalize())
            && let Ok(inside) = root.strip_prefix(from)
        {
            skip.push(source.join(inside));
        }

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let folder = format!("files/{stamp}-{}", std::process::id());
        let target = self.root.join(&folder);
        let recorded =
            copy(source, &target, &skip).and_then(|()| self.record(name, version, draft, &folder));
        match recorded {
            Ok(replaced) => {
                if let Some(old) = replaced {
                    let _ = std::fs::remove_dir_all(self.root.join(old));
                }
                Ok(())
            }
            Err(error) => {
                let _ = std::fs::remove_dir_all(target);
                Err(error)
            }
        }
    }

    /// Returns the folder of the draft that was published over.
    fn record(
        &mut self,
        name: &str,
        version: &str,
        draft: bool,
        folder: &str,
    ) -> Result<Option<String>, String> {
        let change = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(database)?;
        let before: Option<(bool, String)> = change
            .query_row(
                "select draft, folder from versions where template = ?1 and version = ?2",
                [name, version],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(database)?;
        if let Some((false, _)) = before {
            return Err(format!(
                "Version {version} of {name} is published and cannot be changed. Use a new number."
            ));
        }
        change
            .execute(
                "insert or replace into versions (template, version, draft, folder)
                 values (?1, ?2, ?3, ?4)",
                params![name, version, draft, folder],
            )
            .map_err(database)?;
        if !draft {
            change
                .execute(
                    "insert into activations (template, version) values (?1, ?2)",
                    [name, version],
                )
                .map_err(database)?;
        }
        change.commit().map_err(database)?;
        Ok(before.map(|(_, folder)| folder))
    }

    pub fn activate(&mut self, name: &str, version: &str) -> Result<(), String> {
        if self.known(name, version)?.0 {
            return Err(format!(
                "Version {version} of {name} is a draft. Publish it first."
            ));
        }
        if self.active(name)?.as_deref() != Some(version) {
            self.db
                .execute(
                    "insert into activations (template, version) values (?1, ?2)",
                    [name, version],
                )
                .map_err(database)?;
        }
        Ok(())
    }

    /// Makes `version` active, or with none the one that was active before.
    /// Returns the version now in use.
    pub fn rollback(&mut self, name: &str, version: Option<&str>) -> Result<String, String> {
        if let Some(version) = version {
            self.activate(name, version)?;
            return Ok(version.to_owned());
        }
        let change = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(database)?;
        let last: Vec<(i64, String)> = change
            .prepare(
                "select id, version from activations where template = ?1 order by id desc limit 2",
            )
            .and_then(|mut query| {
                query
                    .query_map([name], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect()
            })
            .map_err(database)?;
        let [(current, _), (_, before)] = last.as_slice() else {
            return Err(format!("{name} has no earlier version to go back to."));
        };
        change
            .execute("delete from activations where id = ?1", [current])
            .map_err(database)?;
        change.commit().map_err(database)?;
        Ok(before.clone())
    }

    /// Puts `tag` on a version, taking it from any other.
    pub fn tag(&mut self, name: &str, version: &str, tag: &str) -> Result<(), String> {
        if !is_label(tag) {
            return Err(format!("{tag} cannot be a tag."));
        }
        self.known(name, version)?;
        self.db
            .execute(
                "insert or replace into tags (template, tag, version) values (?1, ?2, ?3)",
                [name, tag, version],
            )
            .map_err(database)?;
        Ok(())
    }

    pub fn list(&self) -> Result<Vec<Listed>, String> {
        let names: Vec<(String, u32)> = self
            .db
            .prepare("select template, count(*) from versions group by template order by template")
            .and_then(|mut query| {
                query
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect()
            })
            .map_err(database)?;
        names
            .into_iter()
            .map(|(name, versions)| {
                Ok(Listed {
                    active: self.active(&name)?,
                    name,
                    versions,
                })
            })
            .collect()
    }

    /// The versions of a template, the latest first.
    pub fn history(&self, name: &str) -> Result<Vec<Version>, String> {
        let active = self.active(name)?;
        let rows: Vec<(String, bool, String, Option<String>)> = self
            .db
            .prepare(
                "select v.version, v.draft, v.published_at,
                     (select group_concat(t.tag, ',') from tags t
                      where t.template = v.template and t.version = v.version)
                 from versions v where v.template = ?1 order by v.rowid desc",
            )
            .and_then(|mut query| {
                query
                    .query_map([name], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                    })?
                    .collect()
            })
            .map_err(database)?;
        if rows.is_empty() {
            return Err(format!("There is no template {name}."));
        }
        Ok(rows
            .into_iter()
            .map(|(version, draft, published_at, tags)| Version {
                active: active.as_deref() == Some(version.as_str()),
                tags: tags.map_or_else(Vec::new, |t| t.split(',').map(str::to_owned).collect()),
                version,
                draft,
                published_at,
            })
            .collect())
    }

    /// The version asked for, or the active one. `None` if there is none.
    pub fn find(&self, name: &str, version: Option<&str>) -> Result<Option<Found>, String> {
        let version = match version {
            Some(version) => Some(version.to_owned()),
            None => self.active(name)?,
        };
        let Some(version) = version else {
            return Ok(None);
        };
        Ok(self.version(name, &version)?.map(|(_, folder)| Found {
            folder: self.root.join(folder),
            version,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(folder: &Path, text: &str) {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join(ENTRY), text).unwrap();
    }

    fn text(store: &Store, version: Option<&str>) -> String {
        let found = store.find("bill", version).unwrap().unwrap();
        std::fs::read_to_string(found.folder.join(ENTRY)).unwrap()
    }

    #[test]
    fn versions_stay_and_the_active_one_can_go_back() {
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join("bill");
        let mut store = Store::open(&folder.path().join("data")).unwrap();
        for (content, version) in [("one", "1"), ("two", "2"), ("three", "3")] {
            template(&source, content);
            store.publish(&source, "bill", version, false).unwrap();
        }
        assert_eq!(text(&store, None), "three");
        assert_eq!(text(&store, Some("1")), "one");
        assert!(store.publish(&source, "bill", "1", false).is_err());
        assert!(store.publish(&source, "bill", "1", true).is_err());

        assert_eq!(store.rollback("bill", None).unwrap(), "2");
        assert_eq!(store.rollback("bill", None).unwrap(), "1");
        assert!(store.rollback("bill", None).is_err());
        store.activate("bill", "3").unwrap();
        assert_eq!(store.rollback("bill", Some("2")).unwrap(), "2");
        assert_eq!(text(&store, None), "two");
    }

    #[test]
    fn a_draft_can_change_and_is_not_active() {
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join("bill");
        let data = folder.path().join("data");
        let mut store = Store::open(&data).unwrap();
        template(&source, "one");
        store.publish(&source, "bill", "1", true).unwrap();
        assert!(store.find("bill", None).unwrap().is_none());
        assert!(store.activate("bill", "1").is_err());
        template(&source, "two");
        store.publish(&source, "bill", "1", true).unwrap();
        assert_eq!(text(&store, Some("1")), "two");
        assert_eq!(std::fs::read_dir(data.join("files")).unwrap().count(), 1);
        store.publish(&source, "bill", "1", false).unwrap();
        assert_eq!(text(&store, None), "two");
    }

    #[test]
    fn tags_move_and_history_shows_them() {
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join("bill");
        template(&source, "one");
        let mut store = Store::open(&folder.path().join("data")).unwrap();
        store.publish(&source, "bill", "1", false).unwrap();
        store.publish(&source, "bill", "2", true).unwrap();
        store.tag("bill", "1", "gst-2026").unwrap();
        store.tag("bill", "2", "gst-2026").unwrap();
        let history = store.history("bill").unwrap();
        assert_eq!(history[0].version, "2");
        assert_eq!(history[0].tags, ["gst-2026"]);
        assert!(history[1].active && history[1].tags.is_empty());
        let listed = store.list().unwrap();
        assert_eq!(listed[0].versions, 2);
        assert_eq!(listed[0].active.as_deref(), Some("1"));
    }

    #[test]
    fn names_cannot_leave_the_data_folder_and_hidden_files_stay_behind() {
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join("bill");
        template(&source, "one");
        std::fs::write(source.join(".secret"), "x").unwrap();
        let mut store = Store::open(&folder.path().join("data")).unwrap();
        assert!(store.publish(&source, "../bill", "1", false).is_err());
        assert!(store.publish(&source, "bill", "../1", false).is_err());
        store.publish(&source, "bill", "1", false).unwrap();
        let found = store.find("bill", None).unwrap().unwrap();
        assert!(!found.folder.join(".secret").exists());
    }
}
