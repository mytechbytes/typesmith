//! API keys. A key is shown once, when it is made; only its SHA-256 is kept.
//! A key is 32 random bytes, so it cannot be guessed from the hash.

use rusqlite::OptionalExtension;
use sha2::{Digest, Sha256};

use crate::store::{Store, database};

/// What a key may do: any of reading, writing, approving and administering.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Permissions(u8);

impl Permissions {
    /// Seeing the reports, rendering them and running jobs.
    pub const READ: Self = Self(1);
    /// Publishing.
    pub const WRITE: Self = Self(2);
    /// Accepting and rejecting versions, and choosing the one in use.
    pub const APPROVE: Self = Self(4);
    /// Managing the server.
    pub const ADMIN: Self = Self(8);
    /// What an admin key has.
    pub const ALL: Self = Self(15);

    const NAMES: [(&str, Self); 4] = [
        ("read", Self::READ),
        ("write", Self::WRITE),
        ("approve", Self::APPROVE),
        ("admin", Self::ADMIN),
    ];

    pub const fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether any of `wanted` is among these.
    pub fn any(self, wanted: Self) -> bool {
        self.0 & wanted.0 != 0
    }

    pub fn names(self) -> Vec<&'static str> {
        let held = Self::NAMES.into_iter().filter(|(_, p)| self.any(*p));
        held.map(|(name, _)| name).collect()
    }

    /// `None` if one of the names is not a permission.
    pub fn named<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        names.into_iter().try_fold(Self(0), |held, name| {
            let found = Self::NAMES.iter().find(|(known, _)| *known == name)?;
            Some(held.and(found.1))
        })
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

pub struct Key {
    pub id: String,
    pub permissions: Permissions,
    pub name: String,
    pub created_at: String,
    pub revoked_at: Option<String>,
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn hash(key: &str) -> String {
    hex(&Sha256::digest(key.as_bytes()))
}

fn stored(names: &str) -> Permissions {
    // What is not understood gives nothing.
    Permissions::named(names.split(',')).unwrap_or(Permissions(0))
}

impl Store {
    /// Makes a key and returns it. It cannot be read again.
    pub fn create_key(&mut self, allowed: Permissions, name: &str) -> Result<String, String> {
        let mut random = [0; 36];
        getrandom::fill(&mut random).map_err(|e| format!("No random numbers: {e}"))?;
        let id = hex(&random[..4]);
        let key = format!("ts_{id}_{}", hex(&random[4..]));
        let allowed = allowed.names().join(",");
        self.db
            .execute(
                "insert into keys (id, hash, permissions, name) values (?1, ?2, ?3, ?4)",
                [&id, &hash(&key), &allowed, name],
            )
            .map_err(database)?;
        Ok(key)
    }

    /// The id and permissions of a key that is in force.
    pub fn check_key(&self, key: &str) -> Result<Option<(String, Permissions)>, String> {
        self.db
            .query_row(
                "select id, permissions from keys where hash = ?1 and revoked_at is null",
                [hash(key)],
                |row| Ok((row.get(0)?, stored(&row.get::<_, String>(1)?))),
            )
            .optional()
            .map_err(database)
    }

    pub fn keys(&self) -> Result<Vec<Key>, String> {
        self.db
            .prepare(
                "select id, permissions, name, created_at, revoked_at from keys order by rowid",
            )
            .and_then(|mut query| {
                query
                    .query_map([], |row| {
                        Ok(Key {
                            id: row.get(0)?,
                            permissions: stored(&row.get::<_, String>(1)?),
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
        let writer = Permissions::READ.and(Permissions::WRITE);
        let render = store.create_key(Permissions::READ, "billing").unwrap();
        let publish = store.create_key(writer, "").unwrap();
        assert_ne!(render, publish);

        let (id, allowed) = store.check_key(&render).unwrap().unwrap();
        assert_eq!(allowed, Permissions::READ);
        assert_eq!(store.check_key(&publish).unwrap().unwrap().1, writer);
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
