//! TypeSmith Server: renders report templates on a machine without a screen.

mod http;
mod pool;
mod render;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use crate::pool::{Limits, Pool};
use crate::render::{Failure, Job};

const USAGE: &str = "\
Usage:
  typesmith-server serve --templates <folder> [options]
  typesmith-server render <template folder> [--data <file.json>] -o <file.pdf>

Options for serve:
  --listen <address>          default 127.0.0.1:8080
  --workers <number>          default one for each processor
  --timeout-seconds <number>  default 30
  --max-request-bytes <n>     default 5000000
  --max-pdf-bytes <n>         default 50000000
";

/// The words after the command: plain ones, and `--name value` pairs.
struct Arguments {
    plain: Vec<String>,
    named: Vec<(String, String)>,
}

impl Arguments {
    fn read(words: &[String], known: &[&str]) -> Result<Self, String> {
        let mut plain = Vec::new();
        let mut named = Vec::new();
        let mut words = words.iter();
        while let Some(word) = words.next() {
            if !word.starts_with('-') {
                plain.push(word.clone());
                continue;
            }
            if !known.contains(&word.as_str()) {
                return Err(format!("Unknown option {word}."));
            }
            let value = words.next().ok_or(format!("{word} needs a value."))?;
            named.push((word.clone(), value.clone()));
        }
        Ok(Self { plain, named })
    }

    fn text(&self, name: &str) -> Option<&str> {
        let found = self.named.iter().rev().find(|(n, _)| n == name);
        found.map(|(_, value)| value.as_str())
    }

    fn number(&self, name: &str, default: usize) -> Result<usize, String> {
        let Some(text) = self.text(name) else {
            return Ok(default);
        };
        match text.parse() {
            Ok(number) if number > 0 => Ok(number),
            _ => Err(format!("{name} must be a whole number above zero.")),
        }
    }
}

fn pool(arguments: &Arguments, workers: usize) -> Result<Pool, String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let limits = Limits {
        workers: arguments.number("--workers", workers)?,
        timeout: Duration::from_secs(arguments.number("--timeout-seconds", 30)? as u64),
        max_pdf_bytes: arguments.number("--max-pdf-bytes", 50_000_000)?,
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
    let arguments = Arguments::read(
        words,
        &[
            "--templates",
            "--listen",
            "--workers",
            "--timeout-seconds",
            "--max-request-bytes",
            "--max-pdf-bytes",
        ],
    )?;
    if let Some(extra) = arguments.plain.first() {
        return Err(format!("Unexpected {extra}."));
    }
    let templates = PathBuf::from(arguments.text("--templates").ok_or("Give --templates.")?);
    if !templates.is_dir() {
        return Err(format!("{} is not a folder.", templates.display()));
    }
    let listen: SocketAddr = arguments
        .text("--listen")
        .unwrap_or("127.0.0.1:8080")
        .parse()
        .map_err(|_| "--listen needs an address such as 127.0.0.1:8080.")?;
    let processors = std::thread::available_parallelism().map_or(1, |n| n.get());
    let server = http::Server {
        templates,
        pool: pool(&arguments, processors)?,
    };
    let router = http::router(server, arguments.number("--max-request-bytes", 5_000_000)?);

    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .map_err(|e| format!("Cannot listen on {listen}: {e}"))?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    println!("listening on http://{address}");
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
    let arguments = Arguments::read(words, &["--data", "-o", "--timeout-seconds"])?;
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
    let rendered = pool(&arguments, 1)?.render(&job).await.map_err(explained)?;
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
