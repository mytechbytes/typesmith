//! Backup and restore: one ZIP of the database and the published templates.
//! PDFs of finished jobs are not kept in it, nor the settings file, nor, unless
//! asked for, the key that opens stored passwords.

use std::fs::File;
use std::io::{Seek, Write};
use std::path::Path;

use rusqlite::Connection;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use crate::store::{Store, database};

const DATABASE: &str = "typesmith.db";
/// What an admin changed over HTTP.
const SETTINGS: &str = "settings.toml";
/// Connections an admin added, with their passwords, and the files they read.
const CONNECTIONS: &str = "connections.json";
const FILES: &str = crate::database::FILES;
use crate::protect::KEY_FILE;
use crate::setup;

fn add<W: Write + Seek>(zip: &mut ZipWriter<W>, path: &Path, name: &str) -> Result<(), String> {
    let failed = |e: std::io::Error| {
        format!(
            "Cannot read {}: {e}. If a draft was being published, try again.",
            path.display()
        )
    };
    if path.is_dir() {
        for entry in std::fs::read_dir(path).map_err(failed)? {
            let entry = entry.map_err(failed)?;
            let inner = format!("{name}/{}", entry.file_name().to_string_lossy());
            add(zip, &entry.path(), &inner)?;
        }
        return Ok(());
    }
    let mut from = File::open(path).map_err(failed)?;
    let options = SimpleFileOptions::default().large_file(true);
    zip.start_file(name, options).map_err(|e| e.to_string())?;
    std::io::copy(&mut from, zip).map_err(failed)?;
    Ok(())
}

/// Writes a backup of the data folder, which a running server may be using.
pub fn backup(data: &Path, to: &Path, with_key: bool) -> Result<(), String> {
    if to.exists() {
        return Err(format!("{} is there already.", to.display()));
    }
    if !data.join(DATABASE).is_file() {
        return Err(format!("There is no data in {}.", data.display()));
    }
    let failed = |e: std::io::Error| format!("Cannot write {}: {e}", to.display());
    let copy = to.with_extension("db.part");
    let part = to.with_extension("part");
    let _ = std::fs::remove_file(&copy);
    let result = (|| {
        // The database as it is at one moment.
        let store = Store::open(data)?;
        let target = copy.to_str().ok_or("That file name cannot be used.")?;
        store
            .db
            .execute("vacuum into ?1", [target])
            .map_err(database)?;
        let snapshot = Connection::open(&copy).map_err(database)?;
        // Their PDFs are not in the backup.
        // A finished batch goes whole; one in hand renders its records again.
        snapshot
            .execute_batch(
                "delete from jobs where batch in
                     (select id from batches where status <> 'running');
                 delete from batches where status <> 'running';
                 delete from jobs where status = 'done' and batch is null;
                 update jobs set status = 'queued', attempts = 0, finished = null
                     where status = 'done';
                 delete from deliveries where source not in (select id from jobs)
                     and source not in (select id from batches);",
            )
            .map_err(database)?;
        let folders: Vec<String> = snapshot
            .prepare("select folder from versions")
            .and_then(|mut query| query.query_map([], |row| row.get(0))?.collect())
            .map_err(database)?;
        drop(snapshot);

        let mut zip = ZipWriter::new(File::create(&part).map_err(failed)?);
        add(&mut zip, &copy, DATABASE)?;
        for name in [SETTINGS, KEY_FILE] {
            if (name != KEY_FILE || with_key) && data.join(name).is_file() {
                add(&mut zip, &data.join(name), name)?;
            }
        }
        for name in [CONNECTIONS, FILES, setup::FILE] {
            if data.join(name).exists() {
                add(&mut zip, &data.join(name), name)?;
            }
        }
        for folder in folders {
            add(&mut zip, &data.join(&folder), &folder)?;
        }
        let file = zip.finish().map_err(|e| e.to_string())?;
        file.sync_all().map_err(failed)?;
        std::fs::rename(&part, to).map_err(failed)
    })();
    let _ = std::fs::remove_file(&copy);
    let _ = std::fs::remove_file(&part);
    result
}

/// Fills an empty data folder from a backup.
pub fn restore(data: &Path, from: &Path) -> Result<(), String> {
    if data.join(DATABASE).exists() {
        return Err(format!(
            "{} has data already. Restore into an empty folder.",
            data.display()
        ));
    }
    let unreadable = |e: &dyn std::fmt::Display| format!("Cannot read {}: {e}", from.display());
    let file = File::open(from).map_err(|e| unreadable(&e))?;
    let mut archive = ZipArchive::new(file).map_err(|e| unreadable(&e))?;
    if archive.index_for_name(DATABASE).is_none() {
        return Err(format!("{} is not a TypeSmith backup.", from.display()));
    }
    // The database goes in last and under another name, so that a restore that
    // stops part way can be run again.
    let part = data.join("typesmith.db.part");
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|e| unreadable(&e))?;
        let inside = entry
            .enclosed_name()
            .filter(|name| {
                name == Path::new(DATABASE)
                    || name == Path::new(SETTINGS)
                    || name == Path::new(KEY_FILE)
                    || name == Path::new(CONNECTIONS)
                    || name == Path::new(setup::FILE)
                    || name.starts_with(FILES)
                    || name.starts_with("files")
            })
            .filter(|_| !entry.is_symlink())
            .ok_or(format!("{} does not belong in a backup.", entry.name()))?;
        let target = match inside == Path::new(DATABASE) {
            true => part.clone(),
            false => data.join(&inside),
        };
        let failed = |e: std::io::Error| format!("Cannot write {}: {e}", target.display());
        std::fs::create_dir_all(target.parent().unwrap_or(data)).map_err(failed)?;
        let mut file = File::create(&target).map_err(failed)?;
        std::io::copy(&mut entry, &mut file).map_err(failed)?;
        #[cfg(unix)]
        if inside == Path::new(KEY_FILE) {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(0o600))
                .map_err(failed)?;
        }
        file.sync_all().map_err(failed)?;
    }
    std::fs::rename(&part, data.join(DATABASE))
        .map_err(|e| format!("Cannot finish restoring: {e}"))?;
    Store::open(data).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_backed_up_comes_back_and_nothing_is_written_over() {
        let folder = tempfile::tempdir().unwrap();
        let template = folder.path().join("template");
        std::fs::create_dir_all(template.join("queries")).unwrap();
        std::fs::write(template.join("report.typ"), "Hello").unwrap();
        std::fs::write(template.join("queries/a.sql"), "select 1").unwrap();
        let data = folder.path().join("data");
        let mut store = Store::open(&data).unwrap();
        store.publish(&template, "a", "1", false).unwrap();
        std::fs::write(data.join(SETTINGS), "workers = 2").unwrap();
        std::fs::write(data.join(CONNECTIONS), "{}").unwrap();
        std::fs::create_dir(data.join(FILES)).unwrap();
        std::fs::write(data.join(FILES).join("a.csv"), "a").unwrap();

        let file = folder.path().join("backup.zip");
        // The store is still open, as a server's would be.
        backup(&data, &file, true).unwrap();
        assert!(backup(&data, &file, true).is_err());

        let again = folder.path().join("again");
        restore(&again, &file).unwrap();
        assert!(again.join(CONNECTIONS).is_file());
        assert!(again.join(FILES).join("a.csv").is_file());
        let found = Store::open(&again)
            .unwrap()
            .find("a", None)
            .unwrap()
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(found.folder.join("queries/a.sql")).unwrap(),
            "select 1"
        );
        assert!(found.folder.starts_with(&again));
        assert!(again.join(SETTINGS).is_file());
        assert!(restore(&again, &file).is_err());
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 4);
    }
}
