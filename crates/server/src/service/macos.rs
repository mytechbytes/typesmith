//! `launchd`: a daemon for the computer, or an agent for one user.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{Layout, Scope, State, files, make, mode, remove, run_command, write};

const LABEL: &str = "org.typesmith.server";
/// macOS names its service accounts with a leading underscore.
const ACCOUNT: &str = "_typesmith";

pub fn is_admin() -> bool {
    run_command("id", &["-u"]).is_ok_and(|id| id.trim() == "0")
}

fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("HOME is not set.".into())
}

pub fn layout(scope: Scope) -> Result<Layout, String> {
    let (root, log) = match scope {
        Scope::System => (
            PathBuf::from("/Library/Application Support/TypeSmith Server"),
            PathBuf::from("/Library/Logs/TypeSmith Server/server.log"),
        ),
        Scope::User => (
            home()?.join("Library/Application Support/TypeSmith Server"),
            home()?.join("Library/Logs/TypeSmith Server/server.log"),
        ),
    };
    Ok(Layout {
        program: root.join("bin/typesmith-server"),
        config: root.join("config.toml"),
        data: root.join("data"),
        log: Some(log),
    })
}

fn plist_file(scope: Scope) -> Result<PathBuf, String> {
    let name = format!("{LABEL}.plist");
    Ok(match scope {
        Scope::System => Path::new("/Library/LaunchDaemons").join(name),
        Scope::User => home()?.join("Library/LaunchAgents").join(name),
    })
}

/// Where `launchd` keeps the service: the computer's, or one user's session.
fn domain(scope: Scope) -> Result<String, String> {
    Ok(match scope {
        Scope::System => "system".into(),
        Scope::User => format!("gui/{}", run_command("id", &["-u"])?.trim()),
    })
}

fn directory(arguments: &[&str]) -> Result<String, String> {
    let mut all = vec!["."];
    all.extend_from_slice(arguments);
    run_command("dscl", &all)
}

/// A number no account or group has, among those kept for services.
fn free_number() -> Result<u32, String> {
    let mut taken = directory(&["-list", "/Users", "UniqueID"])?;
    taken.push_str(&directory(&["-list", "/Groups", "PrimaryGroupID"])?);
    let taken: Vec<u32> = taken
        .lines()
        .filter_map(|line| line.split_whitespace().last()?.parse().ok())
        .collect();
    (300..500)
        .find(|number| !taken.contains(number))
        .ok_or("No number is free for the service's account.".into())
}

/// Makes the account the service runs as: hidden, with no password, home or
/// shell.
pub fn prepare(scope: Scope) -> Result<(), String> {
    if scope == Scope::User || run_command("id", &[ACCOUNT]).is_ok() {
        return Ok(());
    }
    let number = free_number()?.to_string();
    let group = format!("/Groups/{ACCOUNT}");
    let user = format!("/Users/{ACCOUNT}");
    directory(&["-create", &group])?;
    directory(&["-create", &group, "PrimaryGroupID", &number])?;
    directory(&["-create", &group, "Password", "*"])?;
    for (name, value) in [
        ("UniqueID", number.as_str()),
        ("PrimaryGroupID", number.as_str()),
        ("UserShell", "/usr/bin/false"),
        ("NFSHomeDirectory", "/var/empty"),
        ("RealName", "TypeSmith Server"),
        ("Password", "*"),
        ("IsHidden", "1"),
    ] {
        directory(&["-create", &user, name, value])?;
    }
    Ok(())
}

pub fn register(scope: Scope, layout: &Layout) -> Result<(), String> {
    let log = layout.log.as_deref().ok_or("There is no log.")?;
    let logs = log.parent().ok_or("There is no log folder.")?;
    make(logs)?;
    mode(&layout.data, 0o700)?;
    let account = (scope == Scope::System).then_some(ACCOUNT);
    if let Some(account) = account {
        // The service writes these two. The program and settings stay root's,
        // so that a template cannot change what is run.
        let owner = format!("{account}:{account}");
        for folder in [&layout.data, &logs.to_path_buf()] {
            let folder = folder.to_str().ok_or("A path is not text.")?;
            run_command("chown", &["-R", &owner, folder])?;
        }
        for folder in [layout.program.parent(), layout.config.parent()]
            .into_iter()
            .flatten()
        {
            mode(folder, 0o755)?;
        }
    }
    let file = plist_file(scope)?;
    write(
        &file,
        &files::plist(LABEL, &layout.program, &layout.config, log, account),
    )?;
    mode(&file, 0o644)
}

pub fn unregister(scope: Scope) -> Result<(), String> {
    remove(&plist_file(scope)?)
}

fn loaded(scope: Scope) -> Result<Option<String>, String> {
    let name = format!("{}/{LABEL}", domain(scope)?);
    // It fails when the service is not loaded, which is an answer.
    Ok(run_command("launchctl", &["print", &name]).ok())
}

pub fn start(scope: Scope) -> Result<(), String> {
    let domain = domain(scope)?;
    let name = format!("{domain}/{LABEL}");
    if loaded(scope)?.is_some() {
        return run_command("launchctl", &["kickstart", &name]).map(drop);
    }
    let file = plist_file(scope)?;
    let file = file.to_str().ok_or("A path is not text.")?;
    // Loading straight after unloading can be refused while it is still going.
    let mut tries = 0;
    loop {
        match run_command("launchctl", &["bootstrap", &domain, file]) {
            Ok(_) => return Ok(()),
            Err(_) if tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(500));
            }
            Err(error) => return Err(error),
        }
    }
}

/// Unloads it, so that it is not started again until asked or, for the
/// computer's, until the next boot.
pub fn stop(scope: Scope) -> Result<(), String> {
    if loaded(scope)?.is_none() {
        return Ok(());
    }
    let name = format!("{}/{LABEL}", domain(scope)?);
    run_command("launchctl", &["bootout", &name])?;
    for _ in 0..60 {
        if loaded(scope)?.is_none() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err("It is taking too long to stop.".into())
}

pub fn state(scope: Scope) -> Result<State, String> {
    let installed = plist_file(scope)?.is_file();
    let running = installed && loaded(scope)?.is_some_and(|text| text.contains("state = running"));
    Ok(State { installed, running })
}

pub fn where_to_look(layout: &Layout) -> String {
    match &layout.log {
        Some(log) => format!("See {}.", log.display()),
        None => String::new(),
    }
}

pub fn note(scope: Scope) -> Option<&'static str> {
    (scope == Scope::User).then_some("It runs while you are signed in.")
}
