//! Published templates: their files in the data folder, and in SQLite which
//! versions there are and which one is used.
//!
//! A published version is a copy that is never changed. A draft may be
//! published over, and is rendered only when asked for by its number. A version
//! published over HTTP waits to be approved, unless auto-approve is on, and only
//! an approved version can be made active.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use typesmith_engine::data_setup;

use crate::render::ENTRY;
use typesmith_connect::Report;

/// Each step takes the database one version further.
const MIGRATIONS: [&str; 12] = [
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
    "
    alter table versions add column state text not null default 'approved';
    update versions set state = 'draft' where draft;
    alter table versions drop column draft;
    -- Who did what to a version, and when.
    create table events (
        id integer primary key,
        template text not null,
        version text not null,
        action text not null,
        actor text not null,
        note text,
        at text not null default (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
    -- Auto-approve. The row with no template is for the whole server.
    create table auto_approve (
        template text primary key,
        enabled integer not null
    );
    alter table keys rename column scope to permissions;
    update keys set permissions = case permissions
        when 'render' then 'read'
        when 'publish' then 'read,write'
        else 'read,write,approve,admin'
    end;
",
    "
    create table users (
        name text primary key,
        password text not null,
        role text not null,
        disabled integer not null default 0,
        created_at text not null default (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
    create table sessions (
        hash text primary key,
        user text not null,
        expires_at text not null
    );
",
    "
    create table batches (
        id text primary key,
        key_id text not null,
        template text not null,
        version text not null,
        output text not null,
        status text not null default 'running',
        failure text,
        created_at text not null default (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        finished integer
    );
    -- A batch's records are jobs.
    alter table jobs add column batch text;
    alter table jobs add column record integer;
    alter table jobs add column name text;
    create index jobs_by_batch on jobs (batch, status);
    drop index jobs_by_status;
    create index jobs_by_status on jobs (status, batch);
",
    "
    create table schedules (
        id text primary key,
        key_id text not null,
        name text not null,
        cron text not null,
        zone text not null,
        kind text not null,
        request text not null,
        enabled integer not null default 1,
        -- Seconds; none if it is paused or will never be due.
        next_run integer,
        created_at text not null default (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );
    -- Each time a schedule was due, and what came of it.
    create table schedule_runs (
        id integer primary key,
        schedule text not null,
        due integer not null,
        status text not null default 'pending',
        made text,
        message text,
        attempts integer not null default 0,
        run_after integer not null default 0
    );
    create index runs_by_status on schedule_runs (status, run_after);
    create index runs_by_schedule on schedule_runs (schedule, id);
",
    "
    create table deliveries (
        id integer primary key,
        -- The job or batch it is for.
        source text not null,
        kind text not null,
        target text not null,
        subject text,
        -- What a download link is known by.
        token text not null unique,
        status text not null default 'waiting',
        attempts integer not null default 0,
        run_after integer not null default 0,
        message text
    );
    create index deliveries_by_status on deliveries (status, run_after);
    create index deliveries_by_source on deliveries (source);
",
    "
    -- How the PDF is to be protected, sealed with the data folder's key.
    alter table jobs add column protect text;
    alter table batches add column protect text;
",
    "
    -- Whether the PDF is to be signed.
    alter table jobs add column sign integer not null default 0;
    alter table batches add column sign integer not null default 0;
",
    "
    -- How the job or batch a run made ended, kept after it is removed.
    alter table schedule_runs add column outcome text;
    alter table schedule_runs add column undelivered integer not null default 0;
",
    "
    -- Why the server paused it; none if a person did, or it is not paused.
    alter table schedules add column paused text;
",
];

/// Who is said to have done what is done on the server's own machine.
pub const LOCAL: &str = "local";

/// Where a version stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Draft,
    Pending,
    Approved,
    Rejected,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
        }
    }

    fn named(name: &str) -> Self {
        match name {
            "draft" => Self::Draft,
            "approved" => Self::Approved,
            "rejected" => Self::Rejected,
            // What is not understood is not let through.
            _ => Self::Pending,
        }
    }
}

pub struct Store {
    pub(crate) db: Connection,
    root: PathBuf,
}

#[derive(serde::Serialize)]
pub struct Listed {
    pub name: String,
    pub active: Option<String>,
    pub versions: u32,
    /// How many wait to be approved.
    pub pending: u32,
}

/// One thing done to a version.
#[derive(serde::Serialize)]
pub struct Event {
    pub action: String,
    /// The id of the key that did it, or `local`.
    pub by: String,
    pub at: String,
    pub note: Option<String>,
}

/// A version waiting to be approved.
#[derive(serde::Serialize)]
pub struct Waiting {
    pub template: String,
    pub version: String,
    pub published_at: String,
}

#[derive(serde::Serialize)]
pub struct Version {
    pub version: String,
    pub state: State,
    pub active: bool,
    pub published_at: String,
    pub tags: Vec<String>,
    /// The first first.
    pub history: Vec<Event>,
}

/// The version to render.
#[derive(Debug)]
pub struct Found {
    pub version: String,
    pub folder: PathBuf,
    pub state: State,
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

fn note(
    db: &Connection,
    name: &str,
    version: &str,
    action: &str,
    by: &str,
    why: Option<&str>,
) -> Result<(), String> {
    db.execute(
        "insert into events (template, version, action, actor, note) values (?1, ?2, ?3, ?4, ?5)",
        params![name, version, action, by, why],
    )
    .map(|_| ())
    .map_err(database)
}

fn make_active(db: &Connection, name: &str, version: &str, by: &str) -> Result<(), String> {
    db.execute(
        "insert into activations (template, version) values (?1, ?2)",
        [name, version],
    )
    .map_err(database)?;
    note(db, name, version, "activated", by, None)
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

    /// Where the version stands and where its files are.
    fn version(&self, name: &str, version: &str) -> Result<Option<(State, String)>, String> {
        self.db
            .query_row(
                "select state, folder from versions where template = ?1 and version = ?2",
                [name, version],
                |row| Ok((State::named(&row.get::<_, String>(0)?), row.get(1)?)),
            )
            .optional()
            .map_err(database)
    }

    fn known(&self, name: &str, version: &str) -> Result<(State, String), String> {
        self.version(name, version)?
            .ok_or(format!("There is no version {version} of {name}."))
    }

    /// Whether a version published over HTTP is approved without being asked.
    pub fn auto_approved(&self, name: &str) -> Result<bool, String> {
        self.db
            .query_row(
                // The report's own setting comes before the server's.
                "select enabled from auto_approve where template in (?1, '')
                 order by template = '' limit 1",
                [name],
                |row| row.get(0),
            )
            .optional()
            .map(|found| found.unwrap_or(false))
            .map_err(database)
    }

    /// The server's setting, and the reports that have their own.
    pub fn auto_approve(&self) -> Result<(bool, BTreeMap<String, bool>), String> {
        let mut reports: BTreeMap<String, bool> = self
            .db
            .prepare("select template, enabled from auto_approve")
            .and_then(|mut query| {
                query
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect()
            })
            .map_err(database)?;
        let server = reports.remove("").unwrap_or(false);
        Ok((server, reports))
    }

    /// With no name, for the server. With none for `enabled`, a report goes back
    /// to doing as the server does.
    pub fn set_auto_approve(
        &mut self,
        name: Option<&str>,
        enabled: Option<bool>,
    ) -> Result<(), String> {
        if let Some(name) = name.filter(|n| !is_name(n)) {
            return Err(format!("{name} cannot be a template name."));
        }
        let name = name.unwrap_or("");
        match enabled {
            Some(enabled) => self.db.execute(
                "insert or replace into auto_approve (template, enabled) values (?1, ?2)",
                params![name, enabled],
            ),
            None => self
                .db
                .execute("delete from auto_approve where template = ?1", [name]),
        }
        .map(|_| ())
        .map_err(database)
    }

    /// Copies the template folder `source` in, from the server's own machine. A
    /// version that is not a draft is approved and becomes the active one.
    pub fn publish(
        &mut self,
        source: &Path,
        name: &str,
        version: &str,
        draft: bool,
    ) -> Result<(), String> {
        let state = if draft { State::Draft } else { State::Approved };
        self.add(source, name, version, state, LOCAL).map(|_| ())
    }

    /// As `publish`, for what arrives over HTTP: a version that is not a draft
    /// waits to be approved, unless auto-approve is on. Returns where it stands.
    pub fn submit(
        &mut self,
        source: &Path,
        name: &str,
        version: &str,
        draft: bool,
        by: &str,
    ) -> Result<State, String> {
        let state = if draft {
            State::Draft
        } else if self.auto_approved(name)? {
            State::Approved
        } else {
            State::Pending
        };
        self.add(source, name, version, state, by)
    }

    fn add(
        &mut self,
        source: &Path,
        name: &str,
        version: &str,
        state: State,
        by: &str,
    ) -> Result<State, String> {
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
        let recorded = copy(source, &target, &skip)
            .and_then(|()| self.record(name, version, state, &folder, by));
        match recorded {
            Ok(replaced) => {
                if let Some(old) = replaced {
                    let _ = std::fs::remove_dir_all(self.root.join(old));
                }
                Ok(state)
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
        state: State,
        folder: &str,
        by: &str,
    ) -> Result<Option<String>, String> {
        let change = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(database)?;
        let before: Option<(String, String)> = change
            .query_row(
                "select state, folder from versions where template = ?1 and version = ?2",
                [name, version],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(database)?;
        if before.as_ref().is_some_and(|(was, _)| was != "draft") {
            return Err(format!(
                "Version {version} of {name} is published and cannot be changed. Use a new number."
            ));
        }
        change
            .execute(
                "insert or replace into versions (template, version, state, folder)
                 values (?1, ?2, ?3, ?4)",
                params![name, version, state.name(), folder],
            )
            .map_err(database)?;
        let action = match state {
            State::Draft => "saved as a draft",
            _ => "published",
        };
        note(&change, name, version, action, by, None)?;
        if state == State::Approved {
            make_active(&change, name, version, by)?;
        }
        change.commit().map_err(database)?;
        Ok(before.map(|(_, folder)| folder))
    }

    /// Accepts a waiting version, which becomes the active one.
    pub fn approve(&mut self, name: &str, version: &str, by: &str) -> Result<(), String> {
        self.review(name, version, State::Approved, by, None)
    }

    /// Turns a waiting version down, saying why.
    pub fn reject(
        &mut self,
        name: &str,
        version: &str,
        reason: &str,
        by: &str,
    ) -> Result<(), String> {
        let reason = reason.trim();
        if reason.is_empty() || reason.len() > 1000 {
            return Err("Give a reason, of no more than 1000 characters.".into());
        }
        self.review(name, version, State::Rejected, by, Some(reason))
    }

    fn review(
        &mut self,
        name: &str,
        version: &str,
        to: State,
        by: &str,
        why: Option<&str>,
    ) -> Result<(), String> {
        let (now, _) = self.known(name, version)?;
        let change = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(database)?;
        // Said again here, so that two reviewers cannot both decide.
        let changed = change
            .execute(
                "update versions set state = ?3
                 where template = ?1 and version = ?2 and state = 'pending'",
                params![name, version, to.name()],
            )
            .map_err(database)?;
        if changed == 0 {
            return Err(format!(
                "Version {version} of {name} is {}, not waiting to be approved.",
                now.name()
            ));
        }
        note(&change, name, version, to.name(), by, why)?;
        if to == State::Approved {
            make_active(&change, name, version, by)?;
        }
        change.commit().map_err(database)
    }

    pub fn activate(&mut self, name: &str, version: &str, by: &str) -> Result<(), String> {
        match self.known(name, version)?.0 {
            State::Approved => {}
            State::Draft => {
                return Err(format!(
                    "Version {version} of {name} is a draft. Publish it first."
                ));
            }
            State::Pending => {
                return Err(format!(
                    "Version {version} of {name} is waiting to be approved."
                ));
            }
            State::Rejected => {
                return Err(format!("Version {version} of {name} was rejected."));
            }
        }
        if self.active(name)?.as_deref() != Some(version) {
            make_active(&self.db, name, version, by)?;
        }
        Ok(())
    }

    /// Makes `version` active, or with none the one that was active before.
    /// Returns the version now in use.
    pub fn rollback(
        &mut self,
        name: &str,
        version: Option<&str>,
        by: &str,
    ) -> Result<String, String> {
        if let Some(version) = version {
            self.activate(name, version, by)?;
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
        note(&change, name, before, "activated", by, Some("rolled back"))?;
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
        let names: Vec<(String, u32, u32)> = self
            .db
            .prepare(
                "select template, count(*), sum(state = 'pending') from versions
                 group by template order by template",
            )
            .and_then(|mut query| {
                query
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                    .collect()
            })
            .map_err(database)?;
        names
            .into_iter()
            .map(|(name, versions, pending)| {
                Ok(Listed {
                    active: self.active(&name)?,
                    name,
                    versions,
                    pending,
                })
            })
            .collect()
    }

    /// Everything waiting to be approved, the longest waiting first.
    pub fn waiting(&self) -> Result<Vec<Waiting>, String> {
        self.db
            .prepare(
                "select template, version, published_at from versions
                 where state = 'pending' order by rowid",
            )
            .and_then(|mut query| {
                query
                    .query_map([], |row| {
                        Ok(Waiting {
                            template: row.get(0)?,
                            version: row.get(1)?,
                            published_at: row.get(2)?,
                        })
                    })?
                    .collect()
            })
            .map_err(database)
    }

    fn events(&self, name: &str, version: &str) -> Result<Vec<Event>, String> {
        self.db
            .prepare(
                "select action, actor, at, note from events
                 where template = ?1 and version = ?2 order by id",
            )
            .and_then(|mut query| {
                query
                    .query_map([name, version], |row| {
                        Ok(Event {
                            action: row.get(0)?,
                            by: row.get(1)?,
                            at: row.get(2)?,
                            note: row.get(3)?,
                        })
                    })?
                    .collect()
            })
            .map_err(database)
    }

    /// The versions of a template, the latest first.
    pub fn history(&self, name: &str) -> Result<Vec<Version>, String> {
        let active = self.active(name)?;
        let rows: Vec<(String, String, String, Option<String>)> = self
            .db
            .prepare(
                "select v.version, v.state, v.published_at,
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
        rows.into_iter()
            .map(|(version, state, published_at, tags)| {
                Ok(Version {
                    active: active.as_deref() == Some(version.as_str()),
                    tags: tags.map_or_else(Vec::new, |t| t.split(',').map(str::to_owned).collect()),
                    history: self.events(name, &version)?,
                    state: State::named(&state),
                    version,
                    published_at,
                })
            })
            .collect()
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
        Ok(self.version(name, &version)?.map(|(state, folder)| Found {
            folder: self.root.join(folder),
            version,
            state,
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

        assert_eq!(store.rollback("bill", None, LOCAL).unwrap(), "2");
        assert_eq!(store.rollback("bill", None, LOCAL).unwrap(), "1");
        assert!(store.rollback("bill", None, LOCAL).is_err());
        store.activate("bill", "3", LOCAL).unwrap();
        assert_eq!(store.rollback("bill", Some("2"), LOCAL).unwrap(), "2");
        assert_eq!(text(&store, None), "two");
    }

    #[test]
    fn an_older_database_keeps_what_it_had() {
        let folder = tempfile::tempdir().unwrap();
        let db = Connection::open(folder.path().join("typesmith.db")).unwrap();
        for step in &MIGRATIONS[..3] {
            db.execute_batch(step).unwrap();
        }
        db.execute_batch(
            "pragma user_version = 3;
             insert into versions (template, version, draft, folder)
                 values ('bill', '1', 0, 'a'), ('bill', '2', 1, 'b');
             insert into activations (template, version) values ('bill', '1');
             insert into keys (id, hash, scope, name)
                 values ('r', 'x', 'render', ''), ('p', 'y', 'publish', ''),
                        ('a', 'z', 'admin', '');",
        )
        .unwrap();
        drop(db);

        let store = Store::open(folder.path()).unwrap();
        let versions = store.history("bill").unwrap();
        let states: Vec<State> = versions.iter().map(|v| v.state).collect();
        assert_eq!(states, [State::Draft, State::Approved]);
        assert!(versions[1].active);
        assert!(!store.auto_approved("bill").unwrap());
        let held: Vec<String> = store
            .keys()
            .unwrap()
            .iter()
            .map(|k| k.permissions.names().join(","))
            .collect();
        assert_eq!(held, ["read", "read,write", "read,write,approve,admin"]);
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
        assert!(store.activate("bill", "1", LOCAL).is_err());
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
