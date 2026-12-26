//! Passwords and restrictions on finished PDFs, and the key that keeps the
//! passwords of work not yet done.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::{Document, EncryptionState, EncryptionVersion, Permissions};
use serde::{Deserialize, Serialize};

use crate::render::{Failure, Kind};

/// The file in the data folder that holds the key.
pub const KEY_FILE: &str = "secret.key";

/// What a request says about protecting its PDFs.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Protect {
    /// Needed to open the PDF.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// Lifts the restrictions. One nobody knows is made if none is given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_password: Option<String>,
    #[serde(default = "yes")]
    pub print: bool,
    #[serde(default = "yes")]
    pub copy: bool,
}

fn yes() -> bool {
    true
}

impl Default for Protect {
    fn default() -> Self {
        Self {
            password: None,
            owner_password: None,
            print: true,
            copy: true,
        }
    }
}

/// `pdf` protected, off the thread that takes requests.
pub async fn applied(protect: Protect, pdf: Vec<u8>) -> Result<Vec<u8>, Failure> {
    let internal = |e: String| Failure::new(Kind::Internal, e);
    let work = tokio::task::spawn_blocking(move || protect.apply(&pdf));
    work.await
        .map_err(|e| internal(e.to_string()))?
        .map_err(internal)
}

/// What a record with no password is kept as: it is never rendered without.
pub const MISSING: &str = "missing";

/// A password a reader can type: AES-256 takes 127 bytes at most.
pub fn usable(password: &str) -> bool {
    !password.is_empty() && password.len() <= 127 && !password.chars().any(char::is_control)
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|e| format!("No random numbers: {e}"))?;
    Ok(bytes)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

impl Protect {
    /// A request that restricts nothing, or has a password that cannot be
    /// typed, is refused. `passwords` says whether each record brings its own.
    pub fn check(&self, passwords: bool) -> Result<(), String> {
        for password in [&self.password, &self.owner_password].into_iter().flatten() {
            if !usable(password) {
                return Err("A password is one line of 1 to 127 bytes.".into());
            }
        }
        if self.password.is_none() && self.print && self.copy && !passwords {
            return Err("protect needs a password, or print or copy set to false.".into());
        }
        Ok(())
    }

    pub fn apply(&self, pdf: &[u8]) -> Result<Vec<u8>, String> {
        let failed = |e: lopdf::Error| format!("The PDF cannot be protected: {e}");
        let mut document = Document::load_mem(pdf).map_err(failed)?;
        let mut permissions = Permissions::all();
        if !self.print {
            permissions -= Permissions::PRINTABLE | Permissions::PRINTABLE_IN_HIGH_QUALITY;
        }
        if !self.copy {
            permissions -= Permissions::COPYABLE;
        }
        let owner = match &self.owner_password {
            Some(owner) => owner.clone(),
            None => hex(&random::<32>()?),
        };
        let filter: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
        let key = random::<32>()?;
        let state = EncryptionState::try_from(EncryptionVersion::V5 {
            encrypt_metadata: true,
            crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), filter)]),
            file_encryption_key: &key,
            stream_filter: b"StdCF".to_vec(),
            string_filter: b"StdCF".to_vec(),
            owner_password: &owner,
            user_password: self.password.as_deref().unwrap_or_default(),
            permissions,
        })
        .map_err(failed)?;
        document.encrypt(&state).map_err(failed)?;
        let mut out = Vec::new();
        document
            .save_to(&mut out)
            .map_err(|e| format!("The PDF cannot be written: {e}"))?;
        Ok(out)
    }
}

/// Keeps text so that the database and its copies alone do not show it.
pub struct Vault(LessSafeKey);

impl Vault {
    /// Reads the data folder's key, making it the first time.
    pub fn open(data: &Path) -> Result<Self, String> {
        let path = data.join(KEY_FILE);
        let failed = |e: std::io::Error| format!("{}: {e}", path.display());
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        match options.open(&path) {
            Ok(mut file) => {
                file.write_all(&random::<32>()?)
                    .and_then(|()| file.sync_all())
                    .map_err(failed)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(failed(e)),
        }
        let bytes = std::fs::read(&path).map_err(failed)?;
        let key = UnboundKey::new(&AES_256_GCM, &bytes)
            .map_err(|_| format!("{} is not a key.", path.display()))?;
        Ok(Self(LessSafeKey::new(key)))
    }

    pub fn seal(&self, text: &str) -> Result<String, String> {
        let nonce = random::<12>()?;
        let mut data = text.as_bytes().to_vec();
        self.0
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut data)
            .map_err(|_| "A password cannot be kept.")?;
        Ok(format!("enc:{}{}", hex(&nonce), hex(&data)))
    }

    pub fn open_sealed(&self, sealed: &str) -> Result<String, String> {
        let wrong = || "A kept password cannot be read: is secret.key the one it was kept with?";
        let bytes = sealed.strip_prefix("enc:").and_then(unhex);
        let bytes = bytes.filter(|b| b.len() > 12).ok_or_else(wrong)?;
        let (nonce, data) = bytes.split_at(12);
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| wrong())?;
        let mut data = data.to_vec();
        let text = self
            .0
            .open_in_place(nonce, Aad::empty(), &mut data)
            .map_err(|_| wrong())?;
        String::from_utf8(text.to_vec()).map_err(|_| wrong().into())
    }

    pub fn keep(&self, protect: &Protect) -> Result<String, String> {
        self.seal(&serde_json::to_string(protect).map_err(|e| e.to_string())?)
    }

    pub fn kept(&self, sealed: &str) -> Result<Protect, String> {
        serde_json::from_str(&self.open_sealed(sealed)?).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::LoadOptions;

    #[test]
    fn what_is_kept_comes_back_only_with_its_key() {
        let folder = tempfile::tempdir().unwrap();
        let vault = Vault::open(folder.path()).unwrap();
        let sealed = vault.seal("s3cret").unwrap();
        assert!(!sealed.contains("s3cret"));
        let again = Vault::open(folder.path()).unwrap();
        assert_eq!(again.open_sealed(&sealed).unwrap(), "s3cret");
        let other = tempfile::tempdir().unwrap();
        let other = Vault::open(other.path()).unwrap();
        assert!(other.open_sealed(&sealed).is_err());
    }

    #[test]
    fn a_protected_pdf_needs_its_password() {
        let pdf = typesmith_engine::Renderer::new()
            .pdf("= A secret")
            .ok()
            .unwrap();
        let protect = Protect {
            password: Some("open".into()),
            print: false,
            copy: true,
            owner_password: None,
        };
        let out = protect.apply(&pdf).unwrap();
        assert!(Document::load_mem(&out).unwrap().is_encrypted());
        let with =
            |password| Document::load_mem_with_options(&out, LoadOptions::with_password(password));
        assert!(with("wrong").is_err());
        let opened = with("open").unwrap();
        assert_eq!(opened.get_pages().len(), 1);
    }
}
