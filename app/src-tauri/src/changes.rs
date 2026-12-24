//! Tracked changes: listing them, and accepting or rejecting them.

use tauri::State;
use typesmith_engine::{TrackOp, Tracking, tracking};

use crate::{App, Snapshot, snapshot};

#[tauri::command]
pub fn tracking_info(app: State<App>, id: u32) -> Result<Tracking, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    Ok(tracking(tab.document.text()))
}

#[tauri::command]
pub fn track(app: State<App>, id: u32, op: TrackOp, cursor: usize) -> Result<Snapshot, String> {
    let mut workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab_mut(id).map_err(|e| e.to_string())?;
    let cursor = tab.document.track(op, cursor).map_err(
        |_| "This change cannot be settled on its own. Settle the changes around it first.",
    )?;
    Ok(snapshot(&workspace, Some(cursor)))
}
