//! Charts and subreports, from a small library written beside the document.

use crate::data::definition_end;
use crate::document::{Document, EditError};

/// The folder the library is written into, beside the document.
pub const PARTS_FOLDER: &str = "typesmith";
/// The line that makes it usable.
const IMPORT: &str = "#import \"typesmith/lib.typ\" as ts";

/// The files of the library.
pub fn part_files() -> [(&'static str, &'static [u8]); 1] {
    [("lib.typ", include_bytes!("../parts/lib.typ"))]
}

/// Whether a document uses the library.
pub fn uses_parts(text: &str) -> bool {
    text.lines().any(|line| line.trim_end() == IMPORT)
}

impl Document {
    /// Puts a chart or subreport at `at`, with what it needs to work. `file`
    /// is used if the document does not name its data yet. Returns its end.
    pub fn insert_part(&mut self, at: usize, code: &str, file: &str) -> Result<usize, EditError> {
        let steps = self.undo_steps();
        let result = self.part_steps(at, code, file);
        match result {
            Ok(_) => self.join_from(steps),
            Err(_) => self.roll_back(steps),
        }
        result
    }

    /// Includes a file at `at`, where its content is to show. Returns its end.
    pub fn insert_include(&mut self, at: usize, path: &str) -> Result<usize, EditError> {
        if path.contains(['"', '\\', '\n']) || self.text().get(..at).is_none() {
            return Err(EditError::Protected);
        }
        self.put_code(at, format!("#include \"{path}\""))
    }

    fn part_steps(&mut self, at: usize, code: &str, file: &str) -> Result<usize, EditError> {
        let end = self.insert_code(at, code)?;
        let end = self.ensure_data(end, file)?;
        if uses_parts(self.text()) {
            return Ok(end);
        }
        let after = definition_end(self.text());
        let written = format!("{IMPORT}{}", self.line_ending());
        let moved = if end >= after {
            end + written.len()
        } else {
            end
        };
        self.splice(after..after, written, end, moved)?;
        Ok(moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Renderer;

    #[test]
    fn a_chart_and_a_subreport_are_laid_out() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join(PARTS_FOLDER)).unwrap();
        for (name, bytes) in part_files() {
            std::fs::write(folder.path().join(PARTS_FOLDER).join(name), bytes).unwrap();
        }
        std::fs::write(
            folder.path().join("a.data.json"),
            r#"{"sales":[{"name":"North","total":1200},{"name":"South","total":"-30.5"}],
                "customers":[{"id":1,"name":"Asha"},{"id":2,"name":"Ravi"}],
                "lines":[{"customer_id":"1","item":"Paper"}]}"#,
        )
        .unwrap();
        let mut document = Document::new("Report\n\n".into());
        let mut at = 8;
        for kind in ["bar-chart", "line-chart", "pie-chart"] {
            let code =
                format!("#ts.{kind}(json(dc-file).sales, label: \"name\", value: \"total\")\n");
            at = document.insert_part(at, &code, "a.data.json").unwrap();
        }
        let code = "#ts.subreport(json(dc-file).customers, json(dc-file).lines, key: \"id\", match: \"customer_id\", (customer, lines) => [\n\n#customer.name has #lines.len().])";
        let at = document.insert_part(at, code, "a.data.json").unwrap();
        // Right after a call over several lines.
        let at = document.insert_include(at, "lib.typ").unwrap();
        assert!(document.text()[..at].ends_with(")#include \"lib.typ\""));
        std::fs::write(folder.path().join("lib.typ"), "End").unwrap();
        assert_eq!(document.text().matches(IMPORT).count(), 1);
        let mut renderer = Renderer::new();
        renderer.set_root(Some(folder.path().to_owned()));
        let bundle = renderer.bundle(document.text()).unwrap();
        let names: Vec<&str> = bundle.files.iter().map(|f| f.0.as_str()).collect();
        assert!(names.contains(&"typesmith/lib.typ"), "{names:?}");
    }
}
