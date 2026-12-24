//! Citations and the list of works, both Typst's own.

use std::ops::Range;

use serde::{Deserialize, Serialize};
use typst_syntax::ast;
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::document::{Document, EditError};
use crate::library::Format;
use crate::picture::quoted;

/// Offered in the Studio. IEEE is Typst's own choice and is not written.
pub const STYLES: [&str; 6] = [
    "ieee",
    "apa",
    "chicago-author-date",
    "mla",
    "harvard-cite-them-right",
    "vancouver",
];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Citation {
    pub from: usize,
    pub to: usize,
    pub key: String,
    /// Where in the work, such as `p. 4`, as markup.
    pub supplement: Option<String>,
    /// The author is named in the sentence.
    pub prose: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Citations {
    /// The file of sources the document names.
    pub file: Option<String>,
    pub style: Option<String>,
    pub cites: Vec<Citation>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum CiteOp {
    /// Cites at `at`; `file` names the sources if the document does not yet.
    Cite {
        at: usize,
        key: String,
        supplement: Option<String>,
        prose: bool,
        file: String,
    },
    Style {
        style: String,
    },
    /// Removes the citation that starts at `at`.
    Remove {
        at: usize,
    },
}

fn write_cite(key: &str, supplement: Option<&str>, prose: bool) -> String {
    let mut args = format!("<{key}>");
    if let Some(supplement) = supplement {
        args.push_str(&format!(", supplement: [{supplement}]"));
    }
    if prose {
        args.push_str(", form: \"prose\"");
    }
    format!("#cite({args})")
}

fn write_list(file: &str, style: Option<&str>) -> String {
    let style = style.map_or(String::new(), |s| format!(", style: {}", quoted(s)));
    format!("#bibliography({}{style})", quoted(file))
}

/// The `bibliography` call written as this module writes it, with its file and
/// style.
fn list_of(text: &str) -> Option<(Range<usize>, String, Option<String>)> {
    fn walk(node: &LinkedNode, text: &str) -> Option<(Range<usize>, String, Option<String>)> {
        if node.kind() == SyntaxKind::FuncCall
            && text[..node.offset()].ends_with('#')
            && let Some(call) = node.get().cast::<ast::FuncCall>()
            && let ast::Expr::Ident(name) = call.callee()
            && name.as_str() == "bibliography"
        {
            let mut file = None;
            let mut style = None;
            for arg in call.args().items() {
                match arg {
                    ast::Arg::Pos(ast::Expr::Str(s)) => file = Some(s.get().to_string()),
                    ast::Arg::Named(n) if n.name().as_str() == "style" => {
                        if let ast::Expr::Str(s) = n.expr() {
                            style = Some(s.get().to_string());
                        }
                    }
                    _ => {}
                }
            }
            return Some((node.offset() - 1..node.range().end, file?, style));
        }
        node.children().find_map(|c| walk(&c, text))
    }
    let source = Source::detached(text);
    walk(&LinkedNode::new(source.root()), text)
}

/// Whether there is a `cite` call or an `@` reference anywhere.
fn cites_anything(text: &str) -> bool {
    fn walk(node: &LinkedNode) -> bool {
        node.kind() == SyntaxKind::Ref
            || node.get().cast::<ast::FuncCall>().is_some_and(
                |call| matches!(call.callee(), ast::Expr::Ident(n) if n.as_str() == "cite"),
            )
            || node.children().any(|c| walk(&c))
    }
    walk(&LinkedNode::new(Source::detached(text).root()))
}

/// Whether the expression at `from` is the list of works.
pub(crate) fn is_list(text: &str, from: usize) -> bool {
    list_of(text).is_some_and(|list| list.0.start == from)
}

pub fn citations(text: &str) -> Citations {
    fn walk(node: &LinkedNode, text: &str, out: &mut Vec<Citation>) {
        if node.kind() == SyntaxKind::FuncCall
            && text[..node.offset()].ends_with('#')
            && let Some(call) = node.get().cast::<ast::FuncCall>()
            && let ast::Expr::Ident(name) = call.callee()
            && name.as_str() == "cite"
        {
            let range = node.offset() - 1..node.range().end;
            let source = &text[range.clone()];
            if let Some((key, rest)) = source
                .strip_prefix("#cite(<")
                .and_then(|r| r.split_once('>'))
            {
                let prose = rest.ends_with(", form: \"prose\")");
                let supplement = rest.split_once(", supplement: [").and_then(|(_, s)| {
                    let end = if prose { "], form: \"prose\")" } else { "])" };
                    s.strip_suffix(end)
                });
                if write_cite(key, supplement, prose) == source {
                    out.push(Citation {
                        from: range.start,
                        to: range.end,
                        key: key.to_owned(),
                        supplement: supplement.map(str::to_owned),
                        prose,
                    });
                }
            }
        }
        for child in node.children() {
            walk(&child, text, out);
        }
    }
    let source = Source::detached(text);
    let mut cites = Vec::new();
    walk(&LinkedNode::new(source.root()), text, &mut cites);
    let (file, style) = match list_of(text) {
        Some((_, file, style)) => (Some(file), style),
        None => (None, None),
    };
    Citations { file, style, cites }
}

impl Document {
    /// Returns where the caret now is.
    pub fn cite(&mut self, op: &CiteOp, cursor: usize) -> Result<usize, EditError> {
        match op {
            CiteOp::Cite {
                at,
                key,
                supplement,
                prose,
                file,
            } => {
                let supplement = supplement.as_deref().filter(|s| !s.is_empty());
                let written = write_cite(key, supplement, *prose);
                // The key and the page must both read back as written.
                let found = citations(&written).cites;
                if found.len() != 1
                    || found[0].key != *key
                    || Format::of(file).is_none()
                    || self.text().get(..*at).is_none()
                {
                    return Err(EditError::Protected);
                }
                self.check(*at)?;
                let steps = self.undo_steps();
                let end = at + written.len();
                let mut written = written;
                if self.text()[*at..].starts_with(['.', '(', '[']) {
                    written.push(';');
                }
                self.splice(*at..*at, written, *at, end)?;
                if list_of(self.text()).is_none() {
                    let eol = self.line_ending();
                    let gap = if self.text().ends_with('\n') {
                        eol.to_owned()
                    } else {
                        eol.repeat(2)
                    };
                    let list = format!("{gap}{}{eol}", write_list(file, None));
                    let len = self.text().len();
                    self.splice(len..len, list, end, end)?;
                }
                self.join_from(steps);
                Ok(end)
            }
            CiteOp::Style { style } => {
                let (range, file, _) = list_of(self.text()).ok_or(EditError::Protected)?;
                if !STYLES.contains(&style.as_str()) {
                    return Err(EditError::Protected);
                }
                let style = Some(style.as_str()).filter(|&s| s != STYLES[0]);
                let written = write_list(&file, style);
                let after = if cursor >= range.end {
                    cursor - range.len() + written.len()
                } else {
                    cursor.min(range.start)
                };
                if self.text()[range.clone()] != written {
                    self.splice(range, written, cursor, after)?;
                }
                Ok(after)
            }
            CiteOp::Remove { at } => self.remove_citation(*at, cursor),
        }
    }

    fn remove_citation(&mut self, at: usize, cursor: usize) -> Result<usize, EditError> {
        let found = citations(self.text())
            .cites
            .into_iter()
            .find(|c| c.from == at)
            .ok_or(EditError::Protected)?;
        let mut range = found.from..found.to;
        if self.text()[range.end..].starts_with(';') {
            range.end += 1;
        }
        let after = if cursor >= range.end {
            cursor - range.len()
        } else {
            cursor.min(range.start)
        };
        let steps = self.undo_steps();
        self.splice(range, String::new(), cursor, after)?;
        let after = self.drop_unused_list(after)?;
        self.join_from(steps);
        Ok(after)
    }

    /// An empty list of works goes with the last citation, if it still stands at
    /// the end as it was written and nothing else cites.
    fn drop_unused_list(&mut self, cursor: usize) -> Result<usize, EditError> {
        let text = self.text();
        let Some((range, file, style)) = list_of(text) else {
            return Ok(cursor);
        };
        if text[range.clone()] != write_list(&file, style.as_deref())
            || !text[range.end..].trim().is_empty()
            || cites_anything(text)
        {
            return Ok(cursor);
        }
        // With the blank line before it, keeping the last line's ending.
        let kept = text[..range.start].trim_end().len();
        let eol = self.line_ending();
        let end = if kept == 0 { "" } else { eol };
        let after = cursor.min(kept);
        let len = text.len();
        self.splice(kept..len, end.to_owned(), cursor, after)?;
        Ok(after)
    }

    /// Backspace or Delete beside a citation removes the whole of it.
    pub(crate) fn remove_cite(
        &mut self,
        at: usize,
        backward: bool,
    ) -> Option<Result<usize, EditError>> {
        let text = self.text();
        let cite = citations(text).cites.into_iter().find(|c| {
            if backward {
                c.to == at || c.to + 1 == at && text[c.to..].starts_with(';')
            } else {
                c.from == at
            }
        })?;
        Some(self.remove_citation(cite.from, at))
    }
}
