use crate::code::{self, CODE_FOLDER, Code, DocumentCode, code_files};
use crate::component::{self, Component};
use crate::data;
use crate::inline::{self, Inline};
use crate::packages::Packages;
use crate::picture::{self, Picture};
use crate::table;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use typst::diag::{FileError, FileResult, PackageError, Severity, SourceDiagnostic};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::introspection::Tag;
use typst::layout::FrameKind;
use typst::layout::{Frame, FrameItem, Point, Transform};
use typst::syntax::ast::{self, AstNode};
use typst::syntax::package::PackageSpec;
use typst::syntax::{
    FileId, LinkedNode, RootedPath, Side, Source, SyntaxKind, VirtualPath, VirtualRoot,
};
use typst::text::{Font, FontBook, FontInfo, TextItem};
use typst::utils::LazyHash;
use typst::visualize::Geometry;
use typst::{Library, LibraryExt, World, WorldExt};
use typst_kit::datetime::Time;
use typst_kit::fonts::FontStore;
use typst_layout::PagedDocument;

/// One shaped glyph that maps back to editable source. Lengths are in points.
#[derive(Debug, Serialize)]
pub struct Glyph {
    pub x: f64,
    /// Baseline.
    pub y: f64,
    pub width: f64,
    pub size: f64,
    /// Source byte range.
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Serialize)]
pub struct PlacedPicture {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// The source of its expression.
    pub from: usize,
    pub to: usize,
    pub picture: Picture,
}

/// A shape or divider on a page, in points, and the source of its expression.
#[derive(Debug, Serialize)]
pub struct PlacedShape {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub from: usize,
    pub to: usize,
    pub shape: Component,
}

/// A checkbox or other indicator on a page.
#[derive(Debug, Serialize)]
pub struct PlacedMark {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub from: usize,
    pub to: usize,
    pub mark: Inline,
}

/// A QR code or barcode drawn on a page.
#[derive(Debug, Clone, Serialize)]
pub struct PlacedCode {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub from: usize,
    pub to: usize,
    pub code: Code,
}

/// A table cell on a page.
#[derive(Debug, Serialize)]
pub struct PlacedCell {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// The source inside its brackets.
    pub from: usize,
    pub to: usize,
    /// Where its table starts, and where it sits in it.
    pub table: usize,
    pub row: usize,
    pub column: usize,
    pub rows: usize,
    pub columns: usize,
}

#[derive(Debug, Serialize)]
pub struct Page {
    pub width: f64,
    pub height: f64,
    /// Changes when the page picture changes.
    pub hash: String,
    pub svg: String,
    pub glyphs: Vec<Glyph>,
    /// Which section the page belongs to, counting from zero.
    pub section: usize,
    pub pictures: Vec<PlacedPicture>,
    pub shapes: Vec<PlacedShape>,
    pub marks: Vec<PlacedMark>,
    pub codes: Vec<PlacedCode>,
    pub cells: Vec<PlacedCell>,
}

#[derive(Debug, Serialize)]
pub struct Diagnostic {
    pub error: bool,
    pub message: String,
    pub hints: Vec<String>,
    /// The file the message is about. `None` means the open document.
    pub file: Option<String>,
    /// The function call containing the location, such as `table`.
    pub context: Option<String>,
    /// 1-based, absent when the message has no source location.
    pub line: Option<usize>,
    pub column: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct FontFamily {
    pub name: String,
    pub bundled: bool,
}

/// The families that every renderer has.
pub(crate) fn carried_families() -> Vec<String> {
    typst_kit::fonts::embedded()
        .chain(bundled())
        .map(|(_, info)| info.family)
        .collect()
}

/// Typst's own fonts and TypeSmith's.
fn carried() -> FontStore {
    let mut fonts = FontStore::new();
    fonts.extend(typst_kit::fonts::embedded());
    fonts.extend(bundled());
    fonts
}

/// The fonts that ship with TypeSmith, besides those built into Typst.
fn bundled() -> impl Iterator<Item = (Font, FontInfo)> {
    macro_rules! font {
        ($name:literal) => {
            include_bytes!(concat!("../fonts/", $name, ".ttf")) as &[u8]
        };
    }
    [
        font!("NotoSans-Regular"),
        font!("NotoSans-Bold"),
        font!("NotoSans-Italic"),
        font!("NotoSans-BoldItalic"),
        font!("NotoSansDevanagari-Regular"),
        font!("NotoSansDevanagari-Bold"),
        font!("NotoSerifDevanagari-Regular"),
        font!("NotoSerifDevanagari-Bold"),
        // Typst turns to this family for emoji before the system's own.
        font!("NotoColorEmoji"),
    ]
    .into_iter()
    .flat_map(|data| Font::iter(Bytes::new(data)))
    .map(|font| {
        let info = font.info().clone();
        (font, info)
    })
}

/// Compiles one document. Files are read from `root`, the document's folder.
pub struct Renderer {
    library: LazyHash<Library>,
    fonts: FontStore,
    main: Source,
    root: Option<PathBuf>,
    packages: Packages,
    time: Time,
    /// Files given in memory, read in place of those in the root folder.
    files: HashMap<String, Bytes>,
    /// The files asked for, while they are being noted.
    asked: Mutex<Option<HashSet<FileId>>>,
}

impl Renderer {
    pub fn new() -> Self {
        let mut fonts = carried();
        fonts.extend(typst_kit::fonts::system());
        Self::with_fonts(fonts)
    }

    /// A renderer that ignores the fonts of this computer, so that output is
    /// the same on every one. `folder` adds fonts of its own.
    pub fn without_system_fonts(folder: Option<&Path>) -> Self {
        let mut fonts = carried();
        if let Some(folder) = folder {
            fonts.extend(typst_kit::fonts::scan(folder));
        }
        Self::with_fonts(fonts)
    }

    fn with_fonts(fonts: FontStore) -> Self {
        let path = VirtualPath::new("main.typ").expect("static path is valid");
        let id = RootedPath::new(VirtualRoot::Project, path).intern();
        Self {
            library: LazyHash::new(Library::default()),
            fonts,
            main: Source::new(id, String::new()),
            root: None,
            packages: Packages::default(),
            time: Time::system(),
            files: HashMap::new(),
            asked: Mutex::new(None),
        }
    }

    /// Font families by name. Bundled fonts give the same output everywhere.
    pub fn fonts(&self) -> Vec<FontFamily> {
        let carried: Vec<String> = typst_kit::fonts::embedded()
            .chain(bundled())
            .map(|(_, info)| info.family)
            .collect();
        self.fonts
            .book()
            .families()
            .map(|(name, _)| FontFamily {
                bundled: carried.iter().any(|c| c == name),
                name: name.to_owned(),
            })
            .collect()
    }

    pub fn set_packages(&mut self, packages: Packages) {
        self.packages = packages;
    }

    pub fn set_root(&mut self, root: Option<PathBuf>) {
        self.root = root;
    }

    /// Gives the contents of a file, such as the data, without writing it.
    /// `false` if the path does not stay inside the root folder.
    pub fn set_file(&mut self, path: &str, bytes: Vec<u8>) -> bool {
        let Ok(path) = VirtualPath::new(path) else {
            return false;
        };
        let name = path.get_without_slash().to_owned();
        self.files.insert(name, Bytes::new(bytes));
        true
    }

    pub(crate) fn root(&self) -> Option<PathBuf> {
        self.root.clone()
    }

    pub(crate) fn package_folder(&self, spec: &PackageSpec) -> Option<PathBuf> {
        self.packages.find(spec)
    }

    /// Starts noting the files that are asked for.
    pub(crate) fn record(&mut self) {
        self.asked = Mutex::new(Some(HashSet::new()));
    }

    /// The files asked for since `record`.
    pub(crate) fn recorded(&mut self) -> HashSet<FileId> {
        let asked = self.asked.get_mut().ok().and_then(Option::take);
        asked.unwrap_or_default()
    }

    pub fn clear_files(&mut self) {
        self.files.clear();
    }

    /// Frees cached work that recent documents did not use.
    pub fn forget() {
        comemo::evict(10);
    }

    /// Lays out `text`. The pages are `None` when it has errors.
    pub fn render(&mut self, text: &str) -> (Option<Vec<Page>>, Vec<Diagnostic>) {
        let (document, diagnostics) = self.compile(text);
        let mut drawn = component::all(self.main.text());
        drawn.retain(|f| f.component.kind.is_drawn());
        let mut indicators = inline::all(self.main.text());
        indicators.retain(|f| f.item.kind.is_drawn());
        let coded = code::codes(self.main.text());
        let written: Vec<_> = table::all(self.main.text())
            .iter()
            .flat_map(|t| t.cells().collect::<Vec<_>>())
            .collect();
        let pages = document.map(|document| {
            let options = typst_svg::SvgOptions::default();
            // The pages on which sections after the first start.
            use typst::introspection::Introspector;
            let starts: Vec<usize> =
                typst::foundations::Label::new(typst::utils::PicoStr::intern("section"))
                    .map(|label| {
                        let found = document
                            .introspector()
                            .query(&typst::foundations::Selector::Label(label));
                        found
                            .iter()
                            .filter_map(|c| document.introspector().position(c.location()?))
                            .map(|p| p.page.get() - 1)
                            .collect()
                    })
                    .unwrap_or_default();
            document
                .pages()
                .iter()
                .enumerate()
                .map(|(number, page)| {
                    let svg = typst_svg::svg(page, &options);
                    let mut hasher = DefaultHasher::new();
                    svg.hash(&mut hasher);
                    let mut glyphs = Vec::new();
                    self.collect(&page.frame, Transform::identity(), &mut glyphs);
                    let mut pictures = Vec::new();
                    self.collect_pictures(&page.frame, Transform::identity(), &mut pictures);
                    let mut shapes = Vec::new();
                    self.collect_shapes(&page.frame, Transform::identity(), &drawn, &mut shapes);
                    let mut marks = Vec::new();
                    self.collect_marks(&page.frame, Transform::identity(), &indicators, &mut marks);
                    // A tick is part of its box, not text to put the caret in.
                    glyphs.retain(|g| {
                        !marks
                            .iter()
                            .any(|m: &PlacedMark| m.from <= g.start && g.end <= m.to)
                    });
                    let mut cells = Vec::new();
                    self.collect_cells(&page.frame, Transform::identity(), &written, &mut cells);
                    self.fill_empty(&cells, &mut glyphs);
                    let mut placed = Vec::new();
                    self.collect_codes(&page.frame, Transform::identity(), &coded, &mut placed);
                    Page {
                        width: page.frame.width().to_pt(),
                        height: page.frame.height().to_pt(),
                        hash: format!("{:016x}", hasher.finish()),
                        svg,
                        glyphs,
                        pictures,
                        shapes,
                        marks,
                        codes: placed,
                        cells,
                        section: starts.iter().filter(|s| **s <= number).count(),
                    }
                })
                .collect()
        });
        comemo::evict(10);
        (pages, diagnostics)
    }

    /// The text of each cell or line on the first page outside the header and
    /// footer of a table, for checking what data came out as.
    pub fn printed(&mut self, text: &str) -> Vec<String> {
        fn walk(frame: &Frame, out: &mut Vec<String>) {
            for (_, item) in frame.items() {
                match item {
                    FrameItem::Group(group) => walk(&group.frame, out),
                    FrameItem::Text(text) => out.push(text.text.to_string()),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        if let Some(page) = self
            .compile(text)
            .0
            .as_ref()
            .and_then(|d| d.pages().first())
        {
            walk(&page.frame, &mut out);
        }
        out
    }

    /// The value of the `metadata` that carries `label`, as text.
    pub fn label(&mut self, text: &str, label: &str) -> Option<String> {
        use typst::introspection::Introspector;
        let document = self.compile(text).0?;
        let label = typst::foundations::Label::new(typst::utils::PicoStr::intern(label))?;
        let found = document
            .introspector()
            .query(&typst::foundations::Selector::Label(label));
        let value = found.first()?.get_by_name("value").ok()?;
        value.cast::<typst::foundations::Str>().ok().map(Into::into)
    }

    pub fn pdf(&mut self, text: &str) -> Result<Vec<u8>, Vec<Diagnostic>> {
        let (document, diagnostics) = self.compile(text);
        let Some(document) = document else {
            return Err(diagnostics);
        };
        typst_pdf::pdf(&document, &Default::default())
            .map_err(|errors| errors.iter().map(|e| self.diagnostic(e)).collect())
    }

    /// `pdf`, keeping what the compiler warned about.
    pub fn pdf_with_warnings(
        &mut self,
        text: &str,
    ) -> Result<(Vec<u8>, Vec<Diagnostic>), Vec<Diagnostic>> {
        let (document, diagnostics) = self.compile(text);
        let Some(document) = document else {
            return Err(diagnostics);
        };
        match typst_pdf::pdf(&document, &Default::default()) {
            Ok(bytes) => Ok((bytes, diagnostics)),
            Err(errors) => Err(errors.iter().map(|e| self.diagnostic(e)).collect()),
        }
    }

    pub(crate) fn compile(&mut self, text: &str) -> (Option<PagedDocument>, Vec<Diagnostic>) {
        // `replace` reparses only the changed part, which keeps compiles incremental.
        self.main.replace(text);
        self.time.reset();
        let result = typst::compile::<PagedDocument>(self);
        let mut diagnostics: Vec<_> = result.warnings.iter().map(|w| self.diagnostic(w)).collect();
        match result.output {
            Ok(document) => (Some(document), diagnostics),
            Err(errors) => {
                diagnostics.extend(errors.iter().map(|e| self.diagnostic(e)));
                (None, diagnostics)
            }
        }
    }

    fn diagnostic(&self, source: &SourceDiagnostic) -> Diagnostic {
        let file = source.span.id().filter(|id| *id != self.main.id());
        // Imported files are read again to place the message in them.
        let other = file.and_then(|id| World::source(self, id).ok());
        let target = match file {
            Some(_) => other.as_ref(),
            None => Some(&self.main),
        };
        let range = self.range(source.span);
        let position = target.zip(range.as_ref()).and_then(|(target, range)| {
            let lines = target.lines();
            Some((
                lines.byte_to_line(range.start)? + 1,
                lines.byte_to_column(range.start)? + 1,
            ))
        });
        Diagnostic {
            error: source.severity == Severity::Error,
            message: source.message.to_string(),
            hints: source.hints.iter().map(|h| h.v.to_string()).collect(),
            file: file.map(|id| id.get().vpath().get_without_slash().to_owned()),
            context: target
                .zip(range)
                .and_then(|(target, range)| enclosing_call(target, range.start)),
            line: position.map(|p| p.0),
            column: position.map(|p| p.1),
        }
    }

    fn collect(&self, frame: &Frame, transform: Transform, out: &mut Vec<Glyph>) {
        for (position, item) in frame.items() {
            let local = transform.pre_concat(Transform::translate(position.x, position.y));
            match item {
                FrameItem::Group(group) => {
                    self.collect(&group.frame, local.pre_concat(group.transform), out)
                }
                FrameItem::Text(text) => self.collect_text(text, local, out),
                _ => {}
            }
        }
    }

    fn collect_pictures(&self, frame: &Frame, transform: Transform, out: &mut Vec<PlacedPicture>) {
        for (position, item) in frame.items() {
            let local = transform.pre_concat(Transform::translate(position.x, position.y));
            match item {
                FrameItem::Group(group) => {
                    self.collect_pictures(&group.frame, local.pre_concat(group.transform), out)
                }
                FrameItem::Image(_, size, span) => {
                    let Some(node) = self.main.find(*span) else {
                        continue;
                    };
                    let Some((range, picture)) = picture::expression(&node, self.main.text())
                    else {
                        continue;
                    };
                    let origin = Point::zero().transform(local);
                    out.push(PlacedPicture {
                        x: origin.x.to_pt(),
                        y: origin.y.to_pt(),
                        width: size.x.to_pt(),
                        height: size.y.to_pt(),
                        from: range.start,
                        to: range.end,
                        picture,
                    });
                }
                _ => {}
            }
        }
    }

    fn collect_shapes(
        &self,
        frame: &Frame,
        transform: Transform,
        drawn: &[component::Found],
        out: &mut Vec<PlacedShape>,
    ) {
        for (position, item) in frame.items() {
            let local = transform.pre_concat(Transform::translate(position.x, position.y));
            match item {
                FrameItem::Group(group) => {
                    let inner = local.pre_concat(group.transform);
                    self.collect_shapes(&group.frame, inner, drawn, out)
                }
                FrameItem::Shape(shape, span) => {
                    let Some(node) = self.main.find(*span) else {
                        continue;
                    };
                    let Some(found) = drawn.iter().find(|f| f.range.contains(&node.offset()))
                    else {
                        continue;
                    };
                    if out.iter().any(|p| p.from == found.range.start) {
                        continue;
                    }
                    let origin = Point::zero().transform(local);
                    let bounds = shape.geometry.bbox(None);
                    out.push(PlacedShape {
                        x: (origin.x + bounds.min.x).to_pt(),
                        y: (origin.y + bounds.min.y).to_pt(),
                        width: (bounds.max.x - bounds.min.x).to_pt(),
                        height: (bounds.max.y - bounds.min.y).to_pt(),
                        from: found.range.start,
                        to: found.range.end,
                        shape: found.component.clone(),
                    });
                }
                _ => {}
            }
        }
    }

    fn collect_marks(
        &self,
        frame: &Frame,
        transform: Transform,
        indicators: &[inline::Found],
        out: &mut Vec<PlacedMark>,
    ) {
        for (position, item) in frame.items() {
            let local = transform.pre_concat(Transform::translate(position.x, position.y));
            match item {
                FrameItem::Group(group) => {
                    let inner = local.pre_concat(group.transform);
                    self.collect_marks(&group.frame, inner, indicators, out)
                }
                FrameItem::Shape(shape, span) => {
                    let Some(node) = self.main.find(*span) else {
                        continue;
                    };
                    let Some(found) = indicators.iter().find(|f| f.range.contains(&node.offset()))
                    else {
                        continue;
                    };
                    let origin = Point::zero().transform(local);
                    let bounds = shape.geometry.bbox(None);
                    let (left, top) = (
                        (origin.x + bounds.min.x).to_pt(),
                        (origin.y + bounds.min.y).to_pt(),
                    );
                    let (right, bottom) = (
                        (origin.x + bounds.max.x).to_pt(),
                        (origin.y + bounds.max.y).to_pt(),
                    );
                    // One indicator may be drawn as several shapes.
                    match out.iter_mut().find(|m| m.from == found.range.start) {
                        Some(mark) => {
                            let far = (
                                right.max(mark.x + mark.width),
                                bottom.max(mark.y + mark.height),
                            );
                            (mark.x, mark.y) = (mark.x.min(left), mark.y.min(top));
                            (mark.width, mark.height) = (far.0 - mark.x, far.1 - mark.y);
                        }
                        None => out.push(PlacedMark {
                            x: left,
                            y: top,
                            width: right - left,
                            height: bottom - top,
                            from: found.range.start,
                            to: found.range.end,
                            mark: found.item.clone(),
                        }),
                    }
                }
                _ => {}
            }
        }
    }

    /// A code puts a marker at its top left corner.
    fn collect_codes(
        &self,
        frame: &Frame,
        transform: Transform,
        coded: &[DocumentCode],
        out: &mut Vec<PlacedCode>,
    ) {
        for (position, item) in frame.items() {
            let local = transform.pre_concat(Transform::translate(position.x, position.y));
            match item {
                FrameItem::Group(group) => {
                    let inner = local.pre_concat(group.transform);
                    self.collect_codes(&group.frame, inner, coded, out)
                }
                FrameItem::Tag(Tag::Start(content, _)) if content.elem().name() == "metadata" => {
                    let Some(range) = WorldExt::range(self, content.span()) else {
                        continue;
                    };
                    let Some(found) = code::range_at(coded, range.start) else {
                        continue;
                    };
                    let Some(found) = coded.iter().find(|c| c.from == found.start) else {
                        continue;
                    };
                    let origin = Point::zero().transform(local);
                    let points = |cm: f64| cm * 72.0 / 2.54;
                    out.push(PlacedCode {
                        x: origin.x.to_pt(),
                        y: origin.y.to_pt(),
                        width: points(found.code.width),
                        height: points(found.code.height),
                        from: found.from,
                        to: found.to,
                        code: found.code.clone(),
                    });
                }
                _ => {}
            }
        }
    }

    /// Typst marks where each cell starts; its size runs to the next column
    /// and row.
    fn collect_cells(
        &self,
        frame: &Frame,
        transform: Transform,
        written: &[table::Written],
        out: &mut Vec<PlacedCell>,
    ) {
        if written.is_empty() {
            return;
        }
        let mut here: Vec<(Point, &table::Written)> = Vec::new();
        // The borders drawn in this frame: where each starts and ends.
        let mut lines: Vec<(Point, Point)> = Vec::new();
        for (position, item) in frame.items() {
            let local = transform.pre_concat(Transform::translate(position.x, position.y));
            match item {
                FrameItem::Group(group) => {
                    let inner = local.pre_concat(group.transform);
                    self.collect_cells(&group.frame, inner, written, out)
                }
                FrameItem::Shape(shape, _) => {
                    if let Geometry::Line(to) = shape.geometry {
                        let from = Point::zero().transform(local);
                        lines.push((from, to.transform(local)));
                    }
                }
                FrameItem::Tag(Tag::Start(content, _)) if content.elem().name() == "cell" => {
                    let Some(range) = WorldExt::range(self, content.span()) else {
                        continue;
                    };
                    let cell = written
                        .iter()
                        // The element points at the text in the brackets, at
                        // the brackets, or at the whole `table.cell` call.
                        .filter(|c| {
                            let end = c.body.end + 1;
                            c.body.start <= range.start + 1 && range.end <= end
                                || range.start <= c.body.start && range.end == end
                        })
                        .min_by_key(|c| c.body.len());
                    if let Some(cell) = cell {
                        here.push((Point::zero().transform(local), cell));
                    }
                }
                _ => {}
            }
        }
        let origin = Point::zero().transform(transform);
        let right = (origin.x + frame.width()).to_pt();
        let bottom = (origin.y + frame.height()).to_pt();
        // Typst may put the rest of a table straight into the page, where
        // the frame's edges are not the table's.
        let page = frame.kind() == FrameKind::Hard;
        for (point, cell) in &here {
            let (x, y) = (point.x.to_pt(), point.y.to_pt());
            let table = || here.iter().filter(|h| h.1.table == cell.table);
            // The nearest cell of this table that starts past this one's end.
            let past = |end: usize, value: fn(&(Point, &table::Written)) -> (usize, f64)| {
                table()
                    .map(value)
                    .filter(|(number, _)| *number >= end)
                    .map(|(_, at)| at)
                    .reduce(f64::min)
            };
            // Failing that, the border that closes this cell.
            let border = |across: bool| {
                lines
                    .iter()
                    .filter_map(|(from, to)| {
                        let (from, to) = (
                            (from.x.to_pt(), from.y.to_pt()),
                            (to.x.to_pt(), to.y.to_pt()),
                        );
                        let (at, other, start, end, past) = if across {
                            (from.0, to.0, from.1, to.1, (x, y))
                        } else {
                            (from.1, to.1, from.0, to.0, (y, x))
                        };
                        let (edge, near) = past;
                        ((at - other).abs() < 0.1
                            && at > edge + 3.0
                            && start <= near + 2.0
                            && end >= near + 2.0)
                            .then_some(at)
                    })
                    .reduce(f64::min)
            };
            let far = past(cell.column + cell.columns, |h| (h.1.column, h.0.x.to_pt()))
                .or_else(|| border(true))
                .unwrap_or_else(|| {
                    // The margins are taken to be the same on both sides.
                    let left = table().map(|h| h.0.x.to_pt()).fold(x, f64::min);
                    if page { right - left } else { right }
                });
            // A repeating row is followed by itself, so look down the page.
            let below = if cell.repeated {
                table()
                    .map(|h| h.0.y.to_pt())
                    .filter(|other| *other > y + 0.5)
                    .reduce(f64::min)
            } else {
                past(cell.row + cell.rows, |h| (h.1.row, h.0.y.to_pt()))
            };
            let low = below
                .filter(|l| *l > y)
                .or_else(|| border(false))
                .unwrap_or_else(|| {
                    let above = table()
                        .map(|h| h.0.y.to_pt())
                        .filter(|other| *other < y - 0.5)
                        .reduce(f64::max);
                    match above {
                        Some(above) if page => y + (y - above),
                        _ => bottom,
                    }
                });
            out.push(PlacedCell {
                x,
                y,
                width: far - x,
                height: low - y,
                from: cell.body.start,
                to: cell.body.end,
                table: cell.table,
                row: cell.row,
                column: cell.column,
                rows: cell.rows,
                columns: cell.columns,
            });
        }
    }

    /// Gives an empty cell somewhere for the caret to be.
    fn fill_empty(&self, cells: &[PlacedCell], glyphs: &mut Vec<Glyph>) {
        for cell in cells {
            let empty = self
                .main
                .text()
                .get(cell.from..cell.to)
                .is_some_and(|t| t.trim().is_empty());
            if empty && !glyphs.iter().any(|g| g.start == cell.from) {
                let size = (cell.height - 2.0).clamp(4.0, 11.0);
                glyphs.push(Glyph {
                    x: cell.x + (cell.width / 2.0).min(7.0),
                    y: cell.y + cell.height / 2.0 + size * 0.35,
                    width: 0.0,
                    size,
                    start: cell.from,
                    end: cell.from,
                });
            }
        }
    }

    fn collect_text(&self, item: &TextItem, transform: Transform, out: &mut Vec<Glyph>) {
        let origin = Point::zero().transform(transform);
        let mut x = origin.x.to_pt();
        for glyph in &item.glyphs {
            let width = glyph.x_advance.at(item.size).to_pt();
            if let Some(range) = self.source_range(item, glyph) {
                out.push(Glyph {
                    x,
                    y: origin.y.to_pt(),
                    width,
                    size: item.size.to_pt(),
                    start: range.start,
                    end: range.end,
                });
            }
            x += width;
        }
    }

    /// The source bytes a glyph was typed as, if it came from prose.
    fn source_range(
        &self,
        item: &TextItem,
        glyph: &typst::text::Glyph,
    ) -> Option<std::ops::Range<usize>> {
        let (span, offset) = glyph.span;
        let node = self.main.find(span)?;
        match node.kind() {
            SyntaxKind::Text => {
                let start = node.range().start + usize::from(offset);
                let shown = item.text.get(glyph.range())?;
                // Text changed by a rule (for example upper case) is not mapped.
                (self.main.text().get(start..start + shown.len()) == Some(shown))
                    .then(|| start..start + shown.len())
            }
            SyntaxKind::Space
            | SyntaxKind::Escape
            | SyntaxKind::Shorthand
            | SyntaxKind::SmartQuote => Some(node.range()),
            SyntaxKind::FuncCall => {
                // A data field stands for its whole call.
                if let Some(start) = node.range().start.checked_sub(1)
                    && let Some(source) = self.main.text().get(start..node.range().end)
                    && data::parse(source).is_some()
                {
                    return Some(start..node.range().end);
                }
                // A page number stands for the whole `#context` expression.
                let mut parent = node.parent();
                while let Some(found) = parent {
                    if found.kind() == SyntaxKind::Contextual {
                        let range = found.range().start.checked_sub(1)?..found.range().end;
                        return is_page_field(self.main.text().get(range.clone())?)
                            .then_some(range);
                    }
                    parent = found.parent();
                }
                None
            }
            _ => None,
        }
    }
}

// Typst's page counter, allowing for sections that restart it. A header is laid
// out before its page's restart takes effect, so that page is known to be 1 by
// its marker. A total covers the pages up to the next restart.
const THIS_PAGE: &str = "if query(<page-restart>).any(m => m.location().page() == here().page()) \
                         { 1 } else { counter(page).get().first() }";

/// The formats a page number can take.
pub(crate) const PAGE_FORMATS: [&str; 5] = ["1", "i", "I", "a", "A"];

fn is_page_field(text: &str) -> bool {
    PAGE_FORMATS
        .iter()
        .any(|f| text == page_field(false, f) || text == page_field(true, f))
}

pub(crate) fn page_field(count: bool, format: &str) -> String {
    if count {
        format!(
            "#context numbering(\"{format}\", {{ let next = query(<page-restart>).find(m => \
             m.location().page() > here().page()); if next == none \
             {{ counter(page).final().first() }} else {{ ({THIS_PAGE}) + next.location().page() \
             - 1 - here().page() }} }})"
        )
    } else {
        format!("#context numbering(\"{format}\", {THIS_PAGE})")
    }
}

/// The length of a page number or count that ends `text`.
pub(crate) fn page_field_before(text: &str) -> Option<usize> {
    let at = text.rfind("#context ")?;
    let field = text[at..].strip_suffix(';').unwrap_or(&text[at..]);
    is_page_field(field).then(|| text.len() - at)
}

fn enclosing_call(source: &Source, offset: usize) -> Option<String> {
    let root = LinkedNode::new(source.root());
    let mut node = root.leaf_at(offset, Side::After);
    while let Some(current) = node {
        if let Some(call) = current.get().cast::<ast::FuncCall>() {
            return Some(call.callee().to_untyped().full_text().to_string());
        }
        node = current.parent().cloned();
    }
    None
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

impl World for Renderer {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        self.fonts.book()
    }

    fn main(&self) -> FileId {
        self.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            return Ok(self.main.clone());
        }
        let bytes = self.file(id)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| FileError::InvalidUtf8)?;
        Ok(Source::new(id, text.to_owned()))
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if let Ok(mut asked) = self.asked.lock()
            && let Some(asked) = asked.as_mut()
        {
            asked.insert(id);
        }
        let path = id.get();
        if let VirtualRoot::Package(spec) = path.root() {
            let folder = self
                .packages
                .find(spec)
                .ok_or_else(|| PackageError::NotFound(spec.clone()))?;
            return read(&folder, path.vpath());
        }
        let root = self.root.as_ref().ok_or(FileError::AccessDenied)?;
        // The drawing package is carried by the engine, for a folder not there.
        let wanted = path.vpath().get_without_slash();
        if let Some(bytes) = self.files.get(wanted) {
            return Ok(bytes.clone());
        }
        if let Some(name) = wanted.strip_prefix(CODE_FOLDER)
            && !root.join(CODE_FOLDER).exists()
            && let Some((_, bytes)) = code_files()
                .into_iter()
                .find(|(file, _)| name.strip_prefix('/') == Some(*file))
        {
            return Ok(Bytes::new(bytes));
        }
        read(root, path.vpath())
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.font(index)
    }

    fn today(&self, offset: Option<Duration>) -> Option<Datetime> {
        self.time.today(offset)
    }
}

/// Reads a file of a folder, refusing links that lead outside it.
pub(crate) fn read(root: &Path, path: &VirtualPath) -> FileResult<Bytes> {
    let file = path.realize(root).map_err(|_| FileError::AccessDenied)?;
    let real = file
        .canonicalize()
        .map_err(|e| FileError::from_io(e, &file))?;
    let root = root
        .canonicalize()
        .map_err(|e| FileError::from_io(e, root))?;
    if !real.starts_with(root) {
        return Err(FileError::AccessDenied);
    }
    std::fs::read(&real)
        .map(Bytes::new)
        .map_err(|e| FileError::from_io(e, &real))
}
