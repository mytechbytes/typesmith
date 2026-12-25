//! API keys. A key is shown once, when it is made; only its SHA-256 is kept.
//! A key is 32 random bytes, so it cannot be guessed from the hash.

use rusqlite::OptionalExtension;
use sha2::{Digest, Sha256};

use crate::store::{Store, database};

/// What a key may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Render,
    /// Publishing, and rendering too.
    Publish,
    /// Managing the server, and all the above.
    Admin,
}

impl Scope {
    pub fn name(self) -> &'static str {
        match self {
            Self::Render => "render",
            Self::Publish => "publish",
            Self::Admin => "admin",
        }
    }
}

pub struct Key {
    pub id: String,
    pub scope: Scope,
    pub name: String,
    pub created_at: String,
    pub revoked_at: Option<String>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hash(key: &str) -> String {
    hex(&Sha256::digest(key.as_bytes()))
}

fn scope(name: &str) -> Scope {
    match name {
        "publish" => Scope::Publish,
        "admin" => Scope::Admin,
        _ => Scope::Render,
    }
}

impl Store {
    /// Makes a key and returns it. It cannot be read again.
    pub fn create_key(&mut self, allowed: Scope, name: &str) -> Result<String, String> {
        let mut random = [0; 36];
        getrandom::fill(&mut random).map_err(|e| format!("No random numbers: {e}"))?;
        let id = hex(&random[..4]);
        let key = format!("ts_{id}_{}", hex(&random[4..]));
        self.db
            .execute(
                "insert into keys (id, hash, scope, name) values (?1, ?2, ?3, ?4)",
                [&id, &hash(&key), allowed.name(), name],
            )
            .map_err(database)?;
        Ok(key)
    }

    /// The id and scope of a key that is in force.
    pub fn check_key(&self, key: &str) -> Result<Option<(String, Scope)>, String> {
        self.db
            .query_row(
                "select id, scope from keys where hash = ?1 and revoked_at is null",
                [hash(key)],
                |row| Ok((row.get(0)?, scope(&row.get::<_, String>(1)?))),
            )
            .optional()
            .map_err(database)
    }

    pub fn keys(&self) -> Result<Vec<Key>, String> {
        self.db
            .prepare("select id, scope, name, created_at, revoked_at from keys order by rowid")
            .and_then(|mut query| {
                query
                    .query_map([], |row| {
                        Ok(Key {
                            id: row.get(0)?,
                            scope: scope(&row.get::<_, String>(1)?),
                            name: row.get(2)?,
                            created_at: row.get(3)?,
                            revoked_at: row.get(4)?,
                        })
                    })?
                    .collect()
            })
            .map_err(database)
    }

    /// Ends a key at once. It stays in the list.
    pub fn revoke_key(&mut self, id: &str) -> Result<(), String> {
        let changed = self
            .db
            .execute(
                "update keys set revoked_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
                 where id = ?1 and revoked_at is null",
                [id],
            )
            .map_err(database)?;
        match changed {
            0 => Err(format!("There is no key {id} in force.")),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_hash_is_kept_and_a_revoked_key_stops_working() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(folder.path()).unwrap();
        let render = store.create_key(Scope::Render, "billing").unwrap();
        let publish = store.create_key(Scope::Publish, "").unwrap();
        assert_ne!(render, publish);

        let (id, allowed) = store.check_key(&render).unwrap().unwrap();
        assert_eq!(allowed, Scope::Render);
        assert_eq!(
            store.check_key(&publish).unwrap().unwrap().1,
            Scope::Publish
        );
        assert!(store.check_key("ts_00000000_wrong").unwrap().is_none());

        let stored: String = store
            .db
            .query_row("select hash || name || id from keys limit 1", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(!stored.contains(&render[12..]));

        store.revoke_key(&id).unwrap();
        assert!(store.check_key(&render).unwrap().is_none());
        assert!(store.revoke_key(&id).is_err());
        assert!(store.keys().unwrap()[0].revoked_at.is_some());
    }
}
