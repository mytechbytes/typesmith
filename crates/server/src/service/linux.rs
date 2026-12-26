//! `systemd`, for the computer or for one user.

use std::path::{Path, PathBuf};

use super::{Layout, Scope, State, files, make, remove, run_command, write};

const UNIT: &str = "typesmith-server.service";
/// The account the shipped unit names.
const ACCOUNT: &str = "typesmith";

pub fn is_admin() -> bool {
    run_command("id", &["-u"]).is_ok_and(|id| id.trim() == "0")
}

fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("HOME is not set.".into())
}

pub fn layout(scope: Scope) -> Result<Layout, String> {
    Ok(match scope {
        Scope::System => Layout {
            program: "/usr/local/bin/typesmith-server".into(),
            config: "/etc/typesmith/config.toml".into(),
            data: "/var/lib/typesmith".into(),
            log: None,
        },
        Scope::User => {
            let folder = home()?.join(".local/share/typesmith-server");
            Layout {
                program: folder.join("typesmith-server"),
                config: folder.join("config.toml"),
                data: folder.join("data"),
                log: None,
            }
        }
    })
}

fn unit_file(scope: Scope) -> Result<PathBuf, String> {
    Ok(match scope {
        Scope::System => Path::new("/etc/systemd/system").join(UNIT),
        Scope::User => home()?.join(".config/systemd/user").join(UNIT),
    })
}

fn systemctl(scope: Scope, arguments: &[&str]) -> Result<String, String> {
    let mut all = match scope {
        Scope::System => vec![],
        Scope::User => vec!["--user"],
    };
    all.extend_from_slice(arguments);
    run_command("systemctl", &all)
}

/// Makes the account the service runs as.
pub fn prepare(scope: Scope) -> Result<(), String> {
    // Before anything is changed: not every Linux has `systemd`.
    run_command("systemctl", &["--version"])
        .map_err(|_| "A service needs systemd, which this computer does not have.".to_owned())?;
    if scope == Scope::User || run_command("id", &[ACCOUNT]).is_ok() {
        return Ok(());
    }
    run_command(
        "useradd",
        &[
            "--system",
            "--user-group",
            "--home-dir",
            "/var/lib/typesmith",
            "--shell",
            "/usr/sbin/nologin",
            ACCOUNT,
        ],
    )
    .map(drop)
}

pub fn register(scope: Scope, layout: &Layout) -> Result<(), String> {
    let unit = match scope {
        Scope::System => files::system_unit(&layout.program, &layout.config),
        Scope::User => files::user_unit(&layout.program, &layout.config),
    };
    write(&unit_file(scope)?, &unit)?;
    if scope == Scope::System {
        // Made by an administrator just now; the service has to write it.
        let data = layout
            .data
            .to_str()
            .ok_or("The data folder's path is not text.")?;
        run_command("chown", &["-R", "typesmith:typesmith", data])?;
        super::mode(&layout.data, 0o700)?;
        if let Some(folder) = layout.config.parent() {
            make(folder)?;
            super::mode(folder, 0o755)?;
        }
    } else {
        super::mode(&layout.data, 0o700)?;
    }
    systemctl(scope, &["daemon-reload"])?;
    systemctl(scope, &["enable", UNIT]).map(drop)
}

pub fn unregister(scope: Scope) -> Result<(), String> {
    systemctl(scope, &["disable", UNIT])?;
    remove(&unit_file(scope)?)?;
    systemctl(scope, &["daemon-reload"]).map(drop)
}

pub fn start(scope: Scope) -> Result<(), String> {
    systemctl(scope, &["start", UNIT]).map(drop)
}

pub fn stop(scope: Scope) -> Result<(), String> {
    systemctl(scope, &["stop", UNIT]).map(drop)
}

pub fn state(scope: Scope) -> Result<State, String> {
    let installed = unit_file(scope)?.is_file();
    // It fails when the unit is not running, which is an answer.
    let running = installed && systemctl(scope, &["is-active", "--quiet", UNIT]).is_ok();
    Ok(State { installed, running })
}

pub fn where_to_look(_: &Layout) -> String {
    "See journalctl -u typesmith-server.".into()
}

pub fn note(scope: Scope) -> Option<&'static str> {
    (scope == Scope::User).then_some(
        "It runs while you are signed in. To keep it running after you sign out: loginctl enable-linger",
    )
}
