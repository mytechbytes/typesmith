//! Settings: `config.toml`, with arguments taking the place of what it says.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use serde::Deserialize;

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
}

pub struct Config {
    /// Where published templates and the database are kept.
    pub data_dir: PathBuf,
    pub listen: SocketAddr,
    pub workers: usize,
    pub timeout_seconds: usize,
    pub max_request_bytes: usize,
    pub max_pdf_bytes: usize,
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

        let number = |name: &str, filed: Option<usize>, default: usize| {
            let value = match option(name) {
                Some(text) => text.parse().ok(),
                None => Some(filed.unwrap_or(default)),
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
        let processors = std::thread::available_parallelism().map_or(1, |n| n.get());
        Ok(Self {
            data_dir,
            listen,
            workers: number("--workers", file.workers, processors)?,
            timeout_seconds: number("--timeout-seconds", file.timeout_seconds, 30)?,
            max_request_bytes: number("--max-request-bytes", file.max_request_bytes, 5_000_000)?,
            max_pdf_bytes: number("--max-pdf-bytes", file.max_pdf_bytes, 50_000_000)?,
        })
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
    fn a_setting_it_does_not_know_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("server.toml");
        std::fs::write(&path, "wrokers = 3").unwrap();
        let path = path.to_str().unwrap();
        let refused = Config::load(|name| (name == "--config").then_some(path));
        assert!(refused.err().unwrap().contains("wrokers"));
    }
}
