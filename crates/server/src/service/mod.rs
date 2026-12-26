//! Installs the server to run in the background, and starts and stops it.
//!
//! The service runs its own copy of this program, so that removing or updating
//! whatever installed it does not stop it working.

// Each system uses its own of these; all are built so that all are tested.
#[allow(dead_code)]
mod files;

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;

use std::io::IsTerminal;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::store::Store;
use crate::users::{self, Role};

#[cfg(windows)]
pub use system::run as run_as_service;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    /// Starts with the computer, with nobody signed in.
    System,
    /// Runs while one person is signed in.
    User,
}

impl Scope {
    pub fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
        }
    }
}

/// Where an installed service keeps each thing.
pub struct Layout {
    pub program: PathBuf,
    pub config: PathBuf,
    pub data: PathBuf,
    /// Where it writes what it prints, if the system keeps no journal of it.
    pub log: Option<PathBuf>,
}

#[derive(Clone, Copy)]
pub struct State {
    pub installed: bool,
    pub running: bool,
}

/// What `service status --json` says.
#[derive(Serialize)]
struct Status {
    scope: &'static str,
    installed: bool,
    running: bool,
    address: Option<String>,
    version: Option<String>,
    config: PathBuf,
    data: PathBuf,
    log: Option<PathBuf>,
}

/// What `install` was asked for.
#[derive(Default)]
pub struct Install {
    pub listen: Option<SocketAddr>,
    pub admin: Option<String>,
    /// Read instead of asking, so that it is never part of a command line.
    pub password_file: Option<PathBuf>,
}

/// Runs a system command, and gives what it printed.
pub fn run_command(program: &str, arguments: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(arguments)
        .output()
        .map_err(|e| format!("Cannot run {program}: {e}"))?;
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();
    if output.status.success() {
        return Ok(printed);
    }
    let why = String::from_utf8_lossy(&output.stderr);
    let why = if why.trim().is_empty() {
        printed.trim()
    } else {
        why.trim()
    };
    Err(format!("{program} {} failed: {why}", arguments.join(" ")))
}

pub fn write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(folder) = path.parent() {
        make(folder)?;
    }
    std::fs::write(path, text).map_err(|e| format!("Cannot write {}: {e}", path.display()))
}

pub fn make(folder: &Path) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("Cannot make {}: {e}", folder.display()))
}

pub fn remove(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("Cannot remove {}: {e}", path.display()))
        }
        _ => Ok(()),
    }
}

/// Lets everyone read and run what an administrator put there, and only its
/// owner change it.
#[cfg(unix)]
pub fn mode(path: &Path, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .map_err(|e| format!("Cannot set the permissions of {}: {e}", path.display()))
}

/// Puts this program where the service runs it from. Written beside and then
/// moved into place, so that a half-written program is never run.
fn copy_program(to: &Path) -> Result<(), String> {
    let from = std::env::current_exe().map_err(|e| e.to_string())?;
    if to
        .canonicalize()
        .is_ok_and(|there| from.canonicalize().is_ok_and(|here| here == there))
    {
        return Ok(());
    }
    if let Some(folder) = to.parent() {
        make(folder)?;
    }
    let part = to.with_extension("part");
    std::fs::copy(&from, &part)
        .and_then(|_| std::fs::rename(&part, to))
        .map_err(|e| format!("Cannot put the program at {}: {e}", to.display()))?;
    #[cfg(unix)]
    mode(to, 0o755)?;
    Ok(())
}

/// The address the installed service listens on, from its settings. Read on
/// its own, as the data folder is closed to everyone but the service.
fn listen_of(config: &Path) -> Option<SocketAddr> {
    let text = std::fs::read_to_string(config).ok()?;
    let table: toml::Table = toml::from_str(&text).ok()?;
    match table.get("listen") {
        Some(address) => address.as_str()?.parse().ok(),
        None => Some(SocketAddr::from(([127, 0, 0, 1], 8080))),
    }
}

/// Where a program on this computer reaches that address.
fn local(listen: SocketAddr) -> SocketAddr {
    let mut address = listen;
    if address.ip().is_unspecified() {
        address.set_ip(match address {
            SocketAddr::V4(_) => [127, 0, 0, 1].into(),
            SocketAddr::V6(_) => std::net::Ipv6Addr::LOCALHOST.into(),
        });
    }
    address
}

fn answers(listen: SocketAddr) -> bool {
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if TcpStream::connect_timeout(&local(listen), Duration::from_secs(1)).is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    false
}

fn admin_rights(scope: Scope) -> Result<(), String> {
    match (scope, system::is_admin()) {
        (Scope::System, false) => Err(match cfg!(windows) {
            true => {
                "This needs an administrator: run it from a terminal opened as administrator, \
                     or add --user for a service of your own."
            }
            false => {
                "This needs an administrator: run it with sudo, or add --user for a service \
                      of your own."
            }
        }
        .into()),
        // It would be installed for the administrator, not for the person.
        (Scope::User, true) if cfg!(unix) => {
            Err("--user installs for the person running it, so run it without sudo.".into())
        }
        _ => Ok(()),
    }
}

fn password(request: &Install) -> Result<String, String> {
    if let Some(file) = &request.password_file {
        let text = std::fs::read_to_string(file)
            .map_err(|e| format!("Cannot read {}: {e}", file.display()))?;
        return Ok(text.trim_end_matches(['\r', '\n']).to_owned());
    }
    let read = |e: std::io::Error| format!("The password could not be read: {e}");
    if !std::io::stdin().is_terminal() {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).map_err(read)?;
        return Ok(line.trim_end_matches(['\r', '\n']).to_owned());
    }
    let first = rpassword::prompt_password("Password of the admin: ").map_err(read)?;
    let again = rpassword::prompt_password("The same again: ").map_err(read)?;
    match first == again {
        true => Ok(first),
        false => Err("The two were not the same.".into()),
    }
}

pub fn install(scope: Scope, request: &Install) -> Result<(), String> {
    admin_rights(scope)?;
    let layout = system::layout(scope)?;
    // Everything that can be refused is asked before anything is changed.
    let admin = match &request.admin {
        Some(name) => Some((name, users::hash_password(&password(request)?)?)),
        None => None,
    };
    let kept = layout.config.is_file();
    let listen = match (kept, request.listen) {
        (false, listen) => listen.unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], 8080))),
        (true, asked) => {
            let listen = listen_of(&layout.config)
                .ok_or(format!("{} is not understood.", layout.config.display()))?;
            if asked.is_some_and(|asked| asked != listen) {
                return Err(format!(
                    "{} already says to listen on {listen}. Change it there.",
                    layout.config.display()
                ));
            }
            listen
        }
    };
    if system::state(scope)?.running {
        system::stop(scope)?;
    }
    // Asked after stopping, so that the service being replaced is not the one found.
    TcpListener::bind(listen)
        .map_err(|e| format!("Cannot listen on {listen}: {e}. Is a server already running?"))?;

    system::prepare(scope)?;
    copy_program(&layout.program)?;
    if !kept {
        let mut settings = toml::Table::new();
        let data = layout
            .data
            .to_str()
            .ok_or("The data folder's path is not text.")?;
        settings.insert("data_dir".into(), data.into());
        settings.insert("listen".into(), listen.to_string().into());
        let text = toml::to_string(&settings).map_err(|e| e.to_string())?;
        write(&layout.config, &text)?;
        #[cfg(unix)]
        mode(&layout.config, 0o644)?;
    }
    make(&layout.data)?;
    let mut store = Store::open(&layout.data)?;
    if let Some((name, hash)) = admin {
        match store.user(name)? {
            Some(_) => println!("There is already a user {name}. Their password is unchanged."),
            None => {
                store.create_user(name, &hash, Role::Admin)?;
                println!("Made {name}, admin.");
            }
        }
    }
    let nobody = store.keys()?.iter().all(|k| k.revoked_at.is_some())
        && store.users()?.iter().all(|u| u.disabled);
    drop(store);

    system::register(scope, &layout)?;
    system::start(scope)?;
    if !answers(listen) {
        return Err(format!(
            "It was installed, but nothing answers on {listen}. {}",
            system::where_to_look(&layout)
        ));
    }
    println!("Installed. It is running on http://{}", local(listen));
    println!("Settings: {}", layout.config.display());
    println!("Data:     {}", layout.data.display());
    if nobody {
        println!(
            "There is no user or key, so every request is refused. Run install again with --admin <name>."
        );
    }
    if let Some(note) = system::note(scope) {
        println!("{note}");
    }
    Ok(())
}

fn installed(scope: Scope) -> Result<State, String> {
    let state = system::state(scope)?;
    match state.installed {
        true => Ok(state),
        false => Err(format!(
            "No service is installed for the {}.",
            match scope {
                Scope::System => "computer",
                Scope::User => "signed-in user",
            }
        )),
    }
}

fn started(scope: Scope) -> Result<(), String> {
    let layout = system::layout(scope)?;
    system::start(scope)?;
    match listen_of(&layout.config) {
        Some(listen) if !answers(listen) => Err(format!(
            "It was started, but nothing answers on {listen}. {}",
            system::where_to_look(&layout)
        )),
        _ => Ok(()),
    }
}

pub fn start(scope: Scope) -> Result<(), String> {
    admin_rights(scope)?;
    if !installed(scope)?.running {
        started(scope)?;
    }
    println!("It is running.");
    Ok(())
}

pub fn stop(scope: Scope) -> Result<(), String> {
    admin_rights(scope)?;
    if installed(scope)?.running {
        system::stop(scope)?;
    }
    println!("It is stopped.");
    Ok(())
}

pub fn restart(scope: Scope) -> Result<(), String> {
    admin_rights(scope)?;
    if installed(scope)?.running {
        system::stop(scope)?;
    }
    started(scope)?;
    println!("It is running.");
    Ok(())
}

pub fn uninstall(scope: Scope) -> Result<(), String> {
    admin_rights(scope)?;
    let layout = system::layout(scope)?;
    if installed(scope)?.running {
        system::stop(scope)?;
    }
    system::unregister(scope)?;
    remove(&layout.program)?;
    println!(
        "Uninstalled. Settings and data are kept:\n  {}\n  {}",
        layout.config.display(),
        layout.data.display()
    );
    Ok(())
}

/// The version of the program the service runs, which may not be this one.
fn version_of(program: &Path) -> Option<String> {
    let output = Command::new(program).arg("--version").output().ok()?;
    let printed = String::from_utf8(output.stdout).ok()?;
    printed.split_whitespace().last().map(str::to_owned)
}

pub fn status(scope: Scope, json: bool) -> Result<(), String> {
    let layout = system::layout(scope)?;
    let state = system::state(scope)?;
    let status = Status {
        scope: scope.name(),
        installed: state.installed,
        running: state.running,
        address: state
            .installed
            .then(|| listen_of(&layout.config))
            .flatten()
            .map(|listen| format!("http://{}", local(listen))),
        version: state
            .installed
            .then(|| version_of(&layout.program))
            .flatten(),
        config: layout.config,
        data: layout.data,
        log: layout.log,
    };
    if json {
        println!(
            "{}",
            serde_json::to_string(&status).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    let how = match (status.installed, status.running) {
        (false, _) => "not installed",
        (true, false) => "installed, stopped",
        (true, true) => "running",
    };
    println!("{how}");
    if status.installed {
        if let Some(address) = &status.address {
            println!("Address:  {address}");
        }
        if let Some(version) = &status.version {
            println!("Version:  {version}");
        }
        println!("Settings: {}", status.config.display());
        println!("Data:     {}", status.data.display());
        if let Some(log) = &status.log {
            println!("Log:      {}", log.display());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_on_every_address_is_asked_on_this_computer() {
        let at = |text: &str| local(text.parse().unwrap()).to_string();
        assert_eq!(at("0.0.0.0:9000"), "127.0.0.1:9000");
        assert_eq!(at("[::]:9000"), "[::1]:9000");
        assert_eq!(at("10.0.0.2:80"), "10.0.0.2:80");
    }

    #[test]
    fn the_address_is_read_from_the_settings() {
        let folder = tempfile::tempdir().unwrap();
        let config = folder.path().join("config.toml");
        std::fs::write(&config, "listen = \"127.0.0.1:9001\"").unwrap();
        assert_eq!(listen_of(&config).unwrap().port(), 9001);
        std::fs::write(&config, "workers = 2").unwrap();
        assert_eq!(listen_of(&config).unwrap().port(), 8080);
        assert!(listen_of(&folder.path().join("none")).is_none());
    }
}
