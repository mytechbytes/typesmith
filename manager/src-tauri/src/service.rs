//! A server on this computer: what state it is in, and installing, starting
//! and stopping it. All of it is done by the server program that comes with
//! the app, with its `service` commands, so that the terminal and the app do
//! the same things. Closing the app leaves the server running.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;
use serde_json::Value;

const PROGRAM: &str = if cfg!(windows) {
    "typesmith-server.exe"
} else {
    "typesmith-server"
};

/// What the screens show of this computer.
#[derive(Serialize)]
pub struct Here {
    /// The version that installing would install.
    version: String,
    system: Value,
    user: Value,
}

/// The server that came with the app, beside it. None in a build without one.
fn bundled() -> Option<PathBuf> {
    // For trying the app from source.
    #[cfg(debug_assertions)]
    if let Some(named) = std::env::var_os("TYPESMITH_SERVER") {
        return Some(named.into());
    }
    let beside = std::env::current_exe().ok()?.parent()?.join(PROGRAM);
    beside.is_file().then_some(beside)
}

fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    // Without this a console window flashes up on Windows.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    command
}

/// What the server printed, or why it failed.
fn run(program: &Path, words: &[OsString]) -> Result<String, String> {
    let output = command(program)
        .args(words)
        .output()
        .map_err(|e| format!("Cannot run the server: {e}"))?;
    match output.status.success() {
        true => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
        false => Err(String::from_utf8_lossy(&output.stderr).trim().to_owned()),
    }
}

/// None if this app came without a server.
#[tauri::command(async)]
pub fn this_computer() -> Result<Option<Here>, String> {
    let Some(program) = bundled() else {
        return Ok(None);
    };
    let status = |user: bool| -> Result<Value, String> {
        let mut words: Vec<OsString> = vec!["service".into(), "status".into(), "--json".into()];
        if user {
            words.push("--user".into());
        }
        serde_json::from_str(&run(&program, &words)?).map_err(|e| e.to_string())
    };
    let version = run(&program, &["--version".into()])?;
    Ok(Some(Here {
        version: version.split_whitespace().last().unwrap_or("").to_owned(),
        system: status(false)?,
        user: status(true)?,
    }))
}

/// What may be asked for, and the words that ask it.
fn words(
    action: &str,
    scope: &str,
    listen: Option<&str>,
    admin: Option<&str>,
) -> Result<Vec<OsString>, String> {
    if !["install", "start", "stop", "restart", "uninstall"].contains(&action) {
        return Err("That is not something the service does.".into());
    }
    let mut words: Vec<OsString> = vec!["service".into(), action.into()];
    match scope {
        "system" => {}
        "user" => words.push("--user".into()),
        _ => return Err("A service is for the computer or for a user.".into()),
    }
    // What is typed goes to a program run with an administrator's rights, so
    // only what an address or a user name can be is let through.
    let plain = |text: &str, more: &str| {
        !text.is_empty()
            && !text.starts_with('-')
            && text
                .chars()
                .all(|c| c.is_alphanumeric() || more.contains(c))
    };
    if let Some(listen) = listen {
        if !plain(listen, ".:[]") {
            return Err("The address is such as 127.0.0.1:8080.".into());
        }
        words.extend(["--listen".into(), listen.into()]);
    }
    if let Some(admin) = admin {
        if !plain(admin, "._-@") {
            return Err("A user name has letters, numbers and . _ - @.".into());
        }
        words.extend(["--admin".into(), admin.into()]);
    }
    Ok(words)
}

/// Asks the system for an administrator's rights, with its own dialog.
#[cfg(target_os = "macos")]
fn elevated(program: &Path, words: &[OsString]) -> Result<bool, String> {
    // Each word is quoted by AppleScript itself, never pasted into the script.
    let script = [
        "on run argv",
        "set line_ to \"\"",
        "repeat with word_ in argv",
        "set line_ to line_ & quoted form of word_ & \" \"",
        "end repeat",
        "do shell script line_ with prompt \"TypeSmith Server Manager wants to change the server on this computer.\" with administrator privileges",
        "end run",
    ];
    let mut osascript = Command::new("/usr/bin/osascript");
    for line in script {
        osascript.args(["-e", line]);
    }
    let output = osascript
        .arg(program)
        .args(words)
        .output()
        .map_err(|e| format!("Cannot ask for an administrator: {e}"))?;
    // -128 is the dialog being cancelled.
    if String::from_utf8_lossy(&output.stderr).contains("-128") {
        return Err("Cancelled.".into());
    }
    Ok(output.status.success())
}

#[cfg(target_os = "linux")]
fn elevated(program: &Path, words: &[OsString]) -> Result<bool, String> {
    let status = Command::new("pkexec")
        .arg(program)
        .args(words)
        .status()
        .map_err(|e| format!("Cannot ask for an administrator (is pkexec installed?): {e}"))?;
    // 126 is the dialog being dismissed, 127 not being allowed.
    match status.code() {
        Some(126) => Err("Cancelled.".into()),
        Some(127) => Err("An administrator's rights were not given.".into()),
        _ => Ok(status.success()),
    }
}

#[cfg(windows)]
fn elevated(program: &Path, words: &[OsString]) -> Result<bool, String> {
    let quoted: Vec<String> = words
        .iter()
        .map(|word| format!("\"{}\"", word.to_string_lossy()))
        .collect();
    // Given through the environment, so that nothing is pasted into the script.
    let script = "$p = Start-Process -FilePath $env:TS_PROGRAM -ArgumentList $env:TS_WORDS \
                  -Verb RunAs -Wait -PassThru -WindowStyle Hidden; exit $p.ExitCode";
    let status = command(Path::new("powershell"))
        .args(["-NoProfile", "-Command", script])
        .env("TS_PROGRAM", program)
        .env("TS_WORDS", quoted.join(" "))
        .status()
        .map_err(|e| format!("Cannot ask for an administrator: {e}"))?;
    Ok(status.success())
}

/// Installs, starts, stops, restarts or removes the service. A new admin's
/// password goes through a file only this user can read, never a command line.
#[tauri::command(async)]
pub fn change_service(
    action: String,
    scope: String,
    listen: Option<String>,
    admin: Option<String>,
    password: Option<String>,
) -> Result<(), String> {
    let program = bundled().ok_or("This app came without a server.")?;
    let mut words = words(&action, &scope, listen.as_deref(), admin.as_deref())?;
    // Made with permissions for this user alone, and removed when done.
    let private = tempfile::tempdir().map_err(|e| e.to_string())?;
    if let Some(password) = password {
        let file = private.path().join("password");
        std::fs::write(&file, password).map_err(|e| e.to_string())?;
        words.extend(["--password-file".into(), file.into_os_string()]);
    }
    if scope == "user" {
        return run(&program, &words).map(drop);
    }
    // An AppImage is mounted where only its user may look, so an administrator
    // is given a copy.
    let program = match std::env::var_os("APPIMAGE") {
        Some(_) => {
            let copy = private.path().join(PROGRAM);
            std::fs::copy(&program, &copy).map_err(|e| e.to_string())?;
            copy
        }
        None => program,
    };
    let report = private.path().join("report");
    words.extend(["--report".into(), report.clone().into_os_string()]);
    if elevated(&program, &words)? {
        return Ok(());
    }
    Err(std::fs::read_to_string(report).unwrap_or_else(|_| "It did not work.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_service_commands_are_run() {
        let asked = words("install", "user", Some("127.0.0.1:8080"), Some("admin")).unwrap();
        let asked: Vec<_> = asked.iter().map(|w| w.to_string_lossy()).collect();
        assert_eq!(
            asked.join(" "),
            "service install --user --listen 127.0.0.1:8080 --admin admin"
        );
        assert!(words("serve", "user", None, None).is_err());
        assert!(words("start", "everyone", None, None).is_err());
        for bad in ["--report", "a b", "x;rm", "$(id)", "\"q"] {
            assert!(
                words("install", "system", None, Some(bad)).is_err(),
                "{bad}"
            );
            assert!(
                words("install", "system", Some(bad), None).is_err(),
                "{bad}"
            );
        }
    }
}
