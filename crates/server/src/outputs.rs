//! Where the PDFs of finished jobs are kept: a folder, or an S3-compatible
//! bucket when the settings have `[s3]`.

use std::io::Write;
use std::path::PathBuf;

use object_store::aws::{AmazonS3, AmazonS3Builder};
use object_store::path::Path as Key;
use object_store::{ObjectStoreExt, PutPayload};
use serde::Deserialize;

/// The bucket. Its keys come from `AWS_ACCESS_KEY_ID` and
/// `AWS_SECRET_ACCESS_KEY`, or the machine's own role.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct S3 {
    bucket: String,
    #[serde(default = "region")]
    region: String,
    /// For a service other than Amazon's.
    endpoint: Option<String>,
    #[serde(default = "prefix")]
    prefix: String,
}

fn region() -> String {
    "us-east-1".into()
}

fn prefix() -> String {
    "jobs".into()
}

pub enum Outputs {
    Folder(PathBuf),
    Bucket { store: AmazonS3, prefix: String },
}

/// A job's PDF goes by its id; a batch's output says what it is.
fn name(id: &str) -> String {
    match id.contains('.') {
        true => id.to_owned(),
        false => format!("{id}.pdf"),
    }
}

impl Outputs {
    pub fn folder(folder: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&folder)
            .map_err(|e| format!("Cannot make {}: {e}", folder.display()))?;
        Ok(Self::Folder(folder))
    }

    /// Asks the bucket for something, so that wrong settings show at the start.
    pub async fn bucket(settings: &S3) -> Result<Self, String> {
        let mut builder = AmazonS3Builder::from_env()
            .with_bucket_name(&settings.bucket)
            .with_region(&settings.region);
        if let Some(endpoint) = &settings.endpoint {
            builder = builder
                .with_endpoint(endpoint)
                .with_allow_http(endpoint.starts_with("http://"));
        }
        let store = builder.build().map_err(|e| format!("[s3]: {e}"))?;
        let outputs = Self::Bucket {
            store,
            prefix: settings.prefix.clone(),
        };
        outputs.put("probe", b"probe".to_vec()).await?;
        outputs.delete("probe").await?;
        Ok(outputs)
    }

    fn key(prefix: &str, id: &str) -> Key {
        match prefix.trim_matches('/') {
            "" => Key::from(name(id)),
            prefix => Key::from(format!("{prefix}/{}", name(id))),
        }
    }

    /// Keeps a PDF, in full or not at all.
    pub async fn put(&self, id: &str, pdf: Vec<u8>) -> Result<(), String> {
        match self {
            Self::Folder(folder) => {
                let path = folder.join(name(id));
                let part = folder.join(format!("{}.part", name(id)));
                let written = std::fs::File::create(&part).and_then(|mut file| {
                    file.write_all(&pdf)?;
                    file.sync_all()?;
                    std::fs::rename(&part, &path)
                });
                written.map_err(|e| format!("Cannot write {}: {e}", path.display()))
            }
            Self::Bucket { store, prefix } => store
                .put(&Self::key(prefix, id), PutPayload::from(pdf))
                .await
                .map(drop)
                .map_err(|e| format!("The bucket refused a PDF: {e}")),
        }
    }

    pub async fn get(&self, id: &str) -> Result<Vec<u8>, String> {
        match self {
            Self::Folder(folder) => std::fs::read(folder.join(name(id))).map_err(|e| e.to_string()),
            Self::Bucket { store, prefix } => {
                let found = store.get(&Self::key(prefix, id)).await;
                let bytes = match found {
                    Ok(found) => found.bytes().await,
                    Err(error) => Err(error),
                };
                bytes.map(|b| b.to_vec()).map_err(|e| e.to_string())
            }
        }
    }

    /// Removes a PDF. One that is not there is not an error.
    pub async fn delete(&self, id: &str) -> Result<(), String> {
        match self {
            Self::Folder(folder) => match std::fs::remove_file(folder.join(name(id))) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            },
            Self::Bucket { store, prefix } => match store.delete(&Self::key(prefix, id)).await {
                Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
                Err(error) => Err(format!("The bucket kept a PDF: {error}")),
            },
        }
    }
}
