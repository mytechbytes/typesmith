//! A Windows service for the computer, or a task at sign-in for one user.
//!
//! Either way what is started is `service run`, which starts the server with its
//! output going to a file and starts it again if it stops by itself.

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

use windows_service::service::{
    ServiceAccess, ServiceControl, ServiceControlAccept, ServiceErrorControl, ServiceExitCode,
    ServiceInfo, ServiceStartType, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
use windows_service::{define_windows_service, service_dispatcher};

use super::{Layout, Scope, State, make, run_command};

const NAME: &str = "TypeSmithServer";
const SHOWN: &str = "TypeSmith Server";
const TASK: &str = "TypeSmith Server";
/// The limited account Windows keeps for services.
const ACCOUNT: &str = r"NT AUTHORITY\LocalService";

pub fn is_admin() -> bool {
    // Refused to anyone but an administrator.
    run_command("net", &["session"]).is_ok()
}

fn folder(variable: &str) -> Result<PathBuf, String> {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .ok_or(format!("{variable} is not set."))
}

pub fn layout(scope: Scope) -> Result<Layout, String> {
    let (programs, root) = match scope {
        Scope::System => (
            folder("ProgramFiles")?.join(SHOWN),
            folder("ProgramData")?.join(SHOWN),
        ),
        Scope::User => {
            let root = folder("LOCALAPPDATA")?.join(SHOWN);
            (root.join("bin"), root)
        }
    };
    Ok(Layout {
        program: programs.join("typesmith-server.exe"),
        config: root.join("config.toml"),
        data: root.join("data"),
        log: Some(root.join("log").join("server.log")),
    })
}

pub fn prepare(_: Scope) -> Result<(), String> {
    Ok(())
}

fn text(path: &Path) -> Result<&str, String> {
    path.to_str().ok_or("A path is not text.".into())
}

/// Only the system, administrators and the service's account may reach a
/// folder. `ProgramData` otherwise lets every user read what is made in it.
fn close(path: &Path) -> Result<(), String> {
    run_command(
        "icacls",
        &[
            text(path)?,
            "/inheritance:r",
            "/grant:r",
            "*S-1-5-18:(OI)(CI)F",
            "/grant:r",
            "*S-1-5-32-544:(OI)(CI)F",
            "/grant:r",
            "*S-1-5-19:(OI)(CI)M",
        ],
    )
    .map(drop)
}

fn run_words(layout: &Layout) -> Result<Vec<OsString>, String> {
    let log = layout.log.as_ref().ok_or("There is no log.")?;
    Ok(vec![
        "service".into(),
        "run".into(),
        "--config".into(),
        layout.config.clone().into(),
        "--log".into(),
        log.clone().into(),
    ])
}

fn manager(access: ServiceManagerAccess) -> Result<ServiceManager, String> {
    ServiceManager::local_computer(None::<&str>, access)
        .map_err(|e| format!("Cannot reach Windows services: {e}"))
}

pub fn register(scope: Scope, layout: &Layout) -> Result<(), String> {
    let logs = layout
        .log
        .as_ref()
        .and_then(|log| log.parent())
        .ok_or("There is no log folder.")?;
    make(logs)?;
    if scope == Scope::User {
        let task = format!(
            "conhost.exe --headless \"{}\" service run --config \"{}\" --log \"{}\"",
            text(&layout.program)?,
            text(&layout.config)?,
            text(layout.log.as_deref().ok_or("There is no log.")?)?,
        );
        return run_command(
            "schtasks",
            &[
                "/Create", "/F", "/SC", "ONLOGON", "/RL", "LIMITED", "/TN", TASK, "/TR", &task,
            ],
        )
        .map(drop);
    }
    close(&layout.data)?;
    close(logs)?;
    let manager = manager(ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE)?;
    let info = ServiceInfo {
        name: NAME.into(),
        display_name: SHOWN.into(),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: layout.program.clone(),
        launch_arguments: run_words(layout)?,
        dependencies: vec![],
        account_name: Some(ACCOUNT.into()),
        account_password: None,
    };
    let access = ServiceAccess::CHANGE_CONFIG;
    match manager.open_service(NAME, access) {
        Ok(service) => service.change_config(&info),
        Err(_) => manager.create_service(&info, access).map(drop),
    }
    .map_err(|e| format!("Cannot make the service: {e}"))
}

pub fn unregister(scope: Scope) -> Result<(), String> {
    if scope == Scope::User {
        return run_command("schtasks", &["/Delete", "/F", "/TN", TASK]).map(drop);
    }
    manager(ServiceManagerAccess::CONNECT)?
        .open_service(NAME, ServiceAccess::DELETE)
        .and_then(|service| service.delete())
        .map_err(|e| format!("Cannot remove the service: {e}"))
}

fn query() -> Result<Option<ServiceState>, String> {
    let manager = manager(ServiceManagerAccess::CONNECT)?;
    match manager.open_service(NAME, ServiceAccess::QUERY_STATUS) {
        Ok(service) => service
            .query_status()
            .map(|status| Some(status.current_state))
            .map_err(|e| format!("Cannot ask the service: {e}")),
        Err(_) => Ok(None),
    }
}

fn wait_for(wanted: ServiceState) -> Result<(), String> {
    for _ in 0..60 {
        if query()? == Some(wanted) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err("The service is taking too long.".into())
}

pub fn start(scope: Scope) -> Result<(), String> {
    if scope == Scope::User {
        return run_command("schtasks", &["/Run", "/TN", TASK]).map(drop);
    }
    manager(ServiceManagerAccess::CONNECT)?
        .open_service(NAME, ServiceAccess::START)
        .and_then(|service| service.start::<OsString>(&[]))
        .map_err(|e| format!("Cannot start the service: {e}"))?;
    wait_for(ServiceState::Running)
}

pub fn stop(scope: Scope) -> Result<(), String> {
    if scope == Scope::User {
        // Ending the task ends what it started.
        return run_command("schtasks", &["/End", "/TN", TASK]).map(drop);
    }
    manager(ServiceManagerAccess::CONNECT)?
        .open_service(NAME, ServiceAccess::STOP)
        .and_then(|service| service.stop())
        .map_err(|e| format!("Cannot stop the service: {e}"))?;
    wait_for(ServiceState::Stopped)
}

pub fn state(scope: Scope) -> Result<State, String> {
    if scope == Scope::User {
        // The state's name is in the system's language, so ask for the number.
        let script = format!("[int](Get-ScheduledTask -TaskName '{TASK}' -ErrorAction Stop).State");
        let found = run_command("powershell", &["-NoProfile", "-Command", &script]);
        return Ok(State {
            installed: found.is_ok(),
            running: found.is_ok_and(|state| state.trim() == "4"),
        });
    }
    let found = query()?;
    Ok(State {
        installed: found.is_some(),
        running: found == Some(ServiceState::Running),
    })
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

/// What `service run` was given, kept for the function Windows calls.
static ASKED: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();

define_windows_service!(entry, service_main);

/// The server, with what it prints added to the log.
fn serve(config: &Path, log: &Path) -> Result<Child, String> {
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .map_err(|e| format!("Cannot write {}: {e}", log.display()))?;
    let errors = file.try_clone().map_err(|e| e.to_string())?;
    Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .arg("serve")
        .arg("--config")
        .arg(config)
        .stdin(Stdio::null())
        .stdout(file)
        .stderr(errors)
        .spawn()
        .map_err(|e| format!("Cannot start the server: {e}"))
}

/// Keeps a server running until told to stop. Jobs cut off by stopping are
/// queued again when it next starts.
fn keep_serving(config: &Path, log: &Path, stop: &Receiver<()>) -> Result<(), String> {
    let mut server = serve(config, log)?;
    loop {
        match stop.recv_timeout(Duration::from_secs(2)) {
            Err(RecvTimeoutError::Timeout) => {
                if server.try_wait().map_err(|e| e.to_string())?.is_some() {
                    server = serve(config, log)?;
                }
            }
            _ => {
                let _ = server.kill();
                let _ = server.wait();
                return Ok(());
            }
        }
    }
}

fn service_main(_: Vec<OsString>) {
    let Some((config, log)) = ASKED.get() else {
        return;
    };
    let (tell, stop) = channel();
    let handler = service_control_handler::register(NAME, move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            let _ = tell.send(());
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    });
    let Ok(handler) = handler else {
        return;
    };
    let report = |state: ServiceState, code: u32| {
        let accepts = match state {
            ServiceState::Running => ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
            _ => ServiceControlAccept::empty(),
        };
        let _ = handler.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: accepts,
            exit_code: ServiceExitCode::Win32(code),
            checkpoint: 0,
            wait_hint: Duration::from_secs(10),
            process_id: None,
        });
    };
    report(ServiceState::Running, 0);
    let ended = keep_serving(config, log, &stop);
    report(ServiceState::Stopped, u32::from(ended.is_err()));
}

/// What the service or the task starts.
pub fn run(config: PathBuf, log: PathBuf) -> Result<(), String> {
    let _ = ASKED.set((config.clone(), log.clone()));
    // Refused when Windows services did not start this, as for a task.
    if service_dispatcher::start(NAME, entry).is_ok() {
        return Ok(());
    }
    let (_keep, stop) = channel::<()>();
    keep_serving(&config, &log, &stop)
}
