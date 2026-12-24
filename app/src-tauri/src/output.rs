//! Export and print.

use std::path::{Path, PathBuf};
use std::process::Command;

use tauri::{AppHandle, Manager};
use typesmith_engine::{ExportFormat, ExportOptions, Exported, zip};
use typesmith_workspace::write_safely;

use crate::{App, files, home};

/// The open document: its text, tab name and folder.
fn source(app: &App, id: u32) -> Result<(String, String, Option<PathBuf>), String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    let root = tab.path().and_then(Path::parent).map(Path::to_owned);
    Ok((tab.document.text().to_owned(), tab.name(), root))
}

fn produce(
    app: &App,
    text: &str,
    root: Option<PathBuf>,
    asked: &ExportOptions,
) -> Result<Vec<Exported>, String> {
    let mut renderer = app.renderer.lock().unwrap();
    renderer.set_root(root);
    renderer.export(text, asked)
}

/// The files to write: the chosen name, numbered by page when there are several.
fn named(chosen: &Path, files: &[Exported]) -> Vec<PathBuf> {
    if files.len() == 1 {
        return vec![chosen.to_owned()];
    }
    let stem = chosen.file_stem().unwrap_or_default().to_string_lossy();
    let extension = chosen.extension().unwrap_or_default().to_string_lossy();
    files
        .iter()
        .map(|file| {
            let page = file.page.unwrap_or_default();
            chosen.with_file_name(format!("{stem}-{page}.{extension}"))
        })
        .collect()
}

#[tauri::command]
pub async fn export_document(
    handle: AppHandle,
    id: u32,
    options: ExportOptions,
    zip: bool,
) -> Result<(), String> {
    let app = handle.state::<App>();
    let (text, name, root) = source(&app, id)?;
    // Written first, so a mistake in the choice is reported before a dialog.
    let written = produce(&app, &text, root.clone(), &options)
        .map_err(|e| format!("Could not export: {e}"))?;

    let kind = if zip {
        "zip"
    } else {
        options.format.extension()
    };
    let mut dialog = files(&handle)
        .add_filter(kind.to_uppercase(), &[kind])
        .set_file_name(
            Path::new(&name)
                .with_extension(kind)
                .to_string_lossy()
                .into_owned(),
        );
    if let Some(folder) = root.or_else(|| home(&handle)) {
        dialog = dialog.set_directory(folder);
    }
    let Some(file) = dialog.blocking_save_file() else {
        return Ok(());
    };
    let chosen = file.into_path().map_err(|e| e.to_string())?;
    let save = |path: &Path, bytes: &[u8]| {
        write_safely(path, bytes)
            .map_err(|e| format!("Could not export to {}: {e}", path.display()))
    };

    if zip {
        let extension = options.format.extension();
        let stem = chosen.file_stem().unwrap_or_default().to_string_lossy();
        let packed: Vec<_> = written
            .into_iter()
            .map(|f| {
                let page = f.page.unwrap_or_default();
                (format!("{stem}-{page}.{extension}"), f.bytes)
            })
            .collect();
        return save(&chosen, &self::zip(&packed)?);
    }
    let paths = named(&chosen, &written);
    // The dialog asked about the chosen name only, not the numbered ones.
    if written.len() > 1
        && let Some(taken) = paths.iter().find(|p| p.exists())
    {
        return Err(format!(
            "{} already exists. Choose another name or folder.",
            taken.display()
        ));
    }
    for (path, file) in paths.iter().zip(&written) {
        save(path, &file.bytes)?;
    }
    Ok(())
}

/// Opens a PDF of the document in the system's viewer, to be printed there.
#[tauri::command]
pub async fn print_document(handle: AppHandle, id: u32) -> Result<(), String> {
    let app = handle.state::<App>();
    let (text, name, root) = source(&app, id)?;
    let asked = ExportOptions {
        format: ExportFormat::Pdf,
        pages: String::new(),
        dpi: 72,
    };
    let pdf = produce(&app, &text, root, &asked).map_err(|e| format!("Could not print: {e}"))?;
    let folder = handle
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("print");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let path = folder.join(
        Path::new(&name)
            .with_extension("pdf")
            .file_name()
            .unwrap_or_default(),
    );
    write_safely(&path, &pdf[0].bytes).map_err(|e| format!("Could not print: {e}"))?;
    let viewer = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    Command::new(viewer)
        .arg(&path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open the PDF to print: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_pages_are_numbered() {
        let file = |page| Exported {
            page: Some(page),
            bytes: Vec::new(),
        };
        let chosen = Path::new("/tmp/report.png");
        assert_eq!(named(chosen, &[file(2)]), [chosen]);
        assert_eq!(
            named(chosen, &[file(1), file(3)]),
            [
                Path::new("/tmp/report-1.png"),
                Path::new("/tmp/report-3.png")
            ]
        );
    }
}
