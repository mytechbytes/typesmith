#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Manager, State, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
use typesmith_engine::{Diagnostic, Document, Edit, Page, Renderer};

struct Session {
    document: Document,
    path: Option<PathBuf>,
}

/// The document and renderer are locked separately so that typing is not
/// blocked while a page is being laid out.
struct App {
    session: Mutex<Session>,
    renderer: Mutex<Renderer>,
}

#[derive(Serialize)]
struct Snapshot {
    name: String,
    text: String,
    dirty: bool,
    cursor: Option<usize>,
}

fn snapshot(session: &Session, cursor: Option<usize>) -> Snapshot {
    let name = session
        .path
        .as_deref()
        .and_then(Path::file_name)
        .map_or_else(
            || "untitle-01.typ".into(),
            |n| n.to_string_lossy().into_owned(),
        );
    Snapshot {
        name,
        text: session.document.text().to_owned(),
        dirty: session.document.is_dirty(),
        cursor,
    }
}

/// Writes through a temporary file so a failed save keeps the old content.
fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".saving");
    let temporary = PathBuf::from(temporary);
    let result = std::fs::File::create_new(&temporary)
        .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
        .and_then(|()| std::fs::rename(&temporary, path));
    result.map_err(|error| {
        if error.kind() != std::io::ErrorKind::AlreadyExists {
            let _ = std::fs::remove_file(&temporary);
        }
        format!("Could not save {}: {error}", path.display())
    })
}

fn load(app: &App, path: PathBuf) -> Result<Snapshot, String> {
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("Could not open {}: {error}", path.display()))?;
    app.renderer
        .lock()
        .unwrap()
        .set_root(path.parent().map(Path::to_owned));
    let mut session = app.session.lock().unwrap();
    *session = Session {
        document: Document::new(text),
        path: Some(path),
    };
    Ok(snapshot(&session, Some(0)))
}

fn may_discard(handle: &AppHandle, app: &App) -> bool {
    !app.session.lock().unwrap().document.is_dirty()
        || handle
            .dialog()
            .message("This document has unsaved changes.")
            .title("Discard changes?")
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Discard".into(),
                "Cancel".into(),
            ))
            .blocking_show()
}

#[tauri::command]
fn current(app: State<App>) -> Snapshot {
    snapshot(&app.session.lock().unwrap(), None)
}

#[tauri::command]
async fn new_document(handle: AppHandle, app: State<'_, App>) -> Result<Option<Snapshot>, String> {
    if !may_discard(&handle, &app) {
        return Ok(None);
    }
    app.renderer.lock().unwrap().set_root(None);
    let mut session = app.session.lock().unwrap();
    *session = Session {
        document: Document::new(String::new()),
        path: None,
    };
    Ok(Some(snapshot(&session, Some(0))))
}

#[tauri::command]
async fn open_document(handle: AppHandle, app: State<'_, App>) -> Result<Option<Snapshot>, String> {
    if !may_discard(&handle, &app) {
        return Ok(None);
    }
    let Some(file) = handle
        .dialog()
        .file()
        .add_filter("Typst", &["typ"])
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|e| e.to_string())?;
    load(&app, path).map(Some)
}

#[tauri::command]
async fn save_document(handle: AppHandle, app: State<'_, App>) -> Result<Option<Snapshot>, String> {
    let existing = app.session.lock().unwrap().path.clone();
    let path = match existing {
        Some(path) => path,
        None => {
            let dialog = handle.dialog().file().add_filter("Typst", &["typ"]);
            let Some(file) = dialog.set_file_name("untitle-01.typ").blocking_save_file() else {
                return Ok(None);
            };
            file.into_path().map_err(|e| e.to_string())?
        }
    };
    app.renderer
        .lock()
        .unwrap()
        .set_root(path.parent().map(Path::to_owned));
    let mut session = app.session.lock().unwrap();
    write(&path, session.document.text().as_bytes())?;
    session.document.mark_saved();
    session.path = Some(path);
    Ok(Some(snapshot(&session, None)))
}

#[tauri::command]
async fn export_pdf(handle: AppHandle, app: State<'_, App>) -> Result<Option<Snapshot>, String> {
    let dialog = handle.dialog().file().add_filter("PDF", &["pdf"]);
    let Some(file) = dialog.set_file_name("document.pdf").blocking_save_file() else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|e| e.to_string())?;
    let text = app.session.lock().unwrap().document.text().to_owned();
    let pdf = app.renderer.lock().unwrap().pdf(&text).map_err(|errors| {
        let first = errors
            .first()
            .map_or("unknown error", |e| e.message.as_str());
        format!("Could not export: {first}")
    })?;
    write(&path, &pdf)?;
    Ok(None)
}

#[tauri::command]
fn apply(app: State<App>, edit: Edit) -> Result<Snapshot, String> {
    let mut session = app.session.lock().unwrap();
    let cursor = session
        .document
        .apply(&edit)
        .map_err(|_| "That part of the document is code. Edit it in Source view.".to_owned())?;
    Ok(snapshot(&session, Some(cursor)))
}

#[tauri::command]
fn set_text(app: State<App>, text: String) -> Snapshot {
    let mut session = app.session.lock().unwrap();
    session.document.set_text(&text);
    snapshot(&session, None)
}

#[tauri::command]
fn undo(app: State<App>) -> Snapshot {
    let mut session = app.session.lock().unwrap();
    let cursor = session.document.undo();
    snapshot(&session, cursor)
}

#[tauri::command]
fn redo(app: State<App>) -> Snapshot {
    let mut session = app.session.lock().unwrap();
    let cursor = session.document.redo();
    snapshot(&session, cursor)
}

#[derive(Serialize)]
struct Rendered {
    pages: Option<Vec<PageUpdate>>,
    diagnostics: Vec<Diagnostic>,
}

#[derive(Serialize)]
struct PageUpdate {
    width: f64,
    height: f64,
    hash: String,
    /// Omitted when the interface already holds this picture.
    svg: Option<String>,
    glyphs: Vec<typesmith_engine::Glyph>,
}

#[tauri::command]
async fn render(app: State<'_, App>, known: Vec<String>) -> Result<Rendered, String> {
    let text = app.session.lock().unwrap().document.text().to_owned();
    let (pages, diagnostics) = app.renderer.lock().unwrap().render(&text);
    let update = |page: Page| PageUpdate {
        width: page.width,
        height: page.height,
        svg: (!known.contains(&page.hash)).then_some(page.svg),
        hash: page.hash,
        glyphs: page.glyphs,
    };
    Ok(Rendered {
        pages: pages.map(|p| p.into_iter().map(update).collect()),
        diagnostics,
    })
}

/// Logs edit-to-screen time for the Phase 0 performance target.
#[tauri::command]
fn report_refresh(ms: u32, pages: u32) {
    if cfg!(debug_assertions) {
        println!("refresh {ms} ms, {pages} pages");
    }
}

fn menu(handle: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    // Quit closes the window so unsaved changes are checked. Undo and redo are
    // left out of the menu so the document handles those keys.
    let quit = MenuItem::with_id(
        handle,
        "quit",
        "Quit TypeSmith Studio",
        true,
        Some("CmdOrCtrl+Q"),
    )?;
    let app = Submenu::with_items(handle, "TypeSmith Studio", true, &[&quit])?;
    let edit = Submenu::with_items(
        handle,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::cut(handle, None)?,
            &PredefinedMenuItem::copy(handle, None)?,
            &PredefinedMenuItem::paste(handle, None)?,
            &PredefinedMenuItem::select_all(handle, None)?,
        ],
    )?;
    Menu::with_items(handle, &[&app, &edit])
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(App {
            session: Mutex::new(Session {
                document: Document::new(String::new()),
                path: None,
            }),
            renderer: Mutex::new(Renderer::new()),
        })
        .invoke_handler(tauri::generate_handler![
            current,
            new_document,
            open_document,
            save_document,
            export_pdf,
            apply,
            set_text,
            undo,
            redo,
            render,
            report_refresh
        ])
        .menu(menu)
        .on_menu_event(|handle, event| {
            if event.id() == "quit"
                && let Some(window) = handle.get_webview_window("main")
            {
                let _ = window.close();
            }
        })
        .setup(|app| {
            if let Some(path) = std::env::args_os().nth(1) {
                load(app.state::<App>().inner(), PathBuf::from(path))?;
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            let WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            if !window
                .state::<App>()
                .session
                .lock()
                .unwrap()
                .document
                .is_dirty()
            {
                return;
            }
            api.prevent_close();
            let window = window.clone();
            window
                .dialog()
                .message("This document has unsaved changes.")
                .title("Discard changes?")
                .buttons(MessageDialogButtons::OkCancelCustom(
                    "Discard".into(),
                    "Cancel".into(),
                ))
                .show({
                    let window = window.clone();
                    move |discard| {
                        if discard {
                            let _ = window.destroy();
                        }
                    }
                });
        })
        .run(tauri::generate_context!())
        .expect("failed to start TypeSmith Studio");
}
