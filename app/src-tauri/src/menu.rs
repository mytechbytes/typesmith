//! The native menu. Each item sends its id to the interface as a command, so
//! menu, ribbon and keyboard shortcuts share one implementation.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Wry};

pub fn build(handle: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let item = |id: &str, label: &str, key: &str| {
        let key = (!key.is_empty()).then_some(key);
        MenuItem::with_id(handle, id, label, true, key)
    };
    let line = || PredefinedMenuItem::separator(handle);

    let app = Submenu::with_items(
        handle,
        "TypeSmith Studio",
        true,
        &[&item("quit", "Quit TypeSmith Studio", "CmdOrCtrl+Q")?],
    )?;
    let file = Submenu::with_items(
        handle,
        "File",
        true,
        &[
            &item("new", "New", "CmdOrCtrl+N")?,
            &item("open", "Open…", "CmdOrCtrl+O")?,
            &item("fromTemplate", "New from Template…", "")?,
            &line()?,
            &item("save", "Save", "CmdOrCtrl+S")?,
            &item("saveAs", "Save As…", "CmdOrCtrl+Shift+S")?,
            &item("saveAll", "Save All", "CmdOrCtrl+Alt+S")?,
            &line()?,
            &item("exportPdf", "Export PDF…", "CmdOrCtrl+E")?,
            &item("properties", "Document Properties", "")?,
            &line()?,
            &item("close", "Close", "CmdOrCtrl+W")?,
            &item("closeOthers", "Close Others", "")?,
            &item("closeAll", "Close All", "")?,
        ],
    )?;
    let edit = Submenu::with_items(
        handle,
        "Edit",
        true,
        &[
            &item("undo", "Undo", "CmdOrCtrl+Z")?,
            &item("redo", "Redo", "CmdOrCtrl+Shift+Z")?,
            &line()?,
            &PredefinedMenuItem::cut(handle, None)?,
            &PredefinedMenuItem::copy(handle, None)?,
            &PredefinedMenuItem::paste(handle, None)?,
            &item("selectAll", "Select All", "CmdOrCtrl+A")?,
            &line()?,
            &item("find", "Find and Replace…", "CmdOrCtrl+F")?,
        ],
    )?;
    let style = Submenu::with_items(
        handle,
        "Style",
        true,
        &[
            &item("style:normal", "Normal", "CmdOrCtrl+Alt+0")?,
            &item("style:heading-1", "Heading 1", "CmdOrCtrl+Alt+1")?,
            &item("style:heading-2", "Heading 2", "CmdOrCtrl+Alt+2")?,
            &item("style:heading-3", "Heading 3", "CmdOrCtrl+Alt+3")?,
            &item("style:title", "Title", "")?,
            &item("style:subtitle", "Subtitle", "")?,
            &item("style:quote", "Quote", "")?,
        ],
    )?;
    let format = Submenu::with_items(
        handle,
        "Format",
        true,
        &[
            &style,
            &line()?,
            &item("format:bold", "Bold", "CmdOrCtrl+B")?,
            &item("format:italic", "Italic", "CmdOrCtrl+I")?,
            &item("format:underline", "Underline", "CmdOrCtrl+U")?,
            &line()?,
            &item("growSize", "Increase Font Size", "CmdOrCtrl+Shift+.")?,
            &item("shrinkSize", "Decrease Font Size", "CmdOrCtrl+Shift+,")?,
            &line()?,
            &item("clearFormat", "Clear Formatting", "CmdOrCtrl+\\")?,
            &line()?,
            &item("alignLeft", "Align Left", "CmdOrCtrl+Shift+L")?,
            &item("alignCenter", "Centre", "CmdOrCtrl+Shift+E")?,
            &item("alignRight", "Align Right", "CmdOrCtrl+Shift+R")?,
            &item("justify", "Justify", "CmdOrCtrl+Shift+J")?,
            &line()?,
            &item("bullets", "Bulleted List", "CmdOrCtrl+Shift+8")?,
            &item("numbers", "Numbered List", "CmdOrCtrl+Shift+7")?,
            &item("symbols", "Show Formatting Symbols", "")?,
            &line()?,
            &item("breaks", "Page Break", "CmdOrCtrl+Enter")?,
            &item("sectionBreak", "Section Break", "")?,
            &line()?,
            &item("picture", "Insert Picture…", "")?,
            &item("pictureInline", "Insert Picture in Line…", "")?,
            &line()?,
            &item("container", "Insert Container", "")?,
            &item("card", "Insert Card", "")?,
            &item("columnsBlock", "Insert Columns", "")?,
            &item("divider", "Insert Divider", "")?,
            &item("spacer", "Insert Spacer", "")?,
            &line()?,
            &item("rectangle", "Insert Rectangle", "")?,
            &item("square", "Insert Square", "")?,
            &item("circle", "Insert Circle", "")?,
            &item("ellipse", "Insert Ellipse", "")?,
            &item("lineShape", "Insert Line", "")?,
            &line()?,
            &item("link", "Insert Link…", "")?,
            &item("symbol", "Insert Symbol…", "")?,
            &item("emoji", "Insert Emoji…", "")?,
            &item("badge", "Insert Badge", "")?,
            &item("checkbox", "Insert Checkbox", "")?,
            &item("radio", "Insert Radio Button", "")?,
            &item("progress", "Insert Progress Bar", "")?,
            &item("status", "Insert Status Dot", "")?,
            &item("rating", "Insert Star Rating", "")?,
            &item("pageSetup", "Page Setup…", "")?,
            &line()?,
            &item("header", "Edit Header", "")?,
            &item("footer", "Edit Footer", "")?,
            &item("pageNumber", "Insert Page Number", "")?,
        ],
    )?;
    let table = Submenu::with_items(
        handle,
        "Table",
        true,
        &[
            &item("table", "Insert Table…", "")?,
            &line()?,
            &item("table:rowAbove", "Insert Row Above", "")?,
            &item("table:rowBelow", "Insert Row Below", "")?,
            &item("table:columnLeft", "Insert Column Left", "")?,
            &item("table:columnRight", "Insert Column Right", "")?,
            &line()?,
            &item("table:deleteRow", "Delete Row", "")?,
            &item("table:deleteColumn", "Delete Column", "")?,
            &item("table:delete", "Delete Table", "")?,
            &line()?,
            &item("table:merge", "Merge Cells", "")?,
            &item("table:split", "Split Cell", "")?,
            &line()?,
            &item("table:header", "Header Row", "")?,
            &item("table:footer", "Footer Row", "")?,
            &item("table:repeat", "Repeat Header Rows", "")?,
            &line()?,
            &item("table:evenColumns", "Distribute Columns", "")?,
            &item("table:evenRows", "Distribute Rows", "")?,
            &item("table:autoFit", "Fit to Contents", "")?,
        ],
    )?;
    let view = Submenu::with_items(
        handle,
        "View",
        true,
        &[
            &item("design", "Design", "CmdOrCtrl+1")?,
            &item("source", "Source", "CmdOrCtrl+2")?,
            &item("fitWidth", "Fit Width", "")?,
            &item("fitPage", "Fit Page", "")?,
            &item("pagesAcross", "Pages Side by Side", "")?,
            &line()?,
            &item("reading", "Reading View", "")?,
            &item("printPreview", "Print Preview", "")?,
            &line()?,
            &item("theme", "Switch Light or Dark", "")?,
            &item("ribbon", "Collapse or Expand Ribbon", "")?,
        ],
    )?;
    let window = Submenu::with_items(
        handle,
        "Window",
        true,
        &[
            &item("panel:structure", "Document Structure", "")?,
            &item("panel:diagnostics", "Diagnostics", "")?,
            &item("panel:properties", "Properties", "")?,
            &item("panel:data", "Data", "")?,
            &item("panel:code", "Code", "")?,
            &item("panel:references", "References", "")?,
            &item("panel:sources", "Sources", "")?,
            &item("panel:comments", "Comments", "")?,
            &item("panel:changes", "Changes", "")?,
            &item("panel:proof", "Spelling and Accessibility", "")?,
            &line()?,
            &item("resetLayout", "Reset Layout", "")?,
        ],
    )?;
    Menu::with_items(
        handle,
        &[&app, &file, &edit, &format, &table, &view, &window],
    )
}
