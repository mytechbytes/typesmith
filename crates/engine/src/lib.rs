//! The TypeSmith engine. The `.typ` text is the only document model: it is
//! compiled for display and export, and visual edits are small patches to it.

mod document;
mod format;
mod fragment;
mod layout;
mod paragraph;
mod structure;

pub use document::{Document, Edit, EditError};
pub use format::{Case, FormatOp, Styles, styles_of};
pub use fragment::{Block, BlockKind, Run, fragment};
pub use layout::{Diagnostic, FontFamily, Glyph, Page, Renderer};
pub use paragraph::{ListKind, ParagraphOp, paragraph_styles};
pub use structure::{Heading, Properties, outline, properties};
