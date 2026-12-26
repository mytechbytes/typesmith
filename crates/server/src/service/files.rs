//! The text of the files that describe a service to the system. Kept apart from
//! the commands that use them, so that every system's can be tested anywhere.

use std::path::Path;

/// The unit for the whole computer, as it ships for installing by hand.
const SYSTEM_UNIT: &str = include_str!("../../../../deploy/typesmith-server.service");

/// A path as `systemd` reads it in a command: quoted, and `%` not a specifier.
fn unit_word(path: &Path) -> String {
    let text = path.display().to_string();
    let text = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{}\"", text.replace('%', "%%").replace('$', "$$"))
}

/// The shipped unit, starting this program with these settings.
pub fn system_unit(program: &Path, config: &Path) -> String {
    let start = format!(
        "ExecStart={} serve --config {}",
        unit_word(program),
        unit_word(config)
    );
    let mut unit = String::new();
    for line in SYSTEM_UNIT.lines() {
        // The comments are the steps for doing this by hand.
        if line.starts_with('#') && unit.is_empty() {
            continue;
        }
        match line.starts_with("ExecStart=") {
            true => unit.push_str(&start),
            false => unit.push_str(line),
        }
        unit.push('\n');
    }
    unit
}

/// A user's own unit. The sandboxing above needs rights a user's manager does
/// not have, and the server already runs as that user.
pub fn user_unit(program: &Path, config: &Path) -> String {
    format!(
        "[Unit]\n\
         Description=TypeSmith Server\n\
         \n\
         [Service]\n\
         ExecStart={} serve --config {}\n\
         Restart=on-failure\n\
         RestartSec=2\n\
         NoNewPrivileges=true\n\
         UMask=0077\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        unit_word(program),
        unit_word(config)
    )
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// What `launchd` is given. `user` is the account a whole-computer service runs
/// as.
pub fn plist(label: &str, program: &Path, config: &Path, log: &Path, user: Option<&str>) -> String {
    let text = |path: &Path| xml(&path.display().to_string());
    let account = user.map_or(String::new(), |name| {
        format!(
            "  <key>UserName</key><string>{0}</string>\n  \
             <key>GroupName</key><string>{0}</string>\n",
            xml(name)
        )
    });
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n  \
         <key>Label</key><string>{label}</string>\n  \
         <key>ProgramArguments</key>\n  \
         <array>\n    \
         <string>{program}</string>\n    \
         <string>serve</string>\n    \
         <string>--config</string>\n    \
         <string>{config}</string>\n  \
         </array>\n\
         {account}  \
         <key>RunAtLoad</key><true/>\n  \
         <key>KeepAlive</key>\n  \
         <dict><key>SuccessfulExit</key><false/></dict>\n  \
         <key>StandardOutPath</key><string>{log}</string>\n  \
         <key>StandardErrorPath</key><string>{log}</string>\n  \
         <key>Umask</key><integer>63</integer>\n\
         </dict>\n\
         </plist>\n",
        label = xml(label),
        program = text(program),
        config = text(config),
        log = text(log),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_unit_starts_the_installed_program() {
        let unit = system_unit(
            Path::new("/usr/local/bin/typesmith-server"),
            Path::new("/etc/type smith/100%.toml"),
        );
        assert!(unit.starts_with("[Unit]\n"), "{unit}");
        assert!(unit.contains(
            "ExecStart=\"/usr/local/bin/typesmith-server\" serve --config \"/etc/type smith/100%%.toml\"\n"
        ));
        assert!(unit.contains("User=typesmith\n"));
        assert!(unit.contains("ProtectSystem=strict\n"));
        assert_eq!(unit.matches("ExecStart=").count(), 1);
    }

    #[test]
    fn a_users_unit_asks_for_no_account() {
        let unit = user_unit(Path::new("/home/a/bin/s"), Path::new("/home/a/config.toml"));
        assert!(!unit.contains("User="));
        assert!(unit.contains("WantedBy=default.target"));
    }

    #[test]
    fn a_property_list_escapes_what_it_holds() {
        let list = plist(
            "org.typesmith.server",
            Path::new("/A & B/<s>"),
            Path::new("/c.toml"),
            Path::new("/l.log"),
            Some("_typesmith"),
        );
        assert!(list.contains("<string>/A &amp; B/&lt;s&gt;</string>"));
        assert!(list.contains("<key>UserName</key><string>_typesmith</string>"));
        let own = plist("x", Path::new("/s"), Path::new("/c"), Path::new("/l"), None);
        assert!(!own.contains("UserName"));
    }
}
