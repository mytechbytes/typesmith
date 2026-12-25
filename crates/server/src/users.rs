//! Users, who sign in with a password, and their sessions. A password is kept as
//! an Argon2id hash. A session's token is random, and only its SHA-256 is kept.

use argon2::{Argon2, PasswordHasher, PasswordVerifier};
use rusqlite::{OptionalExtension, TransactionBehavior, params};

use crate::keys::{Permissions, hash, hex};
use crate::store::{Store, database};

pub const SESSION_HOURS: u32 = 12;
const SHORTEST: usize = 8;
/// Longer ones are refused, so that hashing cannot be made to take long.
const LONGEST: usize = 1000;
/// What a session's token starts with, so that it is not mistaken for a key.
pub const TOKEN: &str = "ss_";

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Viewer,
    Publisher,
    Approver,
    Admin,
}

impl Role {
    const ALL: [Self; 4] = [Self::Viewer, Self::Publisher, Self::Approver, Self::Admin];

    pub fn name(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Publisher => "publisher",
            Self::Approver => "approver",
            Self::Admin => "admin",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|role| role.name() == name)
    }

    pub fn permissions(self) -> Permissions {
        match self {
            Self::Viewer => Permissions::READ,
            Self::Publisher => Permissions::READ.and(Permissions::WRITE),
            Self::Approver => Permissions::READ.and(Permissions::APPROVE),
            Self::Admin => Permissions::ALL,
        }
    }
}

#[derive(serde::Serialize)]
pub struct User {
    pub name: String,
    pub role: Role,
    pub disabled: bool,
    pub created_at: String,
}

/// Whether `name` can be a username.
pub fn is_username(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-@".contains(&b))
}

/// The hash to keep for a new password. Takes a noticeable time.
pub fn hash_password(password: &str) -> Result<String, String> {
    if password.chars().count() < SHORTEST || password.len() > LONGEST {
        return Err(format!(
            "A password has at least {SHORTEST} characters, and no more than {LONGEST}."
        ));
    }
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|hashed| hashed.to_string())
        .map_err(|e| format!("The password could not be hashed: {e}"))
}

/// Takes a noticeable time.
pub fn password_matches(password: &str, hashed: &str) -> bool {
    password.len() <= LONGEST
        && Argon2::default()
            .verify_password(password.as_bytes(), hashed)
            .is_ok()
}

fn role_of(name: String) -> Role {
    // What is not understood gives the least.
    Role::named(&name).unwrap_or(Role::Viewer)
}

impl Store {
    pub fn create_user(&mut self, name: &str, hashed: &str, role: Role) -> Result<(), String> {
        if !is_username(name) {
            return Err(
                "A username is up to 64 small letters, digits, dots, dashes, underscores or @."
                    .into(),
            );
        }
        let added = self
            .db
            .execute(
                "insert or ignore into users (name, password, role) values (?1, ?2, ?3)",
                [name, hashed, role.name()],
            )
            .map_err(database)?;
        match added {
            0 => Err(format!("There is already a user {name}.")),
            _ => Ok(()),
        }
    }

    pub fn users(&self) -> Result<Vec<User>, String> {
        self.db
            .prepare("select name, role, disabled, created_at from users order by name")
            .and_then(|mut query| {
                query
                    .query_map([], |row| {
                        Ok(User {
                            name: row.get(0)?,
                            role: role_of(row.get(1)?),
                            disabled: row.get(2)?,
                            created_at: row.get(3)?,
                        })
                    })?
                    .collect()
            })
            .map_err(database)
    }

    pub fn user(&self, name: &str) -> Result<Option<User>, String> {
        Ok(self.users()?.into_iter().find(|user| user.name == name))
    }

    /// The hash of the password of a user who may sign in.
    pub fn password_of(&self, name: &str) -> Result<Option<String>, String> {
        self.db
            .query_row(
                "select password from users where name = ?1 and not disabled",
                [name],
                |row| row.get(0),
            )
            .optional()
            .map_err(database)
    }

    fn changed(changed: usize, name: &str) -> Result<(), String> {
        match changed {
            0 => Err(format!("There is no user {name}.")),
            _ => Ok(()),
        }
    }

    /// Ends the user's sessions, all but the one whose token is `keep`.
    pub fn set_password(
        &mut self,
        name: &str,
        hashed: &str,
        keep: Option<&str>,
    ) -> Result<(), String> {
        let change = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(database)?;
        let changed = change
            .execute(
                "update users set password = ?2 where name = ?1",
                [name, hashed],
            )
            .map_err(database)?;
        change
            .execute(
                "delete from sessions where user = ?1 and hash != ?2",
                params![name, keep.map_or_else(String::new, hash)],
            )
            .map_err(database)?;
        change.commit().map_err(database)?;
        Self::changed(changed, name)
    }

    /// Takes effect on the user's next request.
    pub fn set_role(&mut self, name: &str, role: Role) -> Result<(), String> {
        let changed = self
            .db
            .execute(
                "update users set role = ?2 where name = ?1",
                [name, role.name()],
            )
            .map_err(database)?;
        Self::changed(changed, name)
    }

    /// Disabling ends the user's sessions.
    pub fn set_disabled(&mut self, name: &str, disabled: bool) -> Result<(), String> {
        let changed = self
            .db
            .execute(
                "update users set disabled = ?2 where name = ?1",
                params![name, disabled],
            )
            .map_err(database)?;
        if disabled {
            self.db
                .execute("delete from sessions where user = ?1", [name])
                .map_err(database)?;
        }
        Self::changed(changed, name)
    }

    /// The token of a new session, and when it ends. `checked` is the hash the
    /// password was checked against: there is none if the user has since been
    /// disabled or given another password.
    pub fn start_session(
        &mut self,
        name: &str,
        checked: &str,
    ) -> Result<Option<(String, String)>, String> {
        let mut random = [0; 32];
        getrandom::fill(&mut random).map_err(|e| format!("No random numbers: {e}"))?;
        let token = format!("{TOKEN}{}", hex(&random));
        self.db
            .execute(
                "delete from sessions where expires_at <= strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
                [],
            )
            .map_err(database)?;
        let ends: Option<String> = self
            .db
            .query_row(
                "insert into sessions (hash, user, expires_at)
                 select ?1, name, strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?4) from users
                 where name = ?2 and password = ?3 and not disabled
                 returning expires_at",
                params![
                    hash(&token),
                    name,
                    checked,
                    format!("+{SESSION_HOURS} hours")
                ],
                |row| row.get(0),
            )
            .optional()
            .map_err(database)?;
        Ok(ends.map(|ends| (token, ends)))
    }

    /// Who a session in force belongs to.
    pub fn check_session(&self, token: &str) -> Result<Option<(String, Role)>, String> {
        self.db
            .query_row(
                "select u.name, u.role from sessions s join users u on u.name = s.user
                 where s.hash = ?1 and not u.disabled
                   and s.expires_at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
                [hash(token)],
                |row| Ok((row.get(0)?, role_of(row.get(1)?))),
            )
            .optional()
            .map_err(database)
    }

    pub fn end_session(&mut self, token: &str) -> Result<(), String> {
        self.db
            .execute("delete from sessions where hash = ?1", [hash(token)])
            .map(|_| ())
            .map_err(database)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_ends_with_the_password_the_user_or_its_time() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(folder.path()).unwrap();
        let hashed = hash_password("correct horse").unwrap();
        assert!(hashed.starts_with("$argon2id$"), "{hashed}");
        assert!(password_matches("correct horse", &hashed));
        assert!(!password_matches("wrong horse", &hashed));
        assert!(hash_password("short").is_err());

        store.create_user("asha", &hashed, Role::Approver).unwrap();
        assert!(store.create_user("asha", &hashed, Role::Viewer).is_err());
        assert!(store.create_user("A B", &hashed, Role::Viewer).is_err());
        let start = |store: &mut Store| store.start_session("asha", &hashed).unwrap().unwrap().0;

        let first = start(&mut store);
        let second = start(&mut store);
        let (name, role) = store.check_session(&first).unwrap().unwrap();
        assert_eq!((name.as_str(), role), ("asha", Role::Approver));
        store.end_session(&first).unwrap();
        assert!(store.check_session(&first).unwrap().is_none());

        let third = start(&mut store);
        let new = hash_password("battery staple").unwrap();
        store.set_password("asha", &new, Some(&third)).unwrap();
        assert!(store.check_session(&second).unwrap().is_none());
        assert!(store.check_session(&third).unwrap().is_some());
        // Checked against the old password, so no session.
        assert!(store.start_session("asha", &hashed).unwrap().is_none());

        store
            .db
            .execute(
                "update sessions set expires_at = '2000-01-01T00:00:00Z'",
                [],
            )
            .unwrap();
        assert!(store.check_session(&third).unwrap().is_none());

        let fourth = store.start_session("asha", &new).unwrap().unwrap().0;
        store.set_disabled("asha", true).unwrap();
        assert!(store.check_session(&fourth).unwrap().is_none());
        assert!(store.password_of("asha").unwrap().is_none());
    }
}
