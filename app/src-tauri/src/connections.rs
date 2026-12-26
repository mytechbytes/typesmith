//! Saved connections to data. The list is a file in the app's data folder;
//! passwords and tokens are kept by the system's keychain, never in it.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Manager};
use typesmith_connect::{Connection, Limits, Source, is_name, test};
use typesmith_workspace::write_safely;

use crate::files;

/// The service the secrets are filed under in the keychain.
const SERVICE: &str = "TypeSmith Studio";

const TEST: Limits = Limits {
    rows: 100,
    timeout: Duration::from_secs(30),
};

pub struct Connections {
    file: Option<PathBuf>,
    /// One change to the file at a time.
    changing: Mutex<()>,
}

#[derive(Serialize)]
pub struct Saved {
    connection: Connection,
    /// A password or token is in the keychain for it.
    has_secret: bool,
}

impl Connections {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            file: folder.map(|f| f.join("connections.json")),
            changing: Mutex::new(()),
        }
    }

    fn read(&self) -> Result<Vec<Connection>, String> {
        let Some(file) = &self.file else {
            return Ok(Vec::new());
        };
        match std::fs::read_to_string(file) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|e| format!("Could not read {}: {e}", file.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(format!("Could not read {}: {e}", file.display())),
        }
    }

    fn write(&self, list: &[Connection]) -> Result<(), String> {
        let file = self.file.as_ref().ok_or("There is nowhere to save this.")?;
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
        write_safely(file, text.as_bytes())
            .map_err(|e| format!("Could not save {}: {e}", file.display()))
    }

    fn find(&self, name: &str) -> Result<Option<Connection>, String> {
        Ok(self.read()?.into_iter().find(|c| c.name == name))
    }
}

/// The list with `connection` saved in the place of `previous`.
fn placed(
    mut list: Vec<Connection>,
    connection: Connection,
    previous: Option<&str>,
) -> Result<Vec<Connection>, String> {
    if !is_name(&connection.name) {
        return Err("A name is letters, digits, - and _, such as billing.".into());
    }
    let taken = list
        .iter()
        .any(|c| c.name == connection.name && Some(c.name.as_str()) != previous);
    if taken {
        return Err(format!(
            "There is already a connection {}.",
            connection.name
        ));
    }
    match list.iter_mut().find(|c| Some(c.name.as_str()) == previous) {
        Some(found) => *found = connection,
        None => list.push(connection),
    }
    list.sort_by_key(|c| c.name.to_lowercase());
    Ok(list)
}

fn entry(name: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, name).map_err(|e| format!("The keychain cannot be used: {e}"))
}

fn stored(name: &str) -> Result<Option<String>, String> {
    match entry(name)?.get_password() {
        Ok(secret) => Ok(Some(secret)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("Could not read the keychain: {e}")),
    }
}

fn keep(name: &str, secret: Option<&str>) -> Result<(), String> {
    let entry = entry(name)?;
    let done = match secret {
        Some(secret) => entry.set_password(secret),
        None => match entry.delete_credential() {
            Err(keyring::Error::NoEntry) => Ok(()),
            done => done,
        },
    };
    done.map_err(|e| format!("Could not change the keychain: {e}"))
}

/// The secret to use: the one just typed, or the saved one. A saved one is only
/// sent where it was saved for, so a changed address needs it typed again.
fn secret_for(
    handle: &AppHandle,
    source: &Source,
    typed: Option<String>,
    previous: Option<&str>,
) -> Result<Option<String>, String> {
    if !source.takes_secret() {
        return Ok(None);
    }
    if typed.is_some() {
        return Ok(typed);
    }
    let Some(name) = previous else {
        return Ok(None);
    };
    let Some(saved) = handle.state::<Connections>().find(name)? else {
        return Ok(None);
    };
    let secret = stored(name)?;
    if secret.is_some() && saved.source.destination() != source.destination() {
        return Err("The address or user changed: type the password or token again.".into());
    }
    Ok(secret)
}

#[tauri::command]
pub async fn connection_list(handle: AppHandle) -> Result<Vec<Saved>, String> {
    let list = handle.state::<Connections>().read()?;
    Ok(list
        .into_iter()
        .map(|connection| Saved {
            // A keychain that is locked or missing still lets the list show.
            has_secret: connection.source.takes_secret()
                && stored(&connection.name).ok().flatten().is_some(),
            connection,
        })
        .collect())
}

/// `secret` replaces the saved one; without it the saved one stays.
#[tauri::command]
pub async fn connection_save(
    handle: AppHandle,
    connection: Connection,
    secret: Option<String>,
    previous: Option<String>,
) -> Result<(), String> {
    let store = handle.state::<Connections>();
    let _turn = store.changing.lock().unwrap();
    let name = connection.name.clone();
    let source = connection.source.clone();
    let previous = previous.as_deref();
    let old = previous.map(|p| store.find(p)).transpose()?.flatten();
    let list = placed(store.read()?, connection, previous)?;
    // The keychain is only touched for a connection that signs in, so that the
    // others work where there is none.
    let had = old.as_ref().is_some_and(|o| o.source.takes_secret());
    let moved = old
        .as_ref()
        .is_some_and(|o| o.source.destination() != source.destination());
    // A saved secret for another address is dropped rather than moved.
    let kept = if moved && secret.is_none() {
        None
    } else {
        secret_for(&handle, &source, secret, previous)?
    };
    match &kept {
        Some(secret) => keep(&name, Some(secret))?,
        None if had => keep(&name, None)?,
        None => {}
    }
    if let Some(old) = previous.filter(|old| had && *old != name) {
        keep(old, None)?;
    }
    store.write(&list)
}

#[tauri::command]
pub async fn connection_delete(handle: AppHandle, name: String) -> Result<(), String> {
    let store = handle.state::<Connections>();
    let _turn = store.changing.lock().unwrap();
    let mut list = store.read()?;
    if list
        .iter()
        .any(|c| c.name == name && c.source.takes_secret())
    {
        keep(&name, None)?;
    }
    list.retain(|c| c.name != name);
    store.write(&list)
}

#[tauri::command]
pub async fn connection_test(
    handle: AppHandle,
    connection: Connection,
    secret: Option<String>,
    previous: Option<String>,
) -> Result<(), String> {
    let secret = secret_for(&handle, &connection.source, secret, previous.as_deref())?;
    test(&connection.source, secret.as_deref(), TEST).await
}

/// A file for a connection to read.
#[tauri::command]
pub async fn connection_file(handle: AppHandle, kind: String) -> Result<Option<String>, String> {
    let dialog = match kind.as_str() {
        "csv" => files(&handle).add_filter("CSV", &["csv", "tsv", "txt"]),
        "sqlite" => files(&handle).add_filter("SQLite", &["db", "sqlite", "sqlite3"]),
        _ => files(&handle).add_filter("JSON", &["json"]),
    };
    Ok(dialog
        .blocking_pick_file()
        .and_then(|f| f.into_path().ok())
        .map(|p| p.to_string_lossy().into_owned()))
}

/// A saved connection and its password or token.
pub(crate) fn ready(
    handle: &AppHandle,
    name: &str,
) -> Result<Option<(Connection, Option<String>)>, String> {
    let Some(connection) = handle.state::<Connections>().find(name)? else {
        return Ok(None);
    };
    let secret = if connection.source.takes_secret() {
        stored(name)?
    } else {
        None
    };
    Ok(Some((connection, secret)))
}

/// Saves a connection that a report file carried, unless the name is taken.
pub(crate) fn add(
    handle: &AppHandle,
    connection: Connection,
    secret: Option<String>,
) -> Result<(), String> {
    let store = handle.state::<Connections>();
    let _turn = store.changing.lock().unwrap();
    let name = connection.name.clone();
    let takes = connection.source.takes_secret();
    let list = placed(store.read()?, connection, None)?;
    if let Some(secret) = secret.filter(|s| takes && !s.is_empty()) {
        keep(&name, Some(&secret))?;
    }
    store.write(&list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(name: &str) -> Connection {
        Connection {
            name: name.into(),
            source: Source::Json {
                path: String::new(),
                text: "{}".into(),
            },
        }
    }

    fn names(list: &[Connection]) -> Vec<&str> {
        list.iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn a_save_adds_renames_and_refuses_a_taken_name() {
        let list = placed(Vec::new(), json("sales"), None).unwrap();
        let list = placed(list, json("Billing"), None).unwrap();
        assert_eq!(names(&list), ["Billing", "sales"]);
        assert!(placed(list.clone(), json("sales"), None).is_err());
        assert!(placed(list.clone(), json("sales"), Some("Billing")).is_err());
        assert!(placed(list.clone(), json("a b"), None).is_err());
        let list = placed(list, json("accounts"), Some("Billing")).unwrap();
        assert_eq!(names(&list), ["accounts", "sales"]);
    }

    #[test]
    fn the_list_is_kept_in_a_file() {
        let folder = tempfile::tempdir().unwrap();
        let store = Connections::new(Some(folder.path().join("new")));
        assert!(store.read().unwrap().is_empty());
        store.write(&[json("sales")]).unwrap();
        assert_eq!(store.find("sales").unwrap(), Some(json("sales")));
    }

    /// Writes a made-up entry to the real keychain and removes it.
    #[test]
    #[ignore = "uses this computer's keychain"]
    fn a_secret_is_kept_read_and_removed() {
        let name = "typesmith-keychain-test";
        keep(name, Some("made-up")).unwrap();
        assert_eq!(stored(name).unwrap().as_deref(), Some("made-up"));
        keep(name, None).unwrap();
        assert_eq!(stored(name).unwrap(), None);
        keep(name, None).unwrap();
    }
}
