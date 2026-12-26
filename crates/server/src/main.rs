//! TypeSmith Server: renders report templates on a machine without a screen.

mod accounts;
mod admin;
mod backup;
mod batch;
mod config;
mod cron;
mod database;
mod delivery;
mod example;
mod http;
mod jobs;
mod keys;
mod merge;
mod metrics;
mod outputs;
mod page;
mod pool;
mod protect;
mod publish;
mod render;
mod schedule;
mod service;
mod setup;
mod sign;
mod source;
mod store;
mod users;

use std::collections::BTreeMap;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::Notify;

use crate::config::Config;
use crate::database::Database;
use crate::jobs::Jobs;
use crate::keys::Permissions;
use crate::metrics::Metrics;
use crate::outputs::Outputs;
use crate::pool::{Limits, Pool};
use crate::protect::Vault;
use crate::render::{Failure, Job};
use crate::sign::Signer;
use crate::store::{LOCAL, State, Store};
use crate::users::Role;

const USAGE: &str = "\
Usage:
  typesmith-server serve [options]
  typesmith-server template publish <folder> --version <number> [--name <name>] [--draft]
  typesmith-server template list
  typesmith-server template history <name>
  typesmith-server template activate <name> <version>
  typesmith-server template rollback <name> [<version>]
  typesmith-server template tag <name> <version> <tag>
  typesmith-server key create [--read] [--write] [--approve] [--admin] [--name <label>]
  typesmith-server key list
  typesmith-server key revoke <id>
  typesmith-server user create <name> --role <viewer|publisher|approver|admin>
  typesmith-server user list
  typesmith-server user password <name>
  typesmith-server user role <name> <role>
  typesmith-server user disable <name>
  typesmith-server user enable <name>
  typesmith-server job list [--status <status>]
  typesmith-server job retry <id>
  typesmith-server job cancel <id>
  typesmith-server batch list
  typesmith-server batch retry <id>
  typesmith-server batch cancel <id>
  typesmith-server schedule list
  typesmith-server schedule pause <id>
  typesmith-server schedule delete <id>
  typesmith-server delivery list
  typesmith-server delivery retry <id>
  typesmith-server service install [--user] [--listen <address>] [--admin <name>]
  typesmith-server service start|stop|restart|uninstall [--user]
  typesmith-server service status [--user] [--json]
  typesmith-server backup <file.zip> [--with-key]
  typesmith-server restore <file.zip>
  typesmith-server render <template folder or report file> [--data <file.json> | --params <file.json>] -o <file.pdf> [--data-dir <folder>]

service runs the server in the background: for the whole computer, which needs
an administrator, or with --user for the signed-in user.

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

fn database(config: &Config) -> Result<Database, String> {
    let timeout = Duration::from_secs(config.timeout_seconds as u64);
    Database::new(
        &config.connections,
        &config.data_dir,
        timeout,
        config.max_rows,
    )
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

/// Serves until stopped. True if it was asked to start again.
async fn serve(words: &[String]) -> Result<bool, String> {
    let arguments = Arguments::read(words, &config::OPTIONS, &[])?;
    if let Some(extra) = arguments.plain.first() {
        return Err(format!("Unexpected {extra}."));
    }
    let config = arguments.config()?;
    let store = Store::open(&config.data_dir)?;
    let no_keys = store.keys()?.iter().all(|k| k.revoked_at.is_some())
        && store.users()?.iter().all(|u| u.disabled);
    let limits = config.limits();
    let database = database(&config)?;
    let pool = pool(&config, config.workers)?;
    let outputs = match &config.s3 {
        Some(s3) => Outputs::bucket(s3).await?,
        None => Outputs::folder(config.data_dir.join("jobs"))?,
    };
    let vault = Vault::open(&config.data_dir)?;
    let setup::Applied {
        delivery,
        signer,
        problems,
        stored,
    } = setup::applied(&config, &vault)?;
    for why in problems.values() {
        println!("warning: {why}");
    }
    if let Some(why) = signer.as_ref().and_then(Signer::unusable) {
        println!("warning: {why}");
    }
    let signer = signer.map(Arc::new);
    let jobs = Jobs::new(outputs, config.jobs);
    // Left by a server that stopped while a template was being sent to it.
    let _ = std::fs::remove_dir_all(config.data_dir.join("uploads"));
    let server = Arc::new(http::Server {
        store: Mutex::new(store),
        database,
        uploads: config.data_dir.join("uploads"),
        max_template_bytes: config.max_template_bytes,
        pool,
        jobs,
        delivery,
        signer,
        vault,
        setup: stored,
        setup_problems: problems,
        metrics: Metrics::default(),
        started: Instant::now(),
        options: arguments.named.clone(),
        limits,
        changing: Mutex::new(()),
        restarting: AtomicBool::new(false),
        restart: Notify::new(),
        accounts: accounts::Accounts::default(),
    });
    let router = http::router(server.clone(), config.max_request_bytes, config.admin_page);

    let listen = config.listen;
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .map_err(|e| format!("Cannot listen on {listen}: {e}"))?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    println!("listening on http://{address}");
    println!("templates are kept in {}", config.data_dir.display());
    if no_keys {
        println!(
            "warning: there is no key or user, so every request is refused; see key create and user create"
        );
    }
    if !address.ip().is_loopback() {
        println!("warning: this is plain HTTP; put TLS in front so keys cannot be read");
    }
    // After the address is taken, so that a second server started by mistake
    // does not queue again what the first is rendering.
    let interrupted = server
        .store
        .lock()
        .map_err(|_| "The store is not usable.")?
        .recover_jobs()?;
    if interrupted > 0 {
        println!("queued again {interrupted} job(s) that were stopped part way");
    }
    let queue = tokio::spawn(jobs::run(server.clone()));
    tokio::spawn(schedule::run(server.clone()));
    tokio::spawn(delivery::run(server.clone()));
    let asked = server.clone();
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = stopped() => println!("stopping"),
                _ = asked.restart.notified() => println!("restarting"),
            }
        })
        .await
        .map_err(|e| e.to_string())?;
    let again = server.restarting.load(Ordering::SeqCst);
    if again {
        // What is being rendered is finished first. Anything still going after
        // this long is queued again by the next start.
        server.jobs.stop();
        let _ = tokio::time::timeout(Duration::from_secs(120), queue).await;
    }
    Ok(again)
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
                let mut line = format!("{}  active={active}  versions={}", t.name, t.versions);
                if t.pending > 0 {
                    line.push_str(&format!("  waiting={}", t.pending));
                }
                println!("{line}");
            }
        }
        ("history", [name]) => {
            for v in store.history(name)? {
                let mut line = format!("{}  {}", v.version, v.published_at);
                if v.active {
                    line.push_str("  active");
                }
                if v.state != State::Approved {
                    line.push_str(&format!("  {}", v.state.name()));
                }
                if !v.tags.is_empty() {
                    line.push_str(&format!("  tags={}", v.tags.join(",")));
                }
                println!("{line}");
            }
        }
        ("activate", [name, version]) => {
            store.activate(name, version, LOCAL)?;
            println!("{name} {version} is now active.");
        }
        ("rollback", [name, version @ ..]) if version.len() <= 1 => {
            let now = store.rollback(name, version.first().copied(), LOCAL)?;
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

fn key(words: &[String]) -> Result<(), String> {
    let (action, rest) = words.split_first().ok_or(USAGE)?;
    let arguments = Arguments::read(
        rest,
        &["--config", "--data-dir", "--name"],
        &["--read", "--write", "--approve", "--publish", "--admin"],
    )?;
    let creating_only = !arguments.flags.is_empty() || arguments.text("--name").is_some();
    if creating_only && action != "create" {
        return Err("--read, --write, --approve, --admin and --name belong to key create.".into());
    }
    let mut store = Store::open(&arguments.config()?.data_dir)?;
    let plain: Vec<&str> = arguments.plain.iter().map(String::as_str).collect();
    match (action.as_str(), plain.as_slice()) {
        ("create", []) => {
            let mut allowed = Permissions::default();
            for flag in &arguments.flags {
                allowed = allowed.and(match flag.as_str() {
                    "--read" => Permissions::READ,
                    "--write" => Permissions::WRITE,
                    "--approve" => Permissions::APPROVE,
                    // What a publish key has been.
                    "--publish" => Permissions::READ.and(Permissions::WRITE),
                    _ => Permissions::ALL,
                });
            }
            if allowed.is_empty() {
                allowed = Permissions::READ;
            }
            let key = store.create_key(allowed, arguments.text("--name").unwrap_or(""))?;
            // Only the key goes to standard output, so that a script can keep it.
            eprintln!("Keep this key now. It cannot be shown again.");
            println!("{key}");
        }
        ("list", []) => {
            for k in store.keys()? {
                let held = k.permissions.names().join(",");
                let mut line = format!("{}  {held}  {}", k.id, k.created_at);
                if !k.name.is_empty() {
                    line.push_str(&format!("  name={}", k.name));
                }
                if let Some(at) = k.revoked_at {
                    line.push_str(&format!("  revoked={at}"));
                }
                println!("{line}");
            }
        }
        ("revoke", [id]) => {
            store.revoke_key(id)?;
            println!("Revoked {id}.");
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

/// Asks twice at a terminal, without showing what is typed. Anything else is
/// read from: one line, so that a script can set a password.
fn new_password() -> Result<String, String> {
    let read = |e: std::io::Error| format!("The password could not be read: {e}");
    if !std::io::stdin().is_terminal() {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).map_err(read)?;
        return Ok(line.trim_end_matches(['\r', '\n']).to_owned());
    }
    let first = rpassword::prompt_password("Password: ").map_err(read)?;
    let again = rpassword::prompt_password("The same again: ").map_err(read)?;
    match first == again {
        true => Ok(first),
        false => Err("The two were not the same.".into()),
    }
}

fn role(name: &str) -> Result<Role, String> {
    Role::named(name).ok_or("The roles are viewer, publisher, approver and admin.".into())
}

fn user(words: &[String]) -> Result<(), String> {
    let (action, rest) = words.split_first().ok_or(USAGE)?;
    let arguments = Arguments::read(rest, &["--config", "--data-dir", "--role"], &[])?;
    let wanted = arguments.text("--role");
    if wanted.is_some() && action != "create" {
        return Err("--role belongs to user create.".into());
    }
    let mut store = Store::open(&arguments.config()?.data_dir)?;
    let plain: Vec<&str> = arguments.plain.iter().map(String::as_str).collect();
    match (action.as_str(), plain.as_slice()) {
        ("create", [name]) => {
            let role = role(wanted.ok_or("Give --role.")?)?;
            if store.user(name)?.is_some() {
                return Err(format!("There is already a user {name}."));
            }
            store.create_user(name, &users::hash_password(&new_password()?)?, role)?;
            println!("Made {name}, {}.", role.name());
        }
        ("list", []) => {
            for u in store.users()? {
                let mut line = format!("{}  {}  {}", u.name, u.role.name(), u.created_at);
                if u.disabled {
                    line.push_str("  disabled");
                }
                println!("{line}");
            }
        }
        ("password", [name]) => {
            if store.user(name)?.is_none() {
                return Err(format!("There is no user {name}."));
            }
            store.set_password(name, &users::hash_password(&new_password()?)?, None)?;
            println!("Changed the password of {name}. Their sign-ins have ended.");
        }
        ("role", [name, to]) => {
            let to = role(to)?;
            store.set_role(name, to)?;
            println!("{name} is now {}.", to.name());
        }
        ("disable" | "enable", [name]) => {
            store.set_disabled(name, action == "disable")?;
            println!(
                "{}d {name}.",
                if action == "disable" {
                    "Disable"
                } else {
                    "Enable"
                }
            );
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn schedule_command(words: &[String]) -> Result<(), String> {
    let (action, rest) = words.split_first().ok_or(USAGE)?;
    let arguments = Arguments::read(rest, &["--config", "--data-dir"], &[])?;
    let mut store = Store::open(&arguments.config()?.data_dir)?;
    let plain: Vec<&str> = arguments.plain.iter().map(String::as_str).collect();
    let unknown = || "No schedule has that id.".to_owned();
    match (action.as_str(), plain.as_slice()) {
        ("list", []) => {
            for s in store.schedules()? {
                println!(
                    "{}  {}  {}  {}  {}  next={}",
                    s.id,
                    s.name,
                    s.kind,
                    s.cron,
                    s.timezone,
                    s.next_local.as_deref().unwrap_or("paused")
                );
            }
        }
        ("pause", [id]) => match store.set_enabled(id, None, false)? {
            true => println!("Paused {id}."),
            false => return Err(unknown()),
        },
        ("delete", [id]) => match store.delete_schedule(id)? {
            true => println!("Deleted {id}."),
            false => return Err(unknown()),
        },
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn delivery_command(words: &[String]) -> Result<(), String> {
    let (action, rest) = words.split_first().ok_or(USAGE)?;
    let arguments = Arguments::read(rest, &["--config", "--data-dir"], &[])?;
    let mut store = Store::open(&arguments.config()?.data_dir)?;
    let plain: Vec<&str> = arguments.plain.iter().map(String::as_str).collect();
    match (action.as_str(), plain.as_slice()) {
        ("list", []) => {
            for d in store.deliveries(None)? {
                println!(
                    "{}  {}  {}  {}  {}  {}",
                    d.id,
                    d.status,
                    d.kind,
                    d.to,
                    d.source,
                    d.message.unwrap_or_default()
                );
            }
        }
        ("retry", [id]) => {
            let number = id.parse().map_err(|_| "No delivery has that id.")?;
            if !store.retry_delivery(number)? {
                return Err("No delivery of that id has failed.".into());
            }
            println!("It will be sent by the running server.");
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn batch_command(words: &[String]) -> Result<(), String> {
    let (action, rest) = words.split_first().ok_or(USAGE)?;
    let arguments = Arguments::read(rest, &["--config", "--data-dir"], &[])?;
    let mut store = Store::open(&arguments.config()?.data_dir)?;
    let plain: Vec<&str> = arguments.plain.iter().map(String::as_str).collect();
    match (action.as_str(), plain.as_slice()) {
        ("list", []) => {
            for b in store.batches(None, &batch::Which::default())?.0 {
                println!(
                    "{}  {}  {} {}  {}  done={}/{} failed={}  {}",
                    b.id,
                    b.status,
                    b.template,
                    b.version,
                    b.output,
                    b.done,
                    b.total,
                    b.failed,
                    b.created_at
                );
            }
        }
        ("retry", [id]) => match store.retry_batch(id)? {
            true => println!("Queued {id} again."),
            false => return Err("No batch with that id has anything to retry.".into()),
        },
        ("cancel", [id]) => match store.cancel_batch(id)? {
            true => println!("Cancelled {id}."),
            false => return Err("No unfinished batch has that id.".into()),
        },
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn job(words: &[String]) -> Result<(), String> {
    let (action, rest) = words.split_first().ok_or(USAGE)?;
    let arguments = Arguments::read(rest, &["--config", "--data-dir", "--status"], &[])?;
    let status = arguments.text("--status");
    if status.is_some() && action != "list" {
        return Err("--status belongs to job list.".into());
    }
    if status.is_some_and(|s| !jobs::STATUSES.contains(&s)) {
        return Err(format!("The statuses are {}.", jobs::STATUSES.join(", ")));
    }
    let mut store = Store::open(&arguments.config()?.data_dir)?;
    let plain: Vec<&str> = arguments.plain.iter().map(String::as_str).collect();
    match (action.as_str(), plain.as_slice()) {
        ("list", []) => {
            for j in store.jobs(None, status)? {
                let mut line = format!(
                    "{}  {}  {} {}  attempts={}  {}",
                    j.id, j.status, j.template, j.version, j.attempts, j.created_at
                );
                let message = j.failure.as_ref().and_then(|f| f["message"].as_str());
                if let Some(message) = message {
                    line.push_str(&format!("  {message}"));
                }
                println!("{line}");
            }
        }
        ("retry", [id]) => match store.retry_job(id)? {
            true => println!("Queued {id} again."),
            false => return Err("No failed or cancelled job has that id.".into()),
        },
        ("cancel", [id]) => match store.cancel_job(id)? {
            true => println!("Cancelled {id}."),
            false => return Err("No unfinished job has that id.".into()),
        },
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn service_command(words: &[String]) -> Result<(), String> {
    let (action, rest) = words.split_first().ok_or(USAGE)?;
    // What Windows starts, and nobody types.
    #[cfg(windows)]
    if action == "run" {
        let arguments = Arguments::read(rest, &["--config", "--log"], &[])?;
        let path = |name| arguments.text(name).map(PathBuf::from).ok_or(USAGE);
        return service::run_as_service(path("--config")?, path("--log")?);
    }
    let arguments = Arguments::read(
        rest,
        &["--listen", "--admin", "--password-file", "--report"],
        &["--user", "--json"],
    )?;
    if !arguments.plain.is_empty() {
        return Err(USAGE.into());
    }
    let flag = |name| arguments.flags.iter().any(|f| f == name);
    let installing = ["--listen", "--admin", "--password-file"]
        .iter()
        .any(|name| arguments.text(name).is_some());
    if installing && action != "install" {
        return Err("--listen and --admin belong to service install.".into());
    }
    if flag("--json") && action != "status" {
        return Err("--json belongs to service status.".into());
    }
    let scope = match flag("--user") {
        true => service::Scope::User,
        false => service::Scope::System,
    };
    let done = match action.as_str() {
        "install" => service::install(
            scope,
            &service::Install {
                listen: arguments
                    .text("--listen")
                    .map(str::parse)
                    .transpose()
                    .map_err(|_| "--listen needs an address such as 127.0.0.1:8080.")?,
                admin: arguments.text("--admin").map(str::to_owned),
                password_file: arguments.text("--password-file").map(PathBuf::from),
            },
        ),
        "start" => service::start(scope),
        "stop" => service::stop(scope),
        "restart" => service::restart(scope),
        "uninstall" => service::uninstall(scope),
        "status" => service::status(scope, flag("--json")),
        _ => Err(USAGE.into()),
    };
    // An app that ran this with more rights than its own cannot read what it
    // prints, so the reason it failed is left in a file.
    if let (Err(why), Some(file)) = (&done, arguments.text("--report")) {
        let _ = std::fs::write(file, why);
    }
    done
}

fn copy(action: &str, words: &[String]) -> Result<(), String> {
    let flags: &[&str] = match action {
        "backup" => &["--with-key"],
        _ => &[],
    };
    let arguments = Arguments::read(words, &["--config", "--data-dir"], flags)?;
    let [file] = arguments.plain.as_slice() else {
        return Err("Give one backup file.".into());
    };
    let (data, file) = (arguments.config()?.data_dir, Path::new(file));
    if action == "backup" {
        let with_key = arguments.flags.iter().any(|f| f == "--with-key");
        backup::backup(&data, file, with_key)?;
        println!("Backed up {} to {}.", data.display(), file.display());
        if with_key {
            println!("It holds secret.key, which opens the stored passwords: keep it private.");
        } else if data.join(protect::KEY_FILE).is_file() {
            println!(
                "secret.key is not in it, so stored passwords cannot be read from a restore. \
                 Keep a copy of that file elsewhere, or use --with-key."
            );
        }
    } else {
        backup::restore(&data, file)?;
        println!("Restored {} into {}.", file.display(), data.display());
    }
    Ok(())
}

/// What went wrong, with each problem on a line of its own.
fn explained(failure: Failure) -> String {
    let mut text = failure.message;
    if let Some(detail) = failure.detail {
        text.push(' ');
        text.push_str(&detail);
    }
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
            "--params",
            "-o",
            "--config",
            "--data-dir",
            "--timeout-seconds",
            "--max-pdf-bytes",
        ],
        &[],
    )?;
    let [folder] = arguments.plain.as_slice() else {
        return Err("Give one template folder or report file.".into());
    };
    let output = arguments.text("-o").ok_or("Give -o <file.pdf>.")?;
    let read =
        |file: &str| std::fs::read_to_string(file).map_err(|e| format!("Cannot read {file}: {e}"));
    let data = arguments.text("--data").map(read).transpose()?;
    let params = match arguments.text("--params").map(read).transpose()? {
        Some(text) => Some(
            serde_json::from_str::<BTreeMap<_, _>>(&text)
                .map_err(|e| format!("The parameters must be a JSON object: {e}"))?,
        ),
        None => None,
    };
    let config = arguments.config()?;
    let mut folder = PathBuf::from(folder);
    // A report file is unpacked for this one render.
    let unpacked;
    if folder.is_file() {
        unpacked = tempfile::tempdir().map_err(|e| e.to_string())?;
        let packed =
            std::fs::read(&folder).map_err(|e| format!("Cannot read {}: {e}", folder.display()))?;
        folder = unpacked.path().to_owned();
        publish::unpack(&packed, &folder, config.max_template_bytes)?;
        publish::strip(&folder)?;
    }
    let data = source::data(&database(&config)?, &folder, data, params)
        .await
        .map_err(explained)?;
    let job = Job { folder, data };
    let rendered = pool(&config, 1)?.render(&job).await.map_err(explained)?;
    for warning in rendered.warnings {
        eprintln!("warning: {warning}");
    }
    std::fs::write(output, rendered.pdf).map_err(|e| format!("Cannot write {output}: {e}"))
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Runtime::new().map_err(|e| e.to_string())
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
        "key" => key(rest),
        "user" => user(rest),
        "job" => job(rest),
        "batch" => batch_command(rest),
        "schedule" => schedule_command(rest),
        "delivery" => delivery_command(rest),
        "service" => service_command(rest),
        "backup" | "restore" => copy(command, rest),
        // A restart drops everything and reads the settings again, so it needs
        // nothing outside the server to start it.
        "serve" => {
            while runtime()?.block_on(serve(rest))? {}
            Ok(())
        }
        "render" => runtime()?.block_on(render_once(rest)),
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
