//! Section breaks. A section starts with a marked block that breaks the page,
//! then sets whatever differs from the section before it. Typst carries the
//! rest over, so a section follows the previous one until it is given its own.

use std::ops::Range;

pub(crate) const BEGIN: &str = "// section:begin";
pub(crate) const END: &str = "// section:end";
const BREAK: &str = "#pagebreak(weak: true)";
const RESTART: &str = "#counter(page).update(1)";
/// Lets page numbers find where numbering starts again.
const RESTARTED: &str = "#metadata(none) <page-restart>";
/// Lets headers find the page a section starts on.
const MARK: &str = "#metadata(none) <section>";

/// The parts of a section block.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Section {
    /// `#set page(..)` and `#set columns(..)` lines.
    pub rules: Vec<String>,
    pub header: Option<String>,
    pub restart: bool,
}

/// The blocks that start the second and later sections.
pub(crate) fn blocks(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find(BEGIN).map(|i| from + i) {
        let Some(end) = text[start..].find(END).map(|i| start + i + END.len()) else {
            break;
        };
        out.push(start..end);
        from = end;
    }
    out
}

/// The section that holds `at`, counting from zero.
pub fn section_at(text: &str, at: usize) -> usize {
    blocks(text).iter().filter(|b| b.start <= at).count()
}

/// All of a section's source: its block, or for the first what comes before any.
pub(crate) fn scope(text: &str, section: usize) -> Option<Range<usize>> {
    let blocks = blocks(text);
    match section.checked_sub(1) {
        None => Some(0..blocks.first().map_or(text.len(), |b| b.start)),
        Some(i) => blocks.get(i).cloned(),
    }
}

impl Section {
    pub(crate) fn write(&self, eol: &str) -> String {
        let mut lines = vec![BEGIN, BREAK];
        lines.extend(self.rules.iter().map(String::as_str));
        lines.extend(self.header.as_deref());
        if self.restart {
            lines.extend([RESTART, RESTARTED]);
        }
        lines.extend([MARK, END]);
        lines.join(eol)
    }

    /// Reads a block, or `None` when it was changed by hand.
    pub(crate) fn read(block: &str, eol: &str) -> Option<Section> {
        let mut section = Section::default();
        let mut header: Vec<&str> = Vec::new();
        let mut in_header = false;
        for line in block.split(eol) {
            if line == crate::header::BEGIN {
                in_header = true;
            }
            if in_header {
                header.push(line);
                in_header = line != crate::header::END;
            } else if line.starts_with("#set page(") || line.starts_with("#set columns(") {
                section.rules.push(line.to_owned());
            } else if line == RESTART {
                section.restart = true;
            }
        }
        if !header.is_empty() {
            section.header = Some(header.join(eol));
        }
        (section.write(eol) == block).then_some(section)
    }
}
