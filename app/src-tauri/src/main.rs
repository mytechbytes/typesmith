#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod blocks;
mod changes;
mod comments;
mod connections;
mod data;
mod datasets;
mod menu;
mod output;
mod package;
mod packages;
mod proofing;
mod publish;
mod sources;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_dialog::{
    DialogExt, FileDialogBuilder, MessageDialogBuilder, MessageDialogButtons, MessageDialogResult,
};
use typesmith_engine::{
    Block, Component, ComponentOp, Diagnostic, Edit, FontFamily, FormatOp, Glyph, HeaderOp,
    Heading, Inline, InlineOp, Named, Page, PageSetup, ParagraphOp, PictureOp, PlacedCell,
    PlacedMark, PlacedPicture, PlacedShape, Properties, Query, Region, Renderer, Reviewer,
    StyleInfo, StyleOp, Styles, TableClip, TableOp, TableState, component_at, find, inline_at,
    outline, paragraph_styles, properties, section_at, style_list, styles_of, symbols, table_at,
    table_copy,
};
use typesmith_workspace::{Error, Workspace, add_asset};

/// The workspace and renderer are locked separately so that typing is not
/// blocked while a page is being laid out.
struct App {
    workspace: Mutex<Workspace>,
    renderer: Mutex<Renderer>,
}

/// The app's own folder.
struct Data(Option<PathBuf>);

#[derive(Serialize)]
struct TabInfo {
    id: u32,
    name: String,
    path: Option<String>,
    dirty: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Open {
    id: u32,
    text: String,
    cursor: Option<usize>,
    anchor: Option<usize>,
    line_ending: &'static str,
    outline: Vec<Heading>,
    properties: Properties,
    headers: Headers,
}

#[derive(Serialize)]
struct Snapshot {
    tabs: Vec<TabInfo>,
    document: Option<Open>,
    recent: Vec<String>,
}

/// The headers and footers, and where each section leaves room for them.
#[derive(Serialize)]
struct Headers {
    regions: Vec<Region>,
    sections: Vec<Margins>,
}

/// Margins in centimetres, when the document sets them.
#[derive(Serialize)]
struct Margins {
    top: Option<f64>,
    bottom: Option<f64>,
    left: Option<f64>,
    right: Option<f64>,
}

fn headers(text: &str) -> Headers {
    let sections = (0..=section_at(text, text.len()))
        .map(|section| {
            let setup = typesmith_engine::page_setup(text, section).unwrap_or_default();
            Margins {
                top: setup.top,
                bottom: setup.bottom,
                left: setup.left,
                right: setup.right,
            }
        })
        .collect();
    Headers {
        regions: typesmith_engine::regions(text),
        sections,
    }
}

fn snapshot(workspace: &Workspace, cursor: Option<usize>) -> Snapshot {
    let shown = |path: &Path| path.to_string_lossy().into_owned();
    let tabs = workspace
        .tabs()
        .iter()
        .map(|tab| TabInfo {
            id: tab.id,
            name: tab.name(),
            path: tab.path().map(shown),
            dirty: tab.document.is_dirty(),
        })
        .collect();
    let document = workspace.active().and_then(|id| {
        let document = &workspace.tab(id).ok()?.document;
        Some(Open {
            id,
            text: document.text().to_owned(),
            cursor,
            anchor: None,
            line_ending: document.line_ending(),
            outline: outline(document.text()),
            properties: properties(document.text()),
            headers: headers(document.text()),
        })
    });
    Snapshot {
        tabs,
        document,
        recent: workspace.recent().iter().map(|p| shown(p)).collect(),
    }
}

/// Dialogs are attached to the main window so they cannot be lost behind it.
fn files(handle: &AppHandle) -> FileDialogBuilder<tauri::Wry> {
    let dialog = handle.dialog().file();
    match handle.get_webview_window("main") {
        Some(window) => dialog.set_parent(&window),
        None => dialog,
    }
}

fn ask(handle: &AppHandle, title: &str, text: String) -> MessageDialogBuilder<tauri::Wry> {
    let dialog = handle.dialog().message(text).title(title);
    match handle.get_webview_window("main") {
        Some(window) => dialog.parent(&window),
        None => dialog,
    }
}

fn current(app: &App, cursor: Option<usize>) -> Snapshot {
    snapshot(&app.workspace.lock().unwrap(), cursor)
}

/// Where the file dialogs start: `Documents/TypeSmith Studio`.
fn home(handle: &AppHandle) -> Option<PathBuf> {
    let folder = handle.path().document_dir().ok()?.join("TypeSmith Studio");
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
}

/// Saves a tab, asking for a location if needed. `false` means cancelled.
fn save_tab(handle: &AppHandle, id: u32, choose: bool) -> Result<bool, String> {
    let app = handle.state::<App>();
    let (name, existing) = {
        let workspace = app.workspace.lock().unwrap();
        let tab = workspace.tab(id).map_err(|e| e.to_string())?;
        (tab.name(), tab.path().map(Path::to_owned))
    };
    let chosen = if choose || existing.is_none() {
        let mut dialog = files(handle)
            .add_filter("Typst", &["typ"])
            .set_file_name(&name);
        if let Some(folder) = existing
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_owned)
            .or_else(|| home(handle))
        {
            dialog = dialog.set_directory(folder);
        }
        let Some(file) = dialog.blocking_save_file() else {
            return Ok(false);
        };
        Some(file.into_path().map_err(|e| e.to_string())?)
    } else {
        None
    };
    let save = |overwrite| {
        app.workspace
            .lock()
            .unwrap()
            .save(id, chosen.as_deref(), overwrite)
    };
    let before = existing.as_deref().and_then(Path::parent);
    match save(false) {
        Ok(()) => {
            if let Some(file) = &chosen {
                data::carry(&app, id, before, file);
            }
            package::keep(handle, id)?;
            Ok(true)
        }
        Err(Error::ChangedOnDisk) => {
            let text =
                format!("“{name}” was changed by another program. Replace it with this version?");
            let overwrite = ask(handle, "File changed", text)
                .buttons(MessageDialogButtons::OkCancelCustom(
                    "Replace".into(),
                    "Cancel".into(),
                ))
                .blocking_show();
            if overwrite {
                save(true).map_err(|e| e.to_string())?;
                package::keep(handle, id)?;
            }
            Ok(overwrite)
        }
        Err(error) => Err(error.to_string()),
    }
}

/// Closes a tab after offering to save it. `false` means cancelled.
fn close_tab(handle: &AppHandle, id: u32) -> Result<bool, String> {
    let app = handle.state::<App>();
    let (name, dirty) = {
        let workspace = app.workspace.lock().unwrap();
        let tab = workspace.tab(id).map_err(|e| e.to_string())?;
        (tab.name(), tab.document.is_dirty())
    };
    if dirty {
        let answer = ask(
            handle,
            "Unsaved changes",
            format!("Save the changes to “{name}”?"),
        )
        .buttons(MessageDialogButtons::YesNoCancelCustom(
            "Save".into(),
            "Discard".into(),
            "Cancel".into(),
        ))
        .blocking_show_with_result();
        let save = match answer {
            MessageDialogResult::Yes => true,
            MessageDialogResult::No => false,
            MessageDialogResult::Custom(label) if label == "Save" => true,
            MessageDialogResult::Custom(label) if label == "Discard" => false,
            _ => return Ok(false),
        };
        if save && !save_tab(handle, id, false)? {
            return Ok(false);
        }
    }
    app.workspace
        .lock()
        .unwrap()
        .close(id)
        .map_err(|e| e.to_string())?;
    Ok(true)
}

fn tab_ids(app: &App, keep: impl Fn(u32, bool) -> bool) -> Vec<u32> {
    let workspace = app.workspace.lock().unwrap();
    workspace
        .tabs()
        .iter()
        .filter(|t| keep(t.id, t.document.is_dirty()))
        .map(|t| t.id)
        .collect()
}

#[tauri::command]
fn state(app: State<App>) -> Snapshot {
    current(&app, None)
}

#[tauri::command]
fn new_tab(app: State<App>) -> Snapshot {
    app.workspace.lock().unwrap().new_tab();
    current(&app, Some(0))
}

#[tauri::command]
fn activate(app: State<App>, id: u32) -> Result<Snapshot, String> {
    app.workspace
        .lock()
        .unwrap()
        .activate(id)
        .map_err(|e| e.to_string())?;
    Ok(current(&app, None))
}

/// Opens the given file, or the files chosen in a dialog.
#[tauri::command]
async fn open(handle: AppHandle, path: Option<String>) -> Result<Snapshot, String> {
    let paths = match path {
        Some(path) => vec![PathBuf::from(path)],
        None => {
            let mut dialog =
                files(&handle).add_filter("Typst and report files", &["typ", package::EXTENSION]);
            if let Some(folder) = home(&handle) {
                dialog = dialog.set_directory(folder);
            }
            let chosen = dialog.blocking_pick_files().unwrap_or_default();
            chosen
                .into_iter()
                .filter_map(|f| f.into_path().ok())
                .collect()
        }
    };
    let app = handle.state::<App>();
    for path in paths {
        open_file(&handle, &path)?;
    }
    Ok(current(&app, None))
}

/// Opens a document, or a report file through the folder it is unpacked to.
fn open_file(handle: &AppHandle, path: &Path) -> Result<(), String> {
    let app = handle.state::<App>();
    let report = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(package::EXTENSION));
    let path = if report {
        let data = handle
            .state::<Data>()
            .0
            .clone()
            .ok_or("There is nowhere to open it.")?;
        let open: Vec<PathBuf> = {
            let workspace = app.workspace.lock().unwrap();
            let tabs = workspace.tabs().iter();
            tabs.filter_map(|t| t.path().map(Path::to_owned)).collect()
        };
        package::open(&data, path, &open)?
    } else {
        path.to_owned()
    };
    if let Some(folder) = path.parent() {
        // A block that cannot be copied leaves the copy the document has.
        let _ = blocks::update(handle, folder);
    }
    app.workspace
        .lock()
        .unwrap()
        .open(&path)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn save(handle: AppHandle, id: u32, choose: bool) -> Result<Snapshot, String> {
    save_tab(&handle, id, choose)?;
    Ok(current(&handle.state::<App>(), None))
}

#[tauri::command]
async fn save_all(handle: AppHandle) -> Result<Snapshot, String> {
    let app = handle.state::<App>();
    for id in tab_ids(&app, |_, dirty| dirty) {
        if !save_tab(&handle, id, false)? {
            break;
        }
    }
    Ok(current(&app, None))
}

/// Closes one tab, every tab but one, or all tabs.
#[tauri::command]
async fn close(handle: AppHandle, id: u32, which: String) -> Result<Snapshot, String> {
    let app = handle.state::<App>();
    let ids = match which.as_str() {
        "one" => vec![id],
        "others" => tab_ids(&app, |other, _| other != id),
        _ => tab_ids(&app, |_, _| true),
    };
    for id in ids {
        if !close_tab(&handle, id)? {
            break;
        }
    }
    Ok(current(&app, None))
}

#[tauri::command]
fn apply(app: State<App>, id: u32, edit: Edit, by: Reviewer) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    tab.document.set_reviewer(by);
    let cursor = tab
        .document
        .apply(&edit)
        .map_err(|_| "That part of the document is code. Edit it in Source view.".to_owned())?;
    let cursor = data::bind_typed(tab, &edit, cursor);
    Ok(snapshot(&workspace, Some(cursor)))
}

/// The formatted content of a selection, for the clipboard.
#[tauri::command]
fn fragment(app: State<App>, id: u32, from: usize, to: usize) -> Result<Vec<Block>, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    Ok(typesmith_engine::fragment(tab.document.text(), from, to))
}

/// Changes character formatting and keeps the text selected.
#[tauri::command]
fn format(
    app: State<App>,
    id: u32,
    from: usize,
    to: usize,
    op: FormatOp,
) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    let (from, to) = tab
        .document
        .format(from, to, &op)
        .map_err(|_| "That formatting cannot be applied here. Use Source view.".to_owned())?;
    let mut next = snapshot(&workspace, Some(to));
    if let Some(document) = &mut next.document {
        document.anchor = Some(from);
    }
    Ok(next)
}

#[tauri::command]
fn format_state(app: State<App>, id: u32, from: usize, to: usize) -> Result<Styles, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    Ok(styles_of(tab.document.text(), from, to))
}

/// Changes paragraph settings or lists and keeps the selection.
#[tauri::command]
fn paragraph(
    app: State<App>,
    id: u32,
    from: usize,
    to: usize,
    op: ParagraphOp,
) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    let (from, to) = tab
        .document
        .paragraph(from, to, &op)
        .map_err(|_| "That cannot be applied here. Use Source view.".to_owned())?;
    let mut next = snapshot(&workspace, Some(to));
    if let Some(document) = &mut next.document {
        document.anchor = Some(from);
    }
    Ok(next)
}

#[tauri::command]
fn paragraph_state(app: State<App>, id: u32, from: usize, to: usize) -> Result<Styles, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    Ok(paragraph_styles(tab.document.text(), from, to))
}

/// The component at `at`, for the inspector.
#[derive(Serialize)]
struct ComponentState {
    from: usize,
    component: Component,
}

#[tauri::command]
fn table_state(app: State<App>, id: u32, at: usize) -> Result<Option<TableState>, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    Ok(table_at(tab.document.text(), at))
}

#[tauri::command]
fn table(app: State<App>, id: u32, mut op: TableOp) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    data::prepare(tab, &mut op)?;
    let (from, to) = tab
        .document
        .table(&op)
        .map_err(|_| "The table cannot be changed like that.".to_owned())?;
    let mut next = snapshot(&workspace, Some(to));
    if let Some(document) = &mut next.document {
        document.anchor = (from != to).then_some(from);
    }
    Ok(next)
}

#[tauri::command]
fn copy_cells(app: State<App>, id: u32, at: usize, to: usize) -> Result<Option<TableClip>, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    Ok(table_copy(tab.document.text(), at, to))
}

#[tauri::command]
fn component_state(app: State<App>, id: u32, at: usize) -> Result<Option<ComponentState>, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    let found = component_at(tab.document.text(), at);
    Ok(found.map(|(from, component)| ComponentState { from, component }))
}

#[tauri::command]
fn component(app: State<App>, id: u32, op: ComponentOp) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    let (from, to) = tab
        .document
        .component(&op)
        .map_err(|_| "That component cannot go or be changed here.".to_owned())?;
    let mut next = snapshot(&workspace, Some(to));
    if let Some(document) = &mut next.document {
        document.anchor = (from != to).then_some(from);
    }
    Ok(next)
}

/// The link, badge or indicator at `at`, for the inspector.
#[derive(Serialize)]
struct InlineState {
    from: usize,
    item: Inline,
}

#[tauri::command]
fn inline_state(app: State<App>, id: u32, at: usize) -> Result<Option<InlineState>, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    let found = inline_at(tab.document.text(), at);
    Ok(found.map(|(from, _, item)| InlineState { from, item }))
}

#[tauri::command]
fn inline(app: State<App>, id: u32, op: InlineOp) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    let (from, to) = tab
        .document
        .inline(&op)
        .map_err(|_| "That cannot go or be changed here.".to_owned())?;
    let mut next = snapshot(&workspace, Some(to));
    if let Some(document) = &mut next.document {
        document.anchor = (from != to).then_some(from);
    }
    Ok(next)
}

#[tauri::command]
async fn symbol_list(emoji: bool) -> Vec<Named> {
    symbols(emoji)
}

#[tauri::command]
fn style(
    app: State<App>,
    id: u32,
    from: usize,
    to: usize,
    op: StyleOp,
) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    let (from, to) = tab.document.style(from, to, &op).map_err(|_| {
        "That style cannot be applied here. Use another name, or Source view.".to_owned()
    })?;
    let mut next = snapshot(&workspace, Some(to));
    if let Some(document) = &mut next.document {
        document.anchor = Some(from);
    }
    Ok(next)
}

#[tauri::command]
fn styles(app: State<App>, id: u32) -> Result<Vec<StyleInfo>, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    Ok(style_list(tab.document.text()))
}

#[tauri::command]
fn find_text(app: State<App>, id: u32, query: Query) -> Result<Vec<(usize, usize)>, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    find(tab.document.text(), &query)
}

#[derive(Serialize)]
struct ReplaceResult {
    snapshot: Snapshot,
    count: usize,
    skipped: usize,
}

#[tauri::command]
fn replace_text(
    app: State<App>,
    id: u32,
    query: Query,
    with: String,
    only: Option<usize>,
    by: Reviewer,
) -> Result<ReplaceResult, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    tab.document.set_reviewer(by);
    let done = tab.document.replace_matches(&query, &with, only)?;
    Ok(ReplaceResult {
        snapshot: snapshot(&workspace, done.cursor),
        count: done.count,
        skipped: done.skipped,
    })
}

#[tauri::command]
async fn fonts(app: State<'_, App>) -> Result<Vec<FontFamily>, String> {
    Ok(app.renderer.lock().unwrap().fonts())
}

/// Takes the Source view's text, which uses `\n` line endings.
#[tauri::command]
fn set_source(app: State<App>, id: u32, text: String) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    workspace
        .tab_mut(id)
        .map_err(|e| e.to_string())?
        .document
        .set_normalized(&text);
    Ok(snapshot(&workspace, None))
}

#[tauri::command]
fn history(app: State<App>, id: u32, redo: bool) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let document = &mut workspace.tab_mut(id).map_err(|e| e.to_string())?.document;
    let cursor = if redo {
        document.redo()
    } else {
        document.undo()
    };
    Ok(snapshot(&workspace, cursor))
}

/// Changes title and author, moving the cursor with the text around it.
#[tauri::command]
fn set_properties(
    app: State<App>,
    id: u32,
    properties: Properties,
    cursor: usize,
) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let document = &mut workspace.tab_mut(id).map_err(|e| e.to_string())?.document;
    let before = document.text().to_owned();
    document
        .set_properties(&properties)
        .map_err(|_| "That property is computed by code. Edit it in Source view.".to_owned())?;
    let moved = moved(&before, document.text(), cursor);
    Ok(snapshot(&workspace, Some(moved)))
}

/// Where the cursor belongs after a change elsewhere: text before the change
/// keeps its offset, text after it shifts.
fn moved(before: &str, after: &str, cursor: usize) -> usize {
    // Text before the change keeps its offset; text after it shifts.
    let unchanged = before
        .bytes()
        .zip(after.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let mut moved = if cursor <= unchanged {
        cursor
    } else {
        (cursor + after.len())
            .saturating_sub(before.len())
            .min(after.len())
    };
    while !after.is_char_boundary(moved) {
        moved -= 1;
    }
    moved
}

#[tauri::command]
fn header(
    app: State<App>,
    id: u32,
    op: HeaderOp,
    section: usize,
    cursor: usize,
) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let document = &mut workspace.tab_mut(id).map_err(|e| e.to_string())?.document;
    let before = document.text().to_owned();
    document
        .set_header(&op, section)
        .map_err(|_| "The header was changed by hand. Edit it in Source view.".to_owned())?;
    let moved = moved(&before, document.text(), cursor);
    Ok(snapshot(&workspace, Some(moved)))
}

/// The page setup of the section at a place in the document.
#[derive(Serialize)]
struct SectionSetup {
    section: usize,
    setup: PageSetup,
}

/// `None` when code computes the page setup.
#[tauri::command]
fn page_setup(app: State<App>, id: u32, at: usize) -> Result<Option<SectionSetup>, String> {
    let workspace = app.workspace.lock().unwrap();
    let text = workspace
        .tab(id)
        .map_err(|e| e.to_string())?
        .document
        .text();
    let section = section_at(text, at);
    Ok(typesmith_engine::page_setup(text, section).map(|setup| SectionSetup { section, setup }))
}

#[tauri::command]
fn set_page_setup(
    app: State<App>,
    id: u32,
    setup: PageSetup,
    section: usize,
    cursor: usize,
) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let document = &mut workspace.tab_mut(id).map_err(|e| e.to_string())?.document;
    let before = document.text().to_owned();
    document
        .set_page_setup(&setup, section)
        .map_err(|_| "Those page settings cannot be applied. Check the values.".to_owned())?;
    let moved = moved(&before, document.text(), cursor);
    Ok(snapshot(&workspace, Some(moved)))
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
    glyphs: Vec<Glyph>,
    section: usize,
    pictures: Vec<PlacedPicture>,
    shapes: Vec<PlacedShape>,
    marks: Vec<PlacedMark>,
    codes: Vec<typesmith_engine::PlacedCode>,
    cells: Vec<PlacedCell>,
}

/// Asks for a picture, copies it beside the document and inserts it.
#[tauri::command]
async fn insert_picture(
    handle: AppHandle,
    id: u32,
    at: usize,
    inline: bool,
) -> Result<Snapshot, String> {
    let app = handle.state::<App>();
    let folder = |app: &App| -> Result<Option<PathBuf>, String> {
        let workspace = app.workspace.lock().unwrap();
        let tab = workspace.tab(id).map_err(|e| e.to_string())?;
        Ok(tab.path().and_then(Path::parent).map(Path::to_owned))
    };
    // Pictures live beside the document, so it needs a folder first.
    if folder(&app)?.is_none() && !save_tab(&handle, id, false)? {
        return Ok(current(&app, Some(at)));
    }
    let Some(folder) = folder(&app)? else {
        return Ok(current(&app, Some(at)));
    };
    let mut dialog =
        files(&handle).add_filter("Pictures", &["png", "jpg", "jpeg", "gif", "svg", "webp"]);
    if let Some(home) = home(&handle) {
        dialog = dialog.set_directory(home);
    }
    let Some(file) = dialog.blocking_pick_file() else {
        return Ok(current(&app, Some(at)));
    };
    let picked = file.into_path().map_err(|e| e.to_string())?;
    let path =
        add_asset(&folder, &picked).map_err(|e| format!("Could not copy the picture: {e}"))?;
    change_picture(&app, id, &PictureOp::Insert { at, path, inline })
}

fn change_picture(app: &App, id: u32, op: &PictureOp) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    let done = tab
        .document
        .picture(op)
        .map_err(|_| "That picture cannot be changed here. Use Source view.".to_owned());
    let (from, to) = done?;
    let mut next = snapshot(&workspace, Some(to));
    if let Some(document) = &mut next.document {
        document.anchor = Some(from);
    }
    Ok(next)
}

#[tauri::command]
fn picture(app: State<App>, id: u32, op: PictureOp) -> Result<Snapshot, String> {
    change_picture(&app, id, &op)
}

#[tauri::command]
async fn render(app: State<'_, App>, id: u32, known: Vec<String>) -> Result<Rendered, String> {
    let (text, root) = {
        let workspace = app.workspace.lock().unwrap();
        let tab = workspace.tab(id).map_err(|e| e.to_string())?;
        let root = tab.path().and_then(Path::parent).map(Path::to_owned);
        (tab.document.text().to_owned(), root)
    };
    let (pages, diagnostics) = {
        let mut renderer = app.renderer.lock().unwrap();
        renderer.set_root(root);
        renderer.render(&text)
    };
    // Naming every field keeps a new one from being left out of the message.
    let update = |page: Page| {
        let Page {
            width,
            height,
            hash,
            svg,
            glyphs,
            section,
            pictures,
            shapes,
            marks,
            codes,
            cells,
        } = page;
        PageUpdate {
            width,
            height,
            svg: (!known.contains(&hash)).then_some(svg),
            hash,
            glyphs,
            section,
            pictures,
            shapes,
            marks,
            codes,
            cells,
        }
    };
    Ok(Rendered {
        pages: pages.map(|p| p.into_iter().map(update).collect()),
        diagnostics,
    })
}

/// Logs edit-to-screen time against the performance target.
#[tauri::command]
fn report_refresh(ms: u32, pages: u32) {
    if cfg!(debug_assertions) {
        println!("refresh {ms} ms, {pages} pages");
    }
}

/// Offers to save each unsaved document, then closes the window.
fn quit(handle: AppHandle) {
    tauri::async_runtime::spawn_blocking(move || {
        for id in tab_ids(&handle.state::<App>(), |_, dirty| dirty) {
            let closed = close_tab(&handle, id);
            let _ = handle.emit("changed", ());
            if !matches!(closed, Ok(true)) {
                return;
            }
        }
        if let Some(window) = handle.get_webview_window("main") {
            let _ = window.destroy();
        }
    });
}

/// Opens files named on the command line.
fn open_arguments(handle: &AppHandle, arguments: impl Iterator<Item = String>, folder: &Path) {
    for argument in arguments.filter(|a| !a.starts_with('-')) {
        if let Err(error) = open_file(handle, &folder.join(argument)) {
            eprintln!("{error}");
        }
    }
}

fn main() {
    tauri::Builder::default()
        // Two instances would fight over the same recovery files.
        .plugin(tauri_plugin_single_instance::init(
            |handle, arguments, folder| {
                open_arguments(handle, arguments.into_iter().skip(1), Path::new(&folder));
                let _ = handle.emit("changed", ());
                if let Some(window) = handle.get_webview_window("main") {
                    let _ = window.set_focus();
                }
            },
        ))
        .plugin(tauri_plugin_dialog::init())
        .menu(menu::build)
        .on_menu_event(|handle, event| {
            if event.id() == "quit" {
                if let Some(window) = handle.get_webview_window("main") {
                    let _ = window.close();
                }
            } else {
                let _ = handle.emit("command", &event.id().0);
            }
        })
        .setup(|app| {
            let data = std::env::var_os("TYPESMITH_DATA_DIR")
                .map(PathBuf::from)
                .or_else(|| app.path().app_data_dir().ok());
            app.manage(Data(data.clone()));
            app.manage(proofing::Proofing::default());
            app.manage(connections::Connections::new(data.clone()));
            app.manage(App {
                workspace: Mutex::new(Workspace::new(data)),
                renderer: Mutex::new(Renderer::new()),
            });
            let folder = std::env::current_dir().unwrap_or_default();
            open_arguments(app.handle(), std::env::args().skip(1), &folder);
            {
                let state = app.state::<App>();
                let mut workspace = state.workspace.lock().unwrap();
                if workspace.tabs().is_empty() {
                    workspace.new_tab();
                }
            }
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(2));
                    handle
                        .state::<App>()
                        .workspace
                        .lock()
                        .unwrap()
                        .persist_recovery();
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            let WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            if !tab_ids(&window.state::<App>(), |_, dirty| dirty).is_empty() {
                api.prevent_close();
                quit(window.app_handle().clone());
            }
        })
        .invoke_handler(tauri::generate_handler![
            state,
            new_tab,
            activate,
            open,
            save,
            save_all,
            close,
            output::export_document,
            output::print_document,
            publish::publish_document,
            publish::published_data,
            connections::connection_list,
            connections::connection_save,
            connections::connection_delete,
            connections::connection_test,
            connections::connection_file,
            datasets::report_info,
            datasets::report_save,
            datasets::report_data,
            package::export_report,
            package::report_add_connection,
            apply,
            fragment,
            format,
            format_state,
            fonts,
            paragraph,
            paragraph_state,
            style,
            styles,
            find_text,
            replace_text,
            set_source,
            history,
            set_properties,
            page_setup,
            picture,
            insert_picture,
            data::data_info,
            data::data_field,
            data::block_condition,
            data::set_watermark,
            data::code,
            data::part,
            blocks::block_list,
            blocks::block_save,
            blocks::block_delete,
            blocks::block_insert,
            packages::missing_packages,
            packages::download_packages,
            packages::template_list,
            packages::package_versions,
            packages::template_preview,
            packages::template_settings,
            packages::set_setting,
            packages::code_items,
            packages::script,
            packages::references,
            packages::reference,
            sources::sources_info,
            sources::write_source,
            sources::delete_source,
            sources::import_sources,
            sources::cite,
            changes::tracking_info,
            changes::track,
            proofing::proof,
            proofing::word_counts,
            proofing::spoken,
            comments::comments_list,
            comments::comment,
            comments::save_clean_copy,
            packages::new_from_template,
            data::save_data,
            data::load_data,
            data::load_schema,
            component,
            inline,
            inline_state,
            symbol_list,
            component_state,
            table,
            table_state,
            copy_cells,
            header,
            set_page_setup,
            render,
            report_refresh
        ])
        .run(tauri::generate_context!())
        .expect("failed to start TypeSmith Studio");
}
