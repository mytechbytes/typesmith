//! Settings: `config.toml`, with arguments taking the place of what it says.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::delivery::{Email, Webhooks};
use crate::jobs;
use crate::outputs::S3;
use crate::sign::Signing;

/// The file read when `--config` names none.
const DEFAULT_FILE: &str = "config.toml";

/// What a file may say. Anything it leaves out has a default.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    data_dir: Option<PathBuf>,
    listen: Option<SocketAddr>,
    workers: Option<usize>,
    timeout_seconds: Option<usize>,
    max_request_bytes: Option<usize>,
    max_pdf_bytes: Option<usize>,
    max_rows: Option<usize>,
    max_template_bytes: Option<usize>,
    job_workers: Option<usize>,
    job_attempts: Option<usize>,
    job_retry_seconds: Option<usize>,
    job_hours: Option<usize>,
    max_queued_jobs: Option<usize>,
    max_batch_records: Option<usize>,
    schedule_catch_up: Option<usize>,
    admin_page: Option<bool>,
    s3: Option<S3>,
    public_url: Option<String>,
    email: Option<Email>,
    webhooks: Option<Webhooks>,
    signing: Option<Signing>,
    #[serde(default)]
    connections: BTreeMap<String, Connection>,
}

/// A database that reports may read. Its password is kept out of the file.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    /// Such as `postgres://report_reader@localhost:5432/billing`.
    url: String,
    /// The environment variable that holds the password.
    password_env: Option<String>,
    /// Or the file that does.
    password_file: Option<PathBuf>,
}

impl Connection {
    pub fn settings(&self) -> Result<tokio_postgres::Config, String> {
        let mut settings: tokio_postgres::Config =
            self.url.parse().map_err(|_| "the url is not understood.")?;
        if settings.get_password().is_some() {
            return Err(
                "take the password out of the url; use password_env or password_file.".into(),
            );
        }
        let password = match (&self.password_env, &self.password_file) {
            (Some(_), Some(_)) => {
                return Err("give password_env or password_file, not both.".into());
            }
            (Some(name), None) => {
                Some(std::env::var(name).map_err(|_| format!("{name} is not set."))?)
            }
            (None, Some(file)) => Some(
                std::fs::read_to_string(file)
                    .map_err(|e| format!("cannot read {}: {e}", file.display()))?
                    .trim_end_matches(['\r', '\n'])
                    .to_owned(),
            ),
            (None, None) => None,
        };
        if let Some(password) = password {
            settings.password(password);
        }
        Ok(settings)
    }
}

pub struct Config {
    /// Where published templates and the database are kept.
    pub data_dir: PathBuf,
    pub listen: SocketAddr,
    pub workers: usize,
    pub timeout_seconds: usize,
    pub max_request_bytes: usize,
    pub max_pdf_bytes: usize,
    /// The most rows one query may return.
    pub max_rows: usize,
    /// The most a published template may hold, packed or not.
    pub max_template_bytes: usize,
    pub jobs: jobs::Settings,
    /// Whether `/admin` is served.
    pub admin_page: bool,
    /// Where job PDFs go, if not the data folder.
    pub s3: Option<S3>,
    /// Where the server is reached from outside, for download links.
    pub public_url: Option<String>,
    pub email: Option<Email>,
    pub webhooks: Option<Webhooks>,
    pub signing: Option<Signing>,
    pub connections: BTreeMap<String, Connection>,
    filed: Vec<&'static str>,
    overrides: BTreeMap<String, u64>,
}

/// The limits an admin may change over HTTP, with the least and most of each.
pub const EDITABLE: [(&str, u64, u64); 13] = [
    ("workers", 1, 512),
    ("timeout_seconds", 1, 3600),
    ("max_request_bytes", 1_000, 2_000_000_000),
    ("max_pdf_bytes", 1_000, 2_000_000_000),
    ("max_template_bytes", 1_000, 2_000_000_000),
    ("max_rows", 1, 10_000_000),
    ("job_workers", 1, 512),
    ("job_attempts", 1, 100),
    ("job_retry_seconds", 1, 3600),
    ("job_hours", 1, 87_600),
    ("max_queued_jobs", 1, 10_000_000),
    ("max_batch_records", 1, 1_000_000),
    ("schedule_catch_up", 1, 10_000),
];

/// Where an admin's changes are kept, in the data folder. The settings file is
/// left as it was written, and a service often cannot write to it anyway.
const OVERRIDES: &str = "settings.toml";

/// The option that sets the same thing as a setting.
pub fn option_of(name: &str) -> String {
    format!("--{}", name.replace('_', "-"))
}

fn overrides(data_dir: &Path) -> Result<BTreeMap<String, u64>, String> {
    let path = data_dir.join(OVERRIDES);
    let found: BTreeMap<String, u64> = match std::fs::read_to_string(&path) {
        Ok(text) => toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
    };
    for (name, value) in &found {
        allowed(name, *value).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(found)
}

fn allowed(name: &str, value: u64) -> Result<(), String> {
    let (_, least, most) = EDITABLE
        .iter()
        .find(|(known, _, _)| *known == name)
        .ok_or(format!("{name} cannot be changed here."))?;
    match (*least..=*most).contains(&value) {
        true => Ok(()),
        false => Err(format!("{name} is from {least} to {most}.")),
    }
}

/// Keeps an admin's changes. All are kept, or none. `None` removes one.
pub fn set_overrides(data_dir: &Path, changes: &[(String, Option<u64>)]) -> Result<(), String> {
    let mut kept = overrides(data_dir)?;
    for (name, value) in changes {
        match value {
            Some(value) => {
                allowed(name, *value)?;
                kept.insert(name.clone(), *value);
            }
            None if EDITABLE.iter().any(|(known, _, _)| known == name) => {
                kept.remove(name);
            }
            None => return Err(format!("{name} cannot be changed here.")),
        }
    }
    let text = toml::to_string(&kept).map_err(|e| e.to_string())?;
    let path = data_dir.join(OVERRIDES);
    let part = data_dir.join("settings.toml.part");
    std::fs::write(&part, text)
        .and_then(|()| std::fs::rename(&part, &path))
        .map_err(|e| format!("Cannot write {}: {e}", path.display()))
}

/// The options that set the same things as the file.
pub const OPTIONS: [&str; 7] = [
    "--config",
    "--data-dir",
    "--listen",
    "--workers",
    "--timeout-seconds",
    "--max-request-bytes",
    "--max-pdf-bytes",
];

impl Config {
    /// `option` gives the value an argument set, if it set one.
    pub fn load<'a>(option: impl Fn(&str) -> Option<&'a str>) -> Result<Self, String> {
        let named = option("--config").map(Path::new);
        let path = named.unwrap_or(Path::new(DEFAULT_FILE));
        let file: File = match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?,
            Err(e) if named.is_none() && e.kind() == std::io::ErrorKind::NotFound => {
                File::default()
            }
            Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
        };

        let number = |name: &str, filed: Option<usize>, default: usize, changed: Option<u64>| {
            let value = match option(name) {
                Some(text) => text.parse().ok(),
                None => Some(changed.map_or(filed.unwrap_or(default), |n| n as usize)),
            };
            value
                .filter(|n| *n > 0)
                .ok_or(format!("{name} must be a whole number above zero."))
        };
        let data_dir = match option("--data-dir") {
            Some(folder) => PathBuf::from(folder),
            // A folder in the file is found from where the file is.
            None => match file.data_dir {
                Some(folder) => path.parent().unwrap_or(Path::new("")).join(folder),
                None => PathBuf::from("typesmith-data"),
            },
        };
        let listen = match option("--listen") {
            Some(text) => text
                .parse()
                .map_err(|_| "--listen needs an address such as 127.0.0.1:8080.")?,
            None => file
                .listen
                .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], 8080))),
        };
        let overrides = overrides(&data_dir)?;
        let changed = |name: &str| overrides.get(name).copied();
        // Which of the settings the file itself gives.
        let filed = [
            ("workers", file.workers),
            ("timeout_seconds", file.timeout_seconds),
            ("max_request_bytes", file.max_request_bytes),
            ("max_pdf_bytes", file.max_pdf_bytes),
            ("max_template_bytes", file.max_template_bytes),
            ("max_rows", file.max_rows),
            ("job_workers", file.job_workers),
            ("job_attempts", file.job_attempts),
            ("job_retry_seconds", file.job_retry_seconds),
            ("job_hours", file.job_hours),
            ("max_queued_jobs", file.max_queued_jobs),
            ("max_batch_records", file.max_batch_records),
            ("schedule_catch_up", file.schedule_catch_up),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.map(|_| name))
        .collect();
        let processors = std::thread::available_parallelism().map_or(1, |n| n.get());
        let workers = number("--workers", file.workers, processors, changed("workers"))?;
        // Half, so that renders being waited for are not held up by the queue.
        let job_workers = number(
            "job_workers",
            file.job_workers,
            (workers / 2).max(1),
            changed("job_workers"),
        )?;
        let attempts = number(
            "job_attempts",
            file.job_attempts,
            3,
            changed("job_attempts"),
        )?;
        let jobs = jobs::Settings {
            workers: job_workers,
            attempts: u32::try_from(attempts).map_err(|_| "job_attempts is too large.")?,
            retry_seconds: number(
                "job_retry_seconds",
                file.job_retry_seconds,
                30,
                changed("job_retry_seconds"),
            )? as u64,
            keep_hours: number("job_hours", file.job_hours, 24, changed("job_hours"))? as u64,
            max_queued: number(
                "max_queued_jobs",
                file.max_queued_jobs,
                10_000,
                changed("max_queued_jobs"),
            )? as u64,
            max_batch_records: number(
                "max_batch_records",
                file.max_batch_records,
                10_000,
                changed("max_batch_records"),
            )? as u64,
            catch_up: number(
                "schedule_catch_up",
                file.schedule_catch_up,
                100,
                changed("schedule_catch_up"),
            )? as u64,
        };
        Ok(Self {
            data_dir,
            listen,
            workers,
            jobs,
            s3: file.s3,
            public_url: file.public_url,
            email: file.email,
            webhooks: file.webhooks,
            signing: file.signing,
            admin_page: file.admin_page.unwrap_or(true),
            timeout_seconds: number(
                "--timeout-seconds",
                file.timeout_seconds,
                30,
                changed("timeout_seconds"),
            )?,
            max_request_bytes: number(
                "--max-request-bytes",
                file.max_request_bytes,
                5_000_000,
                changed("max_request_bytes"),
            )?,
            max_pdf_bytes: number(
                "--max-pdf-bytes",
                file.max_pdf_bytes,
                50_000_000,
                changed("max_pdf_bytes"),
            )?,
            max_rows: number("max_rows", file.max_rows, 10_000, changed("max_rows"))?,
            max_template_bytes: number(
                "max_template_bytes",
                file.max_template_bytes,
                50_000_000,
                changed("max_template_bytes"),
            )?,
            connections: file.connections,
            filed,
            overrides,
        })
    }

    /// The limits in force, by name.
    pub fn limits(&self) -> BTreeMap<&'static str, u64> {
        let jobs = &self.jobs;
        BTreeMap::from([
            ("workers", self.workers as u64),
            ("timeout_seconds", self.timeout_seconds as u64),
            ("max_request_bytes", self.max_request_bytes as u64),
            ("max_pdf_bytes", self.max_pdf_bytes as u64),
            ("max_template_bytes", self.max_template_bytes as u64),
            ("max_rows", self.max_rows as u64),
            ("job_workers", jobs.workers as u64),
            ("job_attempts", u64::from(jobs.attempts)),
            ("job_retry_seconds", jobs.retry_seconds),
            ("job_hours", jobs.keep_hours),
            ("max_queued_jobs", jobs.max_queued),
            ("max_batch_records", jobs.max_batch_records),
            ("schedule_catch_up", jobs.catch_up),
        ])
    }

    /// Where a limit's value comes from.
    pub fn source<'a>(&self, name: &str, option: impl Fn(&str) -> Option<&'a str>) -> &'static str {
        if option(&option_of(name)).is_some() {
            "option"
        } else if self.overrides.contains_key(name) {
            "admin"
        } else if self.filed.contains(&name) {
            "file"
        } else {
            "default"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_take_the_place_of_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("server.toml");
        std::fs::write(
            &path,
            "data_dir = \"store\"\nworkers = 3\ntimeout_seconds = 9",
        )
        .unwrap();
        let path = path.to_str().unwrap();
        let config = Config::load(|name| match name {
            "--config" => Some(path),
            "--workers" => Some("5"),
            _ => None,
        })
        .unwrap();
        assert_eq!(config.data_dir, folder.path().join("store"));
        assert_eq!((config.workers, config.timeout_seconds), (5, 9));
    }

    #[test]
    fn a_password_comes_from_outside_the_url() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("password");
        std::fs::write(&file, "secret\n").unwrap();
        let connection = |url: &str| Connection {
            url: url.into(),
            password_env: None,
            password_file: Some(file.clone()),
        };
        let settings = connection("postgres://reader@localhost/billing").settings();
        assert_eq!(settings.unwrap().get_password(), Some(&b"secret"[..]));
        let written = connection("postgres://reader:secret@localhost/billing").settings();
        assert!(written.unwrap_err().contains("take the password out"));
    }

    #[test]
    fn a_setting_it_does_not_know_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("server.toml");
        std::fs::write(&path, "wrokers = 3").unwrap();
        let path = path.to_str().unwrap();
        let refused = Config::load(|name| (name == "--config").then_some(path));
        assert!(refused.err().unwrap().contains("wrokers"));
    }
}
