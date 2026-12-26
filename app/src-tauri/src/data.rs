//! The JSON file beside a document that its fields are read from.

use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use typesmith_engine::{
    BlockOp, CODE_FOLDER, CodeOp, Condition, DataField, DataOp, DataSetup, Edit, GST_INVOICE_DATA,
    PARTS_FOLDER, TableOp, Watermark, code_files, codes, conditions, data_fields, data_file,
    data_problems, data_setup, gst_invoice, part_files, typed_field, uses_parts, watermark,
};
use typesmith_workspace::{Tab, write_safely};

use crate::{App, Snapshot, current, files, home, package, save_tab, snapshot};

#[derive(Serialize)]
pub struct DataInfo {
    /// The data file's name, once the document has or could have one.
    file: Option<String>,
    /// What it holds.
    text: Option<String>,
    fields: Vec<DataField>,
    /// The parameters and settings, once there are fields.
    setup: Option<DataSetup>,
    /// The JSON Schema file, if there is one.
    schema: Option<String>,
    problems: Vec<String>,
    conditions: Vec<Condition>,
    watermark: Option<Watermark>,
}

/// Only a plain file beside the document is ever read or written.
pub(crate) fn beside(tab: &Tab, file: &str) -> Option<PathBuf> {
    let mut parts = Path::new(file).components();
    let plain = matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none();
    let folder = tab.path()?.parent()?;
    plain.then(|| folder.join(file))
}

/// The file the document names, or the one it would.
fn name_of(tab: &Tab) -> Option<String> {
    data_file(tab.document.text()).or_else(|| {
        let stem = tab.path()?.file_stem()?.to_string_lossy().into_owned();
        Some(format!("{stem}.data.json"))
    })
}

/// The schema that goes with a data file, such as `a.schema.json`.
fn schema_of(data: &str) -> String {
    let stem = data.strip_suffix(".json").unwrap_or(data);
    format!("{}.schema.json", stem.strip_suffix(".data").unwrap_or(stem))
}

fn checked(text: &str) -> Result<(), String> {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(serde_json::Value::Object(_)) => Ok(()),
        Ok(_) => Err("The data must be a JSON object: { \"name\": value, … }".into()),
        Err(error) => Err(format!("That is not valid JSON: {error}")),
    }
}

fn store(tab: &Tab, text: &str) -> Result<(), String> {
    checked(text)?;
    let path = name_of(tab)
        .and_then(|file| beside(tab, &file))
        .ok_or("This document's data file cannot be changed here.")?;
    write_safely(&path, text.as_bytes())
        .map_err(|e| format!("Could not save {}: {e}", path.display()))
}

#[tauri::command]
pub fn data_info(app: State<App>, id: u32) -> Result<DataInfo, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    let file = name_of(tab);
    let text = file
        .as_deref()
        .and_then(|f| beside(tab, f))
        .and_then(|path| std::fs::read_to_string(path).ok());
    let setup = data_setup(tab.document.text());
    let schema = file.as_deref().map(schema_of);
    let rules = schema
        .as_deref()
        .and_then(|f| beside(tab, f))
        .and_then(|path| std::fs::read_to_string(path).ok());
    let problems = data_problems(
        setup.as_ref(),
        text.as_deref().unwrap_or("{}"),
        rules.as_deref(),
    );
    Ok(DataInfo {
        file,
        text,
        fields: data_fields(tab.document.text()),
        setup,
        schema: schema.filter(|_| rules.is_some()),
        problems,
        conditions: conditions(tab.document.text()),
        watermark: watermark(tab.document.text()),
    })
}

/// Data lives beside the document, so it needs a folder first.
pub(crate) fn saved(handle: &AppHandle, id: u32) -> Result<bool, String> {
    let has_folder = || -> Result<bool, String> {
        let app = handle.state::<App>();
        let workspace = app.workspace.lock().unwrap();
        Ok(workspace
            .tab(id)
            .map_err(|e| e.to_string())?
            .path()
            .is_some())
    };
    Ok(has_folder()? || save_tab(handle, id, false)? && has_folder()?)
}

#[tauri::command]
pub async fn data_field(handle: AppHandle, id: u32, mut op: DataOp) -> Result<Snapshot, String> {
    let app = handle.state::<App>();
    let needs_folder = matches!(op, DataOp::Insert { .. } | DataOp::Setup { .. });
    if needs_folder && !saved(&handle, id)? {
        return Ok(current(&app, None));
    }
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    if let DataOp::Insert { file, .. }
    | DataOp::Setup {
        setup: DataSetup { file, .. },
        ..
    } = &mut op
    {
        *file = name_of(tab).ok_or("Save the document first.")?;
        // A document that names a missing file cannot be laid out.
        if beside(tab, file).is_some_and(|path| !path.exists()) {
            store(tab, "{}\n")?;
        }
    }
    let (_, to) = tab.document.data_field(&op).map_err(|_| match op {
        DataOp::Setup { .. } => {
            "Check the parameters: each needs a unique name and a default of its type."
        }
        _ => "That is not a field or formula, or it cannot go here.",
    })?;
    Ok(snapshot(&workspace, Some(to)))
}

/// What the document's data file holds, if it has one.
pub(crate) fn text(app: &App, id: u32) -> Result<Option<String>, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    Ok(name_of(tab)
        .and_then(|file| beside(tab, &file))
        .and_then(|path| std::fs::read_to_string(path).ok()))
}

#[tauri::command]
pub fn save_data(handle: AppHandle, id: u32, text: String) -> Result<(), String> {
    write_data(&handle.state::<App>(), id, &text)?;
    package::keep(&handle, id)
}

pub(crate) fn write_data(app: &App, id: u32, text: &str) -> Result<(), String> {
    let workspace = app.workspace.lock().unwrap();
    store(workspace.tab(id).map_err(|e| e.to_string())?, text)
}

/// Copies a chosen JSON file over the document's data.
#[tauri::command]
pub async fn load_data(handle: AppHandle, id: u32) -> Result<(), String> {
    if !saved(&handle, id)? {
        return Ok(());
    }
    let mut dialog = files(&handle).add_filter("JSON", &["json"]);
    if let Some(home) = home(&handle) {
        dialog = dialog.set_directory(home);
    }
    let Some(file) = dialog.blocking_pick_file() else {
        return Ok(());
    };
    let picked = file.into_path().map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(&picked)
        .map_err(|e| format!("Could not read {}: {e}", picked.display()))?;
    save_data(handle.clone(), id, text)
}

/// Copies a chosen JSON Schema beside the document, to check its data.
#[tauri::command]
pub async fn load_schema(handle: AppHandle, id: u32) -> Result<(), String> {
    if !saved(&handle, id)? {
        return Ok(());
    }
    let mut dialog = files(&handle).add_filter("JSON Schema", &["json"]);
    if let Some(home) = home(&handle) {
        dialog = dialog.set_directory(home);
    }
    let Some(file) = dialog.blocking_pick_file() else {
        return Ok(());
    };
    let picked = file.into_path().map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(&picked)
        .map_err(|e| format!("Could not read {}: {e}", picked.display()))?;
    checked(&text)?;
    let app = handle.state::<App>();
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    let path = name_of(tab)
        .and_then(|data| beside(tab, &schema_of(&data)))
        .ok_or("The schema cannot be saved here.")?;
    write_safely(&path, text.as_bytes())
        .map_err(|e| format!("Could not save {}: {e}", path.display()))
}

/// Repeating rows read the data, so the document needs a data file.
pub fn prepare(tab: &Tab, op: &mut TableOp) -> Result<(), String> {
    if let TableOp::Rows {
        list: Some(_),
        file,
        ..
    }
    | TableOp::When {
        when: Some(_),
        file,
        ..
    } = op
    {
        *file = ensure_file(tab)?;
    }
    Ok(())
}

/// The name of the data file, which is made if it is not there.
fn ensure_file(tab: &Tab) -> Result<String, String> {
    let file = name_of(tab).ok_or("Save the document first.")?;
    // A document that names a missing file cannot be laid out.
    if beside(tab, &file).is_some_and(|path| !path.exists()) {
        store(tab, "{}\n")?;
    }
    Ok(file)
}

/// Shows paragraphs only when a formula holds, or changes or stops that.
#[tauri::command]
pub async fn block_condition(
    handle: AppHandle,
    id: u32,
    mut op: BlockOp,
) -> Result<Snapshot, String> {
    let app = handle.state::<App>();
    if matches!(op, BlockOp::Add { .. }) && !saved(&handle, id)? {
        return Ok(current(&app, None));
    }
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    if let BlockOp::Add { file, .. } = &mut op {
        *file = ensure_file(tab)?;
    }
    let (_, to) = tab
        .document
        .condition(&op)
        .map_err(|_| "Check the condition, and choose paragraphs of the page itself.")?;
    Ok(snapshot(&workspace, Some(to)))
}

#[tauri::command]
pub async fn set_watermark(
    handle: AppHandle,
    id: u32,
    mark: Option<Watermark>,
) -> Result<Snapshot, String> {
    let app = handle.state::<App>();
    let conditional = mark.as_ref().is_some_and(|m| m.when.is_some());
    if conditional && !saved(&handle, id)? {
        return Ok(current(&app, None));
    }
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    let file = if conditional {
        ensure_file(tab)?
    } else {
        String::new()
    };
    tab.document
        .set_watermark(mark.as_ref(), &file)
        .map_err(|_| "Check the watermark text and its condition.")?;
    Ok(snapshot(&workspace, None))
}

/// Writes what of the drawing package is not already beside the document, so
/// that the Typst command line tool finds it too.
fn keep_package(folder: &Path) -> Result<(), String> {
    let folder = folder.join(CODE_FOLDER);
    std::fs::create_dir_all(&folder)
        .map_err(|e| format!("Could not make {}: {e}", folder.display()))?;
    for (name, bytes) in code_files() {
        let path = folder.join(name);
        if !path.exists() {
            write_safely(&path, bytes)
                .map_err(|e| format!("Could not save {}: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// Writes the chart and subreport library beside a document.
fn keep_parts(folder: &Path) -> Result<(), String> {
    let folder = folder.join(PARTS_FOLDER);
    std::fs::create_dir_all(&folder)
        .map_err(|e| format!("Could not make {}: {e}", folder.display()))?;
    for (name, bytes) in part_files() {
        let path = folder.join(name);
        if !path.exists() {
            write_safely(&path, bytes)
                .map_err(|e| format!("Could not save {}: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// The blocks copied beside a document go with it.
fn carry_blocks(before: &Path, after: &Path) {
    let Ok(entries) = std::fs::read_dir(before.join("blocks")) else {
        return;
    };
    let after = after.join("blocks");
    if std::fs::create_dir_all(&after).is_err() {
        return;
    }
    for entry in entries.filter_map(Result::ok) {
        let target = after.join(entry.file_name());
        if entry.file_type().is_ok_and(|k| k.is_file()) && !target.exists() {
            // A missing block leaves the problem for the page to report.
            let _ = std::fs::copy(entry.path(), target);
        }
    }
}

/// Inserts a chart or a subreport.
#[tauri::command]
pub async fn part(handle: AppHandle, id: u32, at: usize, code: String) -> Result<Snapshot, String> {
    let app = handle.state::<App>();
    if !saved(&handle, id)? {
        return Ok(current(&app, None));
    }
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    let file = ensure_file(tab)?;
    if let Some(folder) = tab.path().and_then(Path::parent) {
        keep_parts(folder)?;
    }
    let to = tab.document.insert_part(at, &code, &file).map_err(
        |_| "That cannot go here. Click in the body of the page, outside its header and footer.",
    )?;
    Ok(snapshot(&workspace, Some(to)))
}

/// Inserts, changes or removes a QR code or barcode.
#[tauri::command]
pub async fn code(handle: AppHandle, id: u32, mut op: CodeOp) -> Result<Snapshot, String> {
    let app = handle.state::<App>();
    if matches!(op, CodeOp::Insert { .. }) && !saved(&handle, id)? {
        return Ok(current(&app, None));
    }
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    if let CodeOp::Insert { file, .. } = &mut op {
        *file = ensure_file(tab)?;
    }
    if !matches!(op, CodeOp::Remove { .. })
        && let Some(folder) = tab.path().and_then(Path::parent)
    {
        keep_package(folder)?;
    }
    let (_, to) = tab
        .document
        .code(&op)
        .map_err(|_| "Check the text or formula and the size, or choose another place.")?;
    Ok(snapshot(&workspace, Some(to)))
}

/// The sample invoice in a new folder of its own.
pub fn sample_in(folder: &Path) -> Result<PathBuf, String> {
    let name = folder.file_name().ok_or("Choose a name for the folder.")?;
    let document = folder.join(format!("{}.typ", name.to_string_lossy()));
    std::fs::create_dir(folder).map_err(|e| format!("Could not make {}: {e}", folder.display()))?;
    write_sample(&document)?;
    Ok(document)
}

/// Data already there is never written over.
fn write_sample(path: &Path) -> Result<(), String> {
    let (Some(folder), Some(stem)) = (path.parent(), path.file_stem()) else {
        return Err("Choose a file name for the invoice.".into());
    };
    let data = format!("{}.data.json", stem.to_string_lossy());
    let text = gst_invoice(&data).ok_or("The sample could not be made.")?;
    if folder.join(&data).exists() {
        return Err(format!(
            "{data} is already in that folder. Choose another name for the invoice."
        ));
    }
    let save = |path: &Path, bytes: &[u8]| {
        write_safely(path, bytes).map_err(|e| format!("Could not save {}: {e}", path.display()))
    };
    save(&folder.join(data), GST_INVOICE_DATA.as_bytes())?;
    keep_package(folder)?;
    save(path, text.as_bytes())
}

/// Turns `{{path}}`, typed or pasted, into a field. Each is its own undo step,
/// so that undo gives the braces back. An unsaved document keeps the text.
pub fn bind_typed(tab: &mut Tab, edit: &Edit, cursor: usize) -> usize {
    let from = match edit {
        Edit::Insert { at, text } if text.ends_with('}') => *at,
        Edit::Paste { from, .. } => *from,
        _ => return cursor,
    };
    let Some(file) = name_of(tab) else {
        return cursor;
    };
    let mut cursor = cursor;
    let mut end = cursor;
    while end > from {
        let Some(at) = tab.document.text()[..end].rfind("}}").map(|i| i + 2) else {
            break;
        };
        if at <= from {
            break;
        }
        end = at - 2;
        let Some(found) = typed_field(tab.document.text(), at) else {
            continue;
        };
        if beside(tab, &file).is_some_and(|path| !path.exists()) && store(tab, "{}\n").is_err() {
            break;
        }
        let length = tab.document.text().len();
        let op = DataOp::Insert {
            from: found.from,
            to: found.to,
            path: found.path,
            file: file.clone(),
        };
        if tab.document.data_field(&op).is_ok() {
            // Everything from the field on moved by the change in length.
            cursor = (cursor + tab.document.text().len()).saturating_sub(length);
            end = found.from + tab.document.text().len().saturating_sub(length);
        }
    }
    cursor
}

/// Takes the data along when a document is saved somewhere else.
pub fn carry(app: &App, id: u32, before: Option<&Path>, chosen: &Path) {
    let workspace = app.workspace.lock().unwrap();
    let Ok(tab) = workspace.tab(id) else { return };
    let moved = before.zip(chosen.parent()).filter(|(a, b)| a != b);
    if let Some((before, folder)) = moved {
        if tab.document.text().contains("\"blocks/") {
            carry_blocks(before, folder);
        }
        if uses_parts(tab.document.text()) {
            let _ = keep_parts(folder);
        }
    }
    let Some(file) = data_file(tab.document.text()) else {
        return;
    };
    if !codes(tab.document.text()).is_empty()
        && let Some(folder) = chosen.parent()
    {
        // The document still draws its codes without it.
        let _ = keep_package(folder);
    }
    for file in [schema_of(&file), file] {
        if let (Some(before), Some(target)) = (before, beside(tab, &file))
            && chosen.parent() != Some(before)
            && !target.exists()
        {
            // A missing source leaves the problem for the page to report.
            let _ = std::fs::copy(before.join(&file), target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use typesmith_workspace::Workspace;

    fn paths(tab: &Tab) -> Vec<String> {
        data_fields(tab.document.text())
            .into_iter()
            .map(|f| f.path)
            .collect()
    }

    #[test]
    fn the_sample_is_written_whole_and_keeps_data_already_there() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("bill.typ");
        write_sample(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(data_file(&text).as_deref(), Some("bill.data.json"));
        assert!(folder.path().join("tiaoma/lib.typ").exists());
        std::fs::write(folder.path().join("bill.data.json"), "{}").unwrap();
        assert!(write_sample(&path).is_err());
    }

    #[test]
    fn typed_and_pasted_braces_become_fields() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("letter.typ");
        std::fs::write(&file, "Hi {{name} and {{a}}, {{b.c}}.").unwrap();
        let mut workspace = Workspace::new(None);
        let id = workspace.open(&file).unwrap();
        let tab = workspace.tab_mut(id).unwrap();

        let typed = Edit::Insert {
            at: 10,
            text: "}".into(),
        };
        let cursor = tab.document.apply(&typed).unwrap();
        let cursor = bind_typed(tab, &typed, cursor);
        assert_eq!(paths(tab), ["name"]);
        assert!(tab.document.text()[..cursor].ends_with("#data-field(\"name\")"));
        assert!(folder.path().join("letter.data.json").exists());

        // A paste binds every pair of braces in what was pasted.
        let start = tab.document.text().rfind(" and ").unwrap();
        let end = tab.document.text().len();
        let pasted = Edit::Paste {
            from: start,
            to: end,
            blocks: typesmith_engine::fragment("x {{a}} y {{b.c}} z", 0, 19),
        };
        let cursor = tab.document.apply(&pasted).unwrap();
        let cursor = bind_typed(tab, &pasted, cursor);
        assert_eq!(paths(tab), ["name", "a", "b.c"]);
        assert!(
            tab.document.text()[..cursor].ends_with(" z"),
            "{}",
            tab.document.text()
        );
    }
}
