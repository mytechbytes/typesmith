//! The TypeSmith engine. The `.typ` text is the only document model: it is
//! compiled for display and export, and visual edits are small patches to it.

mod bundle;
mod citation;
mod code;
mod comment;
mod component;
mod condition;
mod data;
mod document;
mod export;
mod find;
mod format;
mod fragment;
mod header;
mod inline;
mod layout;
mod library;
mod packages;
mod page;
mod paragraph;
mod parts;
mod picture;
mod proof;
mod reference;
mod sample;
mod script;
mod section;
mod settings;
mod structure;
mod styles;
mod symbols;
mod table;
mod track;

pub use bundle::{Bundle, CONNECTIONS};
pub use citation::{Citation, Citations, CiteOp, STYLES, citations};
pub use code::{CODE_FOLDER, Code, CodeKind, CodeOp, DocumentCode, code_files, codes};
pub use comment::{Comment, CommentOp, Message, comments, without_comments};
pub use component::{Component, ComponentOp, Kind, component_at};
pub use condition::{BlockOp, Condition, Watermark, conditions, watermark};
pub use data::{
    DataField, DataOp, DataSetup, ParamType, Parameter, data_fields, data_file, data_lists,
    data_problems, data_setup, is_date, is_path, typed_field,
};
pub use document::{Document, Edit, EditError, Replaced};
pub use export::{ExportFormat, ExportOptions, Exported, page_numbers, unpack, zip};
pub use find::{Query, find};
pub use format::{Case, FormatOp, Styles, styles_of};
pub use fragment::{Block, BlockKind, Run, fragment};
pub use header::{HeaderOp, Region, regions};
pub use inline::{Inline, InlineKind, InlineOp, inline_at};
pub use layout::{Diagnostic, FontFamily, Glyph, Page, Renderer};
pub use layout::{PlacedCell, PlacedCode, PlacedMark, PlacedPicture, PlacedShape};
pub use library::{
    FIELDS, Format, SourceRecord, merge as merge_sources, remove as remove_source,
    save as save_source, sources,
};
pub use packages::{Packages, Template, package_index, templates, templates_in, versions_in};
pub use page::{PageSetup, page_setup};
pub use paragraph::{ListKind, ParagraphOp, paragraph_styles};
pub use parts::{PARTS_FOLDER, part_files, uses_parts};
pub use picture::{Picture, PictureOp, picture_at};
pub use proof::{Counts, DIALECTS, Finding, Fix, Proofer, accessibility, counts, printed};
pub use reference::{
    Contents, ContentsKind, Link, Note, NoteKind, Numbering, ReferenceOp, References, Show, Target,
    TargetKind, references,
};
pub use sample::{GST_INVOICE_DATA, gst_invoice};
pub use script::{CodeField, CodeItem, CodeItemKind, code_items};
pub use section::section_at;
pub use settings::{Setting, SettingKind, Settings, template_settings};
pub use structure::{Heading, Properties, outline, properties};
pub use styles::{StyleInfo, StyleOp, style_list};
pub use symbols::{Named, symbols};
pub use table::{
    CellMove, ClipCell, Edge, Group, GroupState, HiddenRow, Line, RepeatState, Rule, TableClip,
    TableLook, TableOp, TableState, table_at, table_copy,
};
pub use track::{Reviewer, TrackOp, Tracked, Tracking, tracking};
