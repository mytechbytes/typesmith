//! Email, webhooks and signing as an admin set them up over HTTP. What is
//! kept here takes the place of the same section of `config.toml`, from the
//! next start. Passwords, secrets and the signing key are sealed with the data
//! folder's key, and never sent back.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::config::Config;
use crate::delivery::{Delivery, Email, Webhooks};
use crate::protect::Vault;
use crate::sign::Signer;

/// In the data folder.
pub const FILE: &str = "delivery.json";

pub const EMAIL: &str = "email";
pub const WEBHOOKS: &str = "webhooks";
pub const SIGNING: &str = "signing";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Section {
    settings: Map<String, Value>,
    /// Sealed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    secret: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Stored(BTreeMap<String, Section>);

/// What may be set for a section, and what its secret is called. Nothing here
/// names a file or a variable of the server's.
fn fields(section: &str) -> Result<(&'static [&'static str], &'static str), String> {
    match section {
        EMAIL => Ok((
            &[
                "host",
                "port",
                "security",
                "username",
                "from",
                "domains",
                "attach_bytes",
            ],
            "password",
        )),
        WEBHOOKS => Ok((&["hosts"], "secret")),
        SIGNING => Ok((&["certificate", "reason"], "key")),
        _ => Err(format!("There is nothing called {section} to set up.")),
    }
}

pub fn read(data: &Path) -> Result<Stored, String> {
    let path = data.join(FILE);
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Stored::default()),
        Err(e) => Err(format!("Cannot read {}: {e}", path.display())),
    }
}

fn write(data: &Path, stored: &Stored) -> Result<(), String> {
    let path = data.join(FILE);
    let part = data.join("delivery.json.part");
    let bytes = serde_json::to_vec_pretty(stored).map_err(|e| e.to_string())?;
    std::fs::write(&part, bytes)
        .and_then(|()| std::fs::rename(&part, &path))
        .map_err(|e| format!("Cannot write {}: {e}", path.display()))
}

fn text<'a>(settings: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    settings.get(name).and_then(Value::as_str)
}

fn email(section: &Section, vault: &Vault) -> Result<Email, String> {
    let mut email: Email = serde_json::from_value(Value::Object(section.settings.clone()))
        .map_err(|e| format!("Email: {e}"))?;
    email.password = opened(section, vault)?;
    Ok(email)
}

fn webhooks(section: &Section, vault: &Vault) -> Result<Webhooks, String> {
    let mut hooks: Webhooks = serde_json::from_value(Value::Object(section.settings.clone()))
        .map_err(|e| format!("Webhooks: {e}"))?;
    hooks.secret = opened(section, vault)?;
    Ok(hooks)
}

fn signer(section: &Section, vault: &Vault) -> Result<Signer, String> {
    let certificate = text(&section.settings, "certificate").ok_or("Give a certificate.")?;
    let key = opened(section, vault)?.ok_or("Give the certificate's private key.")?;
    let reason = text(&section.settings, "reason").map(str::to_owned);
    Signer::from_pem(certificate.as_bytes(), key.as_bytes(), reason)
}

fn opened(section: &Section, vault: &Vault) -> Result<Option<String>, String> {
    let sealed = section.secret.as_deref();
    sealed.map(|s| vault.open_sealed(s)).transpose()
}

/// What the server starts with.
pub struct Applied {
    pub delivery: Delivery,
    pub signer: Option<Signer>,
    /// Why a section set up in the page is not in use.
    pub problems: BTreeMap<&'static str, String>,
    pub stored: Stored,
}

/// The settings file's sections, with those kept here in their place. A fault
/// in the file stops the server; one in what was kept here only turns that
/// section off, so that it can be put right in the page.
pub fn applied(config: &Config, vault: &Vault) -> Result<Applied, String> {
    let stored = read(&config.data_dir)?;
    let public_url = config.public_url.as_deref();
    let mut problems = BTreeMap::new();

    let mail = match stored.0.get(EMAIL) {
        Some(section) => email(section, vault)
            .and_then(|e| Delivery::new(public_url, Some(&e), None).map(|_| Some(e)))
            .unwrap_or_else(|why| {
                problems.insert(EMAIL, why);
                None
            }),
        None => config.email.clone(),
    };
    let hooks = match stored.0.get(WEBHOOKS) {
        Some(section) => webhooks(section, vault)
            .and_then(|w| Delivery::new(public_url, None, Some(&w)).map(|_| Some(w)))
            .unwrap_or_else(|why| {
                problems.insert(WEBHOOKS, why);
                None
            }),
        None => config.webhooks.clone(),
    };
    let signer = match stored.0.get(SIGNING) {
        Some(section) => signer(section, vault).map(Some).unwrap_or_else(|why| {
            problems.insert(SIGNING, why);
            None
        }),
        None => config.signing.as_ref().map(Signer::open).transpose()?,
    };
    Ok(Applied {
        delivery: Delivery::new(public_url, mail.as_ref(), hooks.as_ref())?,
        signer,
        problems,
        stored,
    })
}

/// Checks and keeps one section. A secret that is not given stays as it was.
pub fn save(
    data: &Path,
    vault: &Vault,
    name: &str,
    mut given: Map<String, Value>,
) -> Result<(), String> {
    let (known, secret_name) = fields(name)?;
    let secret = match given.remove(secret_name) {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s).filter(|s| !s.is_empty()),
        Some(_) => return Err(format!("{secret_name} must be text.")),
    };
    given.retain(|_, v| !v.is_null() && v.as_str() != Some(""));
    if let Some(unknown) = given.keys().find(|k| !known.contains(&k.as_str())) {
        return Err(format!("{unknown} cannot be set here."));
    }
    let mut stored = read(data)?;
    let before = stored.0.get(name);
    let secret = match secret {
        Some(secret) => Some(vault.seal(&secret)?),
        // A kept password is not sent anywhere it was not given for.
        None if name == EMAIL => {
            let moved = |old: &Section| {
                ["host", "port", "security", "username"]
                    .iter()
                    .any(|k| old.settings.get(*k) != given.get(*k))
            };
            match before.filter(|_| given.contains_key("username")) {
                Some(old) if old.secret.is_some() && moved(old) => {
                    return Err("Give the password again: where it is sent has changed.".into());
                }
                Some(old) => old.secret.clone(),
                None => None,
            }
        }
        None => before.and_then(|old| old.secret.clone()),
    };
    let section = Section {
        settings: given,
        secret,
    };
    match name {
        EMAIL => drop(Delivery::new(None, Some(&email(&section, vault)?), None)?),
        WEBHOOKS => drop(Delivery::new(
            None,
            None,
            Some(&webhooks(&section, vault)?),
        )?),
        _ => drop(signer(&section, vault)?),
    }
    stored.0.insert(name.to_owned(), section);
    write(data, &stored)
}

/// Goes back to what the settings file says.
pub fn remove(data: &Path, name: &str) -> Result<(), String> {
    fields(name)?;
    let mut stored = read(data)?;
    stored.0.remove(name);
    write(data, &stored)
}

/// What each section is set up by, and what was kept here, without secrets.
pub fn shown(config: &Config) -> Result<Value, String> {
    let stored = read(&config.data_dir)?;
    let filed = [
        (EMAIL, config.email.is_some()),
        (WEBHOOKS, config.webhooks.is_some()),
        (SIGNING, config.signing.is_some()),
    ];
    let sections = filed.map(|(name, filed)| {
        let entry = match stored.0.get(name) {
            Some(section) => json!({
                "source": "page",
                "settings": section.settings,
                "has_secret": section.secret.is_some(),
            }),
            None => json!({ "source": filed.then_some("file") }),
        };
        (name.to_owned(), entry)
    });
    Ok(Value::Object(sections.into_iter().collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[tokio::test]
    async fn a_password_is_kept_sealed_and_not_moved_to_another_server() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path();
        let vault = Vault::open(data).unwrap();
        let mut mail = json!({
            "host": "mail.test", "from": "a@b.test", "username": "sender",
            "password": "hunter2hunter2",
        });
        save(data, &vault, EMAIL, given(mail.clone())).unwrap();
        let file = std::fs::read_to_string(data.join(FILE)).unwrap();
        assert!(!file.contains("hunter2"), "{file}");

        mail.as_object_mut().unwrap().remove("password");
        mail["from"] = "c@b.test".into();
        save(data, &vault, EMAIL, given(mail.clone())).unwrap();
        mail["host"] = "elsewhere.test".into();
        let refused = save(data, &vault, EMAIL, given(mail)).unwrap_err();
        assert!(refused.contains("password again"), "{refused}");

        // Nothing of the server's own may be named.
        let named = json!({ "host": "mail.test", "from": "a@b.test", "password_file": "/etc/x" });
        assert!(save(data, &vault, EMAIL, given(named)).is_err());
        let short = json!({ "hosts": ["a.test"], "secret": "short" });
        assert!(save(data, &vault, WEBHOOKS, given(short)).is_err());
        assert!(save(data, &vault, "other", Map::new()).is_err());

        remove(data, EMAIL).unwrap();
        assert_eq!(read(data).unwrap(), Stored::default());
    }
}
