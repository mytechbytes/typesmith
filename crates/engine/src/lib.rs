//! The TypeSmith engine. The `.typ` text is the only document model: it is
//! compiled for display and export, and visual edits are small patches to it.

mod document;
mod layout;
mod structure;

pub use document::{Document, Edit, EditError};
pub use layout::{Diagnostic, Glyph, Page, Renderer};
pub use structure::{Heading, Properties, outline, properties};
