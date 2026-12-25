//! Rendering one template folder. This runs inside a worker process.
//!
//! A template folder holds `report.typ`, the schema of its data if it has one,
//! and whatever the report needs: pictures, `fonts/` and `packages/`. Nothing
//! is taken from the computer's fonts or downloaded.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use typesmith_engine::{Diagnostic, Packages, Renderer, data_problems, data_setup};

/// The file a template is compiled from.
pub const ENTRY: &str = "report.typ";

#[derive(Debug, Serialize, Deserialize)]
pub struct Job {
    pub folder: PathBuf,
    /// The data as JSON text, kept as it was sent.
    pub data: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    BadRequest,
    Unauthorized,
    /// The key may not do this.
    Forbidden,
    UnknownTemplate,
    UnknownJob,
    /// The job is not in a state that allows this.
    Conflict,
    /// A query that must find a row found none.
    NoData,
    /// The database could not be asked.
    Database,
    BadData,
    TemplateError,
    TooLarge,
    /// Too many wrong passwords.
    TooManyTries,
    Busy,
    Timeout,
    Internal,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Failure {
    #[serde(rename = "error")]
    pub kind: Kind,
    pub message: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<String>,
    /// For the server's log only.
    #[serde(skip)]
    pub detail: Option<String>,
    /// It may not happen again, so a job is worth another attempt.
    #[serde(skip)]
    pub passing: bool,
}

impl Failure {
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            problems: Vec::new(),
            detail: None,
            passing: false,
        }
    }

    pub fn with(mut self, problems: Vec<String>) -> Self {
        self.problems = problems;
        self
    }
}

pub struct Rendered {
    pub pdf: Vec<u8>,
    pub warnings: Vec<String>,
}

/// The schema that goes with a data file: `a.data.json` has `a.schema.json`.
pub fn schema_of(data: &str) -> String {
    let stem = data.strip_suffix(".json").unwrap_or(data);
    format!("{}.schema.json", stem.strip_suffix(".data").unwrap_or(stem))
}

fn described(diagnostic: &Diagnostic) -> String {
    let file = diagnostic.file.as_deref().unwrap_or(ENTRY);
    match (diagnostic.line, diagnostic.column) {
        (Some(line), Some(column)) => format!("{file}:{line}:{column}: {}", diagnostic.message),
        _ => format!("{file}: {}", diagnostic.message),
    }
}

/// Keeps a renderer between jobs, so that unchanged work is not done again.
pub struct Templates {
    shared: Renderer,
}

impl Templates {
    pub fn new() -> Self {
        Self {
            shared: Renderer::without_system_fonts(None),
        }
    }

    pub fn render(&mut self, job: &Job) -> Result<Rendered, Failure> {
        let text = std::fs::read_to_string(job.folder.join(ENTRY)).map_err(|_| {
            Failure::new(
                Kind::UnknownTemplate,
                format!("There is no template with a readable {ENTRY} there."),
            )
        })?;

        // A template with fonts of its own has a renderer of its own.
        let fonts = job.folder.join("fonts");
        let mut own;
        let renderer = if fonts.is_dir() {
            own = Renderer::without_system_fonts(Some(&fonts));
            &mut own
        } else {
            &mut self.shared
        };

        renderer.clear_files();
        give_data(renderer, &job.folder, &text, &job.data)?;
        renderer.set_root(Some(job.folder.clone()));
        renderer.set_packages(Packages::new(Some(job.folder.join("packages")), None));

        let result = renderer.pdf_with_warnings(&text);
        renderer.clear_files();
        Renderer::forget();
        match result {
            Ok((pdf, warnings)) => Ok(Rendered {
                pdf,
                warnings: warnings.iter().map(described).collect(),
            }),
            Err(diagnostics) => {
                Err(
                    Failure::new(Kind::TemplateError, "The template could not be laid out.").with(
                        diagnostics
                            .iter()
                            .filter(|d| d.error)
                            .map(described)
                            .collect(),
                    ),
                )
            }
        }
    }
}

/// Puts the request's data where the template reads it. The data file in the
/// folder, which is a sample, is never used.
fn give_data(
    renderer: &mut Renderer,
    folder: &Path,
    text: &str,
    data: &str,
) -> Result<(), Failure> {
    let object = match serde_json::from_str::<serde_json::Value>(data) {
        Ok(serde_json::Value::Object(object)) => object,
        _ => {
            return Err(Failure::new(
                Kind::BadData,
                "The data must be a JSON object.",
            ));
        }
    };
    let Some(setup) = data_setup(text) else {
        return match object.is_empty() {
            true => Ok(()),
            false => Err(Failure::new(Kind::BadData, "This template reads no data.")),
        };
    };
    let schema = match std::fs::read_to_string(folder.join(schema_of(&setup.file))) {
        Ok(schema) => Some(schema),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(Failure::new(
                Kind::Internal,
                format!("The schema cannot be read: {error}"),
            ));
        }
    };
    let problems = data_problems(Some(&setup), data, schema.as_deref());
    if !problems.is_empty() {
        return Err(Failure::new(Kind::BadData, "The data does not fit.").with(problems));
    }
    if !renderer.set_file(&setup.file, data.as_bytes().to_vec()) {
        return Err(Failure::new(
            Kind::TemplateError,
            "The template's data file is outside its folder.",
        ));
    }
    Ok(())
}
