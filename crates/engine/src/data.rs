//! Fields bound to the JSON file beside a document. Each is written as a call
//! to a small function, so data is only ever shown, never run as code.

use std::collections::BTreeMap;
use std::ops::Range;

use serde::{Deserialize, Serialize};
use typst_syntax::{LinkedNode, Source, SyntaxKind, ast};

use crate::code::{CodeOp, codes};
use crate::document::{Document, Edit, EditError};
use crate::header;
use crate::picture::quoted;

mod formula;

const BEGIN: &str = "// data:begin";
const END: &str = "// data:end";
const RUNTIME: &str = include_str!("data/runtime.typ");
/// Earlier forms of the functions, still recognised and replaced when needed.
const EARLIER: [&str; 3] = [
    include_str!("data/runtime-v1.typ"),
    include_str!("data/runtime-v2.typ"),
    include_str!("data/runtime-v3.typ"),
];
const FIELD: &str = "#data-field(";
const FORMULA: &str = "#data-calc(";

/// The kinds of value a parameter can take.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamType {
    Text,
    Number,
    Boolean,
    Date,
}

/// A value supplied when a report is produced, unless its default stands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Parameter {
    pub name: String,
    pub kind: ParamType,
    /// As typed; empty for none.
    pub default: String,
}

/// What a document says about its data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataSetup {
    pub file: String,
    /// Puts `*` after a result that counted a missing value as zero.
    pub mark: bool,
    pub parameters: Vec<Parameter>,
}

impl Parameter {
    /// The default as Typst, `None` if it does not suit the kind.
    fn literal(&self) -> Option<String> {
        let text = self.default.as_str();
        if text.is_empty() {
            return Some("none".into());
        }
        match self.kind {
            ParamType::Text => Some(quoted(text)),
            ParamType::Number => text
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map(|n| format!("{n:?}")),
            ParamType::Boolean => matches!(text, "true" | "false").then(|| text.to_owned()),
            ParamType::Date => is_date(text).then(|| quoted(text)),
        }
    }
}

/// A date written as 2026-12-23.
pub fn is_date(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    let digits = |p: &str, n: usize| p.len() == n && p.bytes().all(|b| b.is_ascii_digit());
    let [y, m, d] = parts.as_slice() else {
        return false;
    };
    if !(digits(y, 4) && digits(m, 2) && digits(d, 2)) {
        return false;
    }
    let number = |p: &str| p.parse::<u32>().unwrap_or(0);
    let (y, m, d) = (number(y), number(m), number(d));
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = match m {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    (1..=days).contains(&d)
}

/// The block that reads the data, `None` if a parameter is not valid.
fn block(setup: &DataSetup, runtime: &str, eol: &str) -> Option<String> {
    let mut parameters = String::new();
    let mut names = Vec::new();
    for p in &setup.parameters {
        if !is_path(&p.name) || p.name.contains('.') || names.contains(&&p.name) {
            return None;
        }
        names.push(&p.name);
        parameters.push_str(&format!(
            "({}, {}, {}), ",
            quoted(&p.name),
            quoted(&format!("{:?}", p.kind).to_lowercase()),
            p.literal()?
        ));
    }
    let lines = [
        BEGIN.to_owned(),
        format!("// {}", serde_json::to_string(setup).ok()?),
        format!("#let dc-file = {}", quoted(&setup.file)),
        format!("#let dc-mark = {}", setup.mark),
        format!("#let dc-params = ({parameters})"),
    ];
    let runtime = runtime.lines().map(str::to_owned);
    let all: Vec<String> = lines
        .into_iter()
        .chain(runtime)
        .chain([END.to_owned()])
        .collect();
    Some(all.join(eol))
}

/// Where the block is, and what it says.
fn definition(text: &str) -> Option<(Range<usize>, DataSetup)> {
    let start = text.find(BEGIN)?;
    let end = start + text[start..].find(END)? + END.len();
    let settings = text[start..end].lines().nth(1)?.strip_prefix("// ")?;
    let setup: DataSetup = serde_json::from_str(settings).ok()?;
    let eol = if text[start..end].contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    // Only the block as written here is changed or relied on.
    std::iter::once(RUNTIME)
        .chain(EARLIER)
        .any(|runtime| block(&setup, runtime, eol).is_some_and(|b| b == text[start..end]))
        .then_some((start..end, setup))
}

/// A field or formula in a document.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DataField {
    pub from: usize,
    pub to: usize,
    /// The path or formula, as typed.
    pub path: String,
    /// The values it reads.
    pub uses: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum DataOp {
    /// Puts a field or formula in place of `from..to`. `file` is used if the
    /// document does not name its data yet.
    Insert {
        from: usize,
        to: usize,
        path: String,
        file: String,
    },
    /// Gives the field that starts at `at` another path or formula.
    Change {
        at: usize,
        path: String,
    },
    Remove {
        at: usize,
    },
    /// Sets the parameters and settings. The caret is at `at`.
    Setup {
        at: usize,
        setup: DataSetup,
    },
}

/// Names separated by dots, such as `customer.name` or `items.0.price`.
pub fn is_path(path: &str) -> bool {
    !path.is_empty()
        && path.split('.').all(|key| {
            !key.is_empty()
                && key
                    .chars()
                    .all(|c| c.is_alphanumeric() || "_- ".contains(c))
                && key.trim() == key
        })
}

/// Reads a string literal as `quoted` writes it.
fn unquoted(text: &str) -> Option<(String, usize)> {
    let mut value = String::new();
    let mut chars = text.strip_prefix('"')?.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => return Some((value, at + 2)),
            '\\' => value.push(chars.next()?.1),
            _ => value.push(c),
        }
    }
    None
}

/// The JSON file a document reads its fields from.
pub fn data_file(text: &str) -> Option<String> {
    definition(text).map(|d| d.1.file)
}

/// The parameters and settings of a document that has fields.
pub fn data_setup(text: &str) -> Option<DataSetup> {
    definition(text).map(|d| d.1)
}

/// Where a rule must come after, if it is to use fields.
pub(crate) fn definition_end(text: &str) -> usize {
    definition(text).map_or(0, |(range, _)| {
        text[range.end..]
            .find('\n')
            .map_or(text.len(), |i| range.end + i + 1)
    })
}

/// The values a formula reads.
pub(crate) fn uses(formula: &str) -> Vec<String> {
    formula::paths(formula)
}

/// The calls a formula stands for.
pub(crate) fn compiled(formula: &str) -> Option<String> {
    formula::compile(formula)
}

/// The source of a path or formula, `None` if it is neither.
pub(crate) fn write(expression: &str) -> Option<String> {
    if expression != expression.trim() {
        return None;
    }
    let path = formula::single_path(expression).as_deref() == Some(expression);
    // Keys of data may hold spaces or hyphens, which no formula names.
    if path || formula::compile(expression).is_none() && is_path(expression) {
        return Some(format!("{FIELD}{})", quoted(expression)));
    }
    let code = formula::compile(expression)?;
    Some(format!("{FORMULA}{}, {code})", quoted(expression)))
}

/// The path or formula of a field, given exactly its source.
pub(crate) fn parse(text: &str) -> Option<String> {
    if let Some(rest) = text.strip_prefix(FIELD) {
        let (path, _) = unquoted(rest)?;
        // A key with a hyphen reads like a subtraction, but was bound as a key.
        return (is_path(&path) && text == format!("{FIELD}{})", quoted(&path))).then_some(path);
    }
    let (expression, _) = unquoted(text.strip_prefix(FORMULA)?)?;
    (write(&expression).as_deref() == Some(text)).then_some(expression)
}

/// Every field in the text, in order.
pub fn data_fields(text: &str) -> Vec<DataField> {
    fn walk(node: &LinkedNode, text: &str, out: &mut Vec<DataField>) {
        if node.kind() == SyntaxKind::FuncCall
            && let Some(from) = node.offset().checked_sub(1)
            && let Some(source) = text.get(from..node.range().end)
            && let Some(path) = parse(source)
        {
            let uses = if source.starts_with(FIELD) {
                // A name within a repeating row is not looked for in the data.
                Some(path.clone())
                    .filter(|p| !formula::is_local(p))
                    .into_iter()
                    .collect()
            } else {
                formula::paths(&path)
            };
            out.push(DataField {
                from,
                to: node.range().end,
                path,
                uses,
            });
        }
        for child in node.children() {
            walk(&child, text, out);
        }
    }
    let mut out = Vec::new();
    if text.contains(FIELD) || text.contains(FORMULA) {
        let source = Source::detached(text);
        walk(&LinkedNode::new(source.root()), text, &mut out);
    }
    out
}

/// The lists a document repeats or totals, and for each the fields it reads of
/// an item, with whether each is used as a number.
pub fn data_lists(text: &str) -> BTreeMap<String, BTreeMap<String, bool>> {
    /// The repeating rows of tables: where they are, their list and grouping.
    fn rows(node: &LinkedNode, out: &mut Vec<(Range<usize>, String, Vec<String>)>) {
        if node.kind() == SyntaxKind::FuncCall
            && let Some(call) = node.get().cast::<ast::FuncCall>()
            && let ast::Expr::Ident(name) = call.callee()
            && name.as_str() == "dc-rows"
        {
            let mut list = None;
            let mut by = Vec::new();
            for arg in call.args().items() {
                match arg {
                    ast::Arg::Pos(ast::Expr::Str(path)) if list.is_none() => {
                        list = Some(path.get().to_string());
                    }
                    ast::Arg::Named(named) if named.name().as_str() == "by" => {
                        if let ast::Expr::Array(fields) = named.expr() {
                            by.extend(fields.items().filter_map(|item| match item {
                                ast::ArrayItem::Pos(ast::Expr::Str(s)) => Some(s.get().to_string()),
                                _ => None,
                            }));
                        }
                    }
                    _ => {}
                }
            }
            if let Some(list) = list {
                out.push((node.range(), list, by));
            }
        }
        for child in node.children() {
            rows(&child, out);
        }
    }
    let mut repeats = Vec::new();
    if text.contains("dc-rows(") {
        rows(
            &LinkedNode::new(Source::detached(text).root()),
            &mut repeats,
        );
    }
    let mut out: BTreeMap<String, BTreeMap<String, bool>> = BTreeMap::new();
    let mut read = |list: &str, field: &str, number: bool| {
        let fields = out.entry(list.to_owned()).or_default();
        if !field.is_empty() {
            *fields.entry(field.to_owned()).or_default() |= number;
        }
    };
    for (_, list, by) in &repeats {
        read(list, "", false);
        for field in by {
            read(list, field, false);
        }
    }
    for field in data_fields(text) {
        let row = repeats
            .iter()
            .find(|(range, ..)| range.contains(&field.from))
            .map(|(_, list, _)| list.as_str());
        if text[field.from..].starts_with(FIELD) {
            if let (Some(list), Some(name)) = (row, field.path.strip_prefix("item.")) {
                read(list, name, false);
            }
        } else {
            for (list, name, number) in formula::item_reads(&field.path, row) {
                read(&list, &name, number);
            }
        }
    }
    out
}

/// A `{{path}}` or `{{formula}}` that ends at `at`, as typed by hand.
pub fn typed_field(text: &str, at: usize) -> Option<DataField> {
    let before = text.get(..at)?.strip_suffix("}}")?;
    let open = before.rfind("{{")?;
    // Smart quotes and escapes are how typed text is stored.
    let typed = before[open + 2..]
        .replace(['“', '”'], "\"")
        .replace(['‘', '’'], "'");
    let mut path = String::new();
    let mut chars = typed.trim().chars();
    while let Some(c) = chars.next() {
        path.push(match c {
            '\\' => chars.next()?,
            c => c,
        });
    }
    write(&path)?;
    Some(DataField {
        from: open,
        to: at,
        uses: formula::paths(&path),
        path,
    })
}

impl Document {
    /// Inserts, changes or removes a field as one undo step. Returns what to
    /// select.
    pub fn data_field(&mut self, op: &DataOp) -> Result<(usize, usize), EditError> {
        let steps = self.undo_steps();
        let result = self.data_steps(op);
        match result {
            Ok(_) => self.join_from(steps),
            Err(_) => self.roll_back(steps),
        }
        result
    }

    fn data_steps(&mut self, op: &DataOp) -> Result<(usize, usize), EditError> {
        match op {
            DataOp::Insert {
                from,
                to,
                path,
                file,
            } => {
                let (from, to) = (*from, *to);
                let path = path.trim();
                if from > to || self.text().get(from..to).is_none() || write(path).is_none() {
                    return Err(EditError::InvalidOffset);
                }
                let at = if from < to {
                    let empty = String::new();
                    self.apply(&Edit::Replace {
                        from,
                        to,
                        text: empty,
                    })?
                } else {
                    from
                };
                let end = self.put_field(at, path)?;
                let end = self.ensure_data(end, file)?;
                Ok((end, end))
            }
            DataOp::Change { at, path } => {
                let found = self.field_from(*at)?;
                let written = write(path.trim()).ok_or(EditError::Protected)?;
                let end = found.from + written.len();
                self.splice(found.from..found.to, written, *at, end)?;
                Ok((end, end))
            }
            DataOp::Remove { at } => {
                let found = self.field_from(*at)?;
                let mut range = found.from..found.to;
                if self.text()[range.end..].starts_with(';') {
                    range.end += 1;
                }
                let start = range.start;
                self.splice(range, String::new(), *at, start)?;
                Ok((start, start))
            }
            DataOp::Setup { at, setup } => {
                self.check(*at)?;
                let end = self.put_setup(*at, setup)?;
                Ok((end, end))
            }
        }
    }

    /// Adds the functions that read the data, or brings them up to date.
    pub(crate) fn ensure_data(&mut self, cursor: usize, file: &str) -> Result<usize, EditError> {
        let setup = data_setup(self.text()).unwrap_or_else(|| DataSetup {
            file: file.to_owned(),
            mark: true,
            parameters: Vec::new(),
        });
        self.put_setup(cursor, &setup)
    }

    /// Writes a field at `at`, which may be in a header. Returns its end.
    fn put_field(&mut self, at: usize, path: &str) -> Result<usize, EditError> {
        if let Some(region) = header::region_at(self.text(), at, at) {
            let start = region.start;
            return self
                .within(region, at, false, |sub| {
                    let end = sub.put_field(at - start, path)?;
                    Ok((end, end))
                })
                .map(|end| end + start);
        }
        self.check(at)?;
        let mut written = write(path).ok_or(EditError::Protected)?;
        let end = at + written.len();
        // What follows must not be read as part of the expression.
        let joins = |c: char| c.is_alphanumeric() || "_-.([".contains(c);
        if self.text()[at..].starts_with(joins) {
            written.push(';');
        }
        self.splice(at..at, written, at, end)?;
        Ok(end)
    }

    /// Writes or rewrites the block and returns where `cursor` has moved to.
    pub(crate) fn put_setup(
        &mut self,
        cursor: usize,
        setup: &DataSetup,
    ) -> Result<usize, EditError> {
        let eol = self.line_ending();
        let mut written = block(setup, RUNTIME, eol).ok_or(EditError::Protected)?;
        let range = match definition(self.text()) {
            Some((range, _)) => range,
            None => {
                written.push_str(&eol.repeat(2));
                0..0
            }
        };
        let after = if cursor >= range.end {
            cursor - range.len() + written.len()
        } else {
            cursor
        };
        if written != self.text()[range.clone()] {
            self.splice(range, written, cursor, after)?;
        }
        Ok(after)
    }

    fn field_from(&self, at: usize) -> Result<DataField, EditError> {
        data_fields(self.text())
            .into_iter()
            .find(|f| f.from == at)
            .ok_or(EditError::Protected)
    }

    /// Backspace just after a field, or Delete just before one, takes it whole.
    pub(crate) fn remove_field(
        &mut self,
        at: usize,
        backward: bool,
    ) -> Option<Result<usize, EditError>> {
        let text = self.text();
        let meets = |from: usize, to: usize| {
            if backward {
                to == at || to + 1 == at && text[to..].starts_with(';')
            } else {
                from == at
            }
        };
        if let Some(code) = codes(text).into_iter().find(|c| meets(c.from, c.to)) {
            let op = CodeOp::Remove { at: code.from };
            return Some(self.code(&op).map(|(cursor, _)| cursor));
        }
        let found = data_fields(text)
            .into_iter()
            .find(|f| meets(f.from, f.to))?;
        let op = DataOp::Remove { at: found.from };
        Some(self.data_field(&op).map(|(cursor, _)| cursor))
    }
}

/// The lines holding the data functions.
pub(crate) fn block_range(text: &str) -> Option<std::ops::Range<usize>> {
    definition(text).map(|(range, _)| range)
}

/// What is wrong with the data, given the parameters and a JSON Schema.
/// References in the schema to other places are never fetched.
pub fn data_problems(setup: Option<&DataSetup>, data: &str, schema: Option<&str>) -> Vec<String> {
    let Ok(data) = serde_json::from_str::<serde_json::Value>(data) else {
        return Vec::new();
    };
    let mut problems = Vec::new();
    for p in setup.iter().flat_map(|s| &s.parameters) {
        let Some(value) = data.get(&p.name).filter(|v| !v.is_null()) else {
            continue;
        };
        let (fits, wanted) = match p.kind {
            ParamType::Text => (value.is_string(), "text"),
            ParamType::Number => (value.is_number(), "a number"),
            ParamType::Boolean => (value.is_boolean(), "true or false"),
            ParamType::Date => (
                value.as_str().is_some_and(is_date),
                "a date written as 2026-12-23",
            ),
        };
        if !fits {
            problems.push(format!("Parameter {} must be {wanted}.", p.name));
        }
    }
    let Some(schema) = schema else {
        return problems;
    };
    let validator = serde_json::from_str(schema)
        .map_err(|e| e.to_string())
        .and_then(|s| jsonschema::validator_for(&s).map_err(|e| e.to_string()));
    match validator {
        Ok(validator) => problems.extend(validator.iter_errors(&data).take(20).map(|e| {
            let path = e.instance_path().to_string();
            let place = path.trim_start_matches('/').replace('/', ".");
            match place.is_empty() {
                true => e.to_string(),
                false => format!("{place}: {e}"),
            }
        })),
        Err(error) => problems.push(format!("The schema cannot be used: {error}")),
    }
    problems
}
