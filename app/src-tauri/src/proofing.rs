//! Spelling, grammar, accessibility and word counts for the open document.

use std::collections::HashSet;
use std::sync::Mutex;

use serde::Serialize;
use tauri::State;
use typesmith_engine::{Counts, Finding, Proofer, accessibility, counts, printed};

use crate::App;

/// Kept, because loading the rules and the dictionary takes a moment.
#[derive(Default)]
pub struct Proofing(Mutex<Option<Proofer>>);

#[derive(Serialize)]
pub struct Report {
    language: Vec<Finding>,
    accessibility: Vec<Finding>,
}

fn text_of(app: &State<App>, id: u32) -> Result<String, String> {
    let workspace = app.workspace.lock().unwrap();
    let tab = workspace.tab(id).map_err(|e| e.to_string())?;
    Ok(tab.document.text().to_owned())
}

#[tauri::command(async)]
pub fn proof(
    app: State<App>,
    proofing: State<Proofing>,
    id: u32,
    dialect: String,
    known: HashSet<String>,
) -> Result<Report, String> {
    // The workspace is not held while checking, so typing carries on.
    let text = text_of(&app, id)?;
    let mut held = proofing.0.lock().unwrap();
    if held.as_ref().is_none_or(|p| p.dialect() != dialect) {
        *held = Some(Proofer::new(&dialect));
    }
    let proofer = held.as_mut().expect("just made");
    Ok(Report {
        language: proofer.check(&text, &known),
        accessibility: accessibility(&text),
    })
}

#[derive(Serialize)]
pub struct WordCounts {
    all: Counts,
    selected: Option<Counts>,
}

#[tauri::command(async)]
pub fn word_counts(app: State<App>, id: u32, from: usize, to: usize) -> Result<WordCounts, String> {
    let text = text_of(&app, id)?;
    Ok(WordCounts {
        all: counts(&text, 0, text.len()),
        selected: (from < to).then(|| counts(&text, from, to)),
    })
}

/// The words to read aloud: the selection, or else the whole document.
#[tauri::command(async)]
pub fn spoken(app: State<App>, id: u32, from: usize, to: usize) -> Result<String, String> {
    let text = text_of(&app, id)?;
    let (from, to) = if from < to {
        (from, to)
    } else {
        (0, text.len())
    };
    Ok(printed(&text, from, to))
}
