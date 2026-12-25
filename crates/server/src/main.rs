//! TypeSmith Server: renders report templates on a machine without a screen.

mod config;
mod http;
mod pool;
mod render;
mod store;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Mutex;
use std::time::Duration;

use crate::config::Config;
use crate::pool::{Limits, Pool};
use crate::render::{Failure, Job};
use crate::store::Store;

const USAGE: &str = "\
Usage:
  typesmith-server serve [options]
  typesmith-server template publish <folder> --version <number> [--name <name>] [--draft]
  typesmith-server template list
  typesmith-server template history <name>
  typesmith-server template activate <name> <version>
  typesmith-server template rollback <name> [<version>]
  typesmith-server template tag <name> <version> <tag>
  typesmith-server render <template folder> [--data <file.json>] -o <file.pdf>

Settings come from config.toml here, or the file --config names. An option
takes the place of the same setting in the file.
  --data-dir <folder>         default typesmith-data
  --listen <address>          default 127.0.0.1:8080
  --workers <number>          default one for each processor
  --timeout-seconds <number>  default 30
  --max-request-bytes <n>     default 5000000
  --max-pdf-bytes <n>         default 50000000
";

/// The words after the command: plain ones, flags, and `--name value` pairs.
struct Arguments {
    plain: Vec<String>,
    flags: Vec<String>,
    named: Vec<(String, String)>,
}

impl Arguments {
    fn read(words: &[String], known: &[&str], flags: &[&str]) -> Result<Self, String> {
        let mut read = Self {
            plain: Vec::new(),
            flags: Vec::new(),
            named: Vec::new(),
        };
        let mut words = words.iter();
        while let Some(word) = words.next() {
            if !word.starts_with('-') {
                read.plain.push(word.clone());
            } else if flags.contains(&word.as_str()) {
                read.flags.push(word.clone());
            } else if known.contains(&word.as_str()) {
                let value = words.next().ok_or(format!("{word} needs a value."))?;
                read.named.push((word.clone(), value.clone()));
            } else {
                return Err(format!("Unknown option {word}."));
            }
        }
        Ok(read)
    }

    fn text(&self, name: &str) -> Option<&str> {
        let found = self.named.iter().rev().find(|(n, _)| n == name);
        found.map(|(_, value)| value.as_str())
    }

    fn config(&self) -> Result<Config, String> {
        Config::load(|name| self.text(name))
    }
}

fn pool(config: &Config, workers: usize) -> Result<Pool, String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let limits = Limits {
        workers,
        timeout: Duration::from_secs(config.timeout_seconds as u64),
        max_pdf_bytes: config.max_pdf_bytes,
    };
    Ok(Pool::new(program, limits))
}

/// Ctrl+C, or what `systemd` and Docker send to stop a service.
async fn stopped() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

async fn serve(words: &[String]) -> Result<(), String> {
    let arguments = Arguments::read(words, &config::OPTIONS, &[])?;
    if let Some(extra) = arguments.plain.first() {
        return Err(format!("Unexpected {extra}."));
    }
    let config = arguments.config()?;
    let server = http::Server {
        store: Mutex::new(Store::open(&config.data_dir)?),
        pool: pool(&config, config.workers)?,
    };
    let router = http::router(server, config.max_request_bytes);

    let listen = config.listen;
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .map_err(|e| format!("Cannot listen on {listen}: {e}"))?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    println!("listening on http://{address}");
    println!("templates are kept in {}", config.data_dir.display());
    if !address.ip().is_loopback() {
        println!(
            "warning: there are no API keys yet; anyone who can reach this address can render"
        );
    }
    axum::serve(listener, router)
        .with_graceful_shutdown(stopped())
        .await
        .map_err(|e| e.to_string())
}

/// The name a folder is published under when none is given.
fn folder_name(folder: &Path) -> Result<String, String> {
    let full = folder
        .canonicalize()
        .map_err(|e| format!("Cannot read {}: {e}", folder.display()))?;
    let name = full.file_name().and_then(|n| n.to_str());
    name.map(str::to_owned)
        .ok_or("Give --name for this folder.".into())
}

fn template(words: &[String]) -> Result<(), String> {
    let (action, rest) = words.split_first().ok_or(USAGE)?;
    let arguments = Arguments::read(
        rest,
        &["--config", "--data-dir", "--version", "--name"],
        &["--draft"],
    )?;
    let publishing = action == "publish";
    let only_publishing = !arguments.flags.is_empty()
        || arguments.text("--version").is_some()
        || arguments.text("--name").is_some();
    if only_publishing && !publishing {
        return Err("--version, --name and --draft belong to template publish.".into());
    }
    let mut store = Store::open(&arguments.config()?.data_dir)?;
    let plain: Vec<&str> = arguments.plain.iter().map(String::as_str).collect();
    match (action.as_str(), plain.as_slice()) {
        ("publish", [folder]) => {
            let folder = PathBuf::from(folder);
            let version = arguments.text("--version").ok_or("Give --version.")?;
            let name = match arguments.text("--name") {
                Some(name) => name.to_owned(),
                None => folder_name(&folder)?,
            };
            let draft = !arguments.flags.is_empty();
            store.publish(&folder, &name, version, draft)?;
            match draft {
                true => println!("Saved {name} {version} as a draft."),
                false => println!("Published {name} {version}. It is now active."),
            }
        }
        ("list", []) => {
            for t in store.list()? {
                let active = t.active.unwrap_or_else(|| "none".into());
                println!("{}  active={active}  versions={}", t.name, t.versions);
            }
        }
        ("history", [name]) => {
            for v in store.history(name)? {
                let mut line = format!("{}  {}", v.version, v.published_at);
                if v.active {
                    line.push_str("  active");
                }
                if v.draft {
                    line.push_str("  draft");
                }
                if !v.tags.is_empty() {
                    line.push_str(&format!("  tags={}", v.tags.join(",")));
                }
                println!("{line}");
            }
        }
        ("activate", [name, version]) => {
            store.activate(name, version)?;
            println!("{name} {version} is now active.");
        }
        ("rollback", [name, version @ ..]) if version.len() <= 1 => {
            let now = store.rollback(name, version.first().copied())?;
            println!("{name} {now} is now active.");
        }
        ("tag", [name, version, tag]) => {
            store.tag(name, version, tag)?;
            println!("Tagged {name} {version} as {tag}.");
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

/// What went wrong, with each problem on a line of its own.
fn explained(failure: Failure) -> String {
    let mut text = failure.message;
    for problem in failure.problems {
        text.push_str("\n  ");
        text.push_str(&problem);
    }
    text
}

async fn render_once(words: &[String]) -> Result<(), String> {
    let arguments = Arguments::read(
        words,
        &[
            "--data",
            "-o",
            "--config",
            "--timeout-seconds",
            "--max-pdf-bytes",
        ],
        &[],
    )?;
    let [folder] = arguments.plain.as_slice() else {
        return Err("Give one template folder.".into());
    };
    let output = arguments.text("-o").ok_or("Give -o <file.pdf>.")?;
    let data = match arguments.text("--data") {
        Some(file) => {
            std::fs::read_to_string(file).map_err(|e| format!("Cannot read {file}: {e}"))?
        }
        None => "{}".into(),
    };
    let job = Job {
        folder: PathBuf::from(folder),
        data,
    };
    let rendered = pool(&arguments.config()?, 1)?
        .render(&job)
        .await
        .map_err(explained)?;
    for warning in rendered.warnings {
        eprintln!("warning: {warning}");
    }
    std::fs::write(output, rendered.pdf).map_err(|e| format!("Cannot write {output}: {e}"))
}

fn run() -> Result<(), String> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let (command, rest) = match words.split_first() {
        Some((command, rest)) => (command.as_str(), rest),
        None => ("help", [].as_slice()),
    };
    match command {
        // Started by the server itself.
        "worker" => pool::work().map_err(|e| e.to_string()),
        "template" => template(rest),
        "serve" | "render" => {
            let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
            match command {
                "serve" => runtime.block_on(serve(rest)),
                _ => runtime.block_on(render_once(rest)),
            }
        }
        "--version" => {
            println!("typesmith-server {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            Ok(())
        }
        other => Err(format!("Unknown command {other}.\n\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
