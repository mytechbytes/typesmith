//! Named paragraph styles. Their definitions are ordinary Typst rules in a
//! marked block at the top of the document, so a file renders the same on its
//! own. A style is applied by wrapping a paragraph in `#style-name[…]`;
//! headings use their `=` markers and are restyled with show rules.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use typst_syntax::ast::{self, AstNode};
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::format::{self, Styles};

const BEGIN: &str = "// styles:begin";
const END: &str = "// styles:end";

const HELPER: &str = r#"#let styled(look, body) = {
  let pick(keys) = look.pairs().filter(p => p.at(0) in keys).to-dict()
  let inner = text(..pick(("font", "size", "weight", "style", "fill")), body)
  if "align" in look { inner = align(look.align, inner) }
  block(width: 100%, ..pick(("above", "below")), inner)
}"#;

/// The properties that belong to text, in the order they are written.
const TEXT: [&str; 5] = ["font", "size", "weight", "italic", "fill"];
const KEYS: [&str; 8] = [
    "font", "size", "weight", "italic", "fill", "align", "above", "below",
];

type Builtin = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// Built-in styles with their default properties.
const BUILTIN: [Builtin; 7] = [
    ("normal", "Normal", &[]),
    (
        "no-spacing",
        "No Spacing",
        &[("above", "7"), ("below", "7")],
    ),
    (
        "title",
        "Title",
        &[
            ("size", "22"),
            ("weight", "bold"),
            ("align", "center"),
            ("below", "14"),
        ],
    ),
    (
        "subtitle",
        "Subtitle",
        &[
            ("size", "14"),
            ("italic", ""),
            ("fill", "#555555"),
            ("align", "center"),
        ],
    ),
    ("quote", "Quote", &[("italic", "")]),
    ("caption", "Caption", &[("size", "9"), ("align", "center")]),
    (
        "code",
        "Code",
        &[("font", "DejaVu Sans Mono"), ("size", "9")],
    ),
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleInfo {
    pub id: String,
    pub name: String,
    /// The heading level, for heading styles.
    pub level: Option<u8>,
    pub based_on: Option<String>,
    /// The properties this style sets itself.
    pub look: Styles,
    /// False for a style written by hand, which can only be applied.
    pub editable: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum StyleOp {
    Apply {
        id: String,
    },
    /// Changes a style everywhere it is used.
    #[serde(rename_all = "camelCase")]
    Modify {
        id: String,
        based_on: Option<String>,
        look: Styles,
    },
    /// Makes a style from the formatting of the selection and applies it.
    Create {
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Definition {
    pub based_on: Option<String>,
    pub look: Styles,
}

pub(crate) type Definitions = BTreeMap<String, Definition>;

pub(crate) fn heading_level(id: &str) -> Option<u8> {
    let level = id.strip_prefix("heading-")?.parse().ok()?;
    (1..=6).contains(&level).then_some(level)
}

fn builtin(id: &str) -> Option<Definition> {
    if heading_level(id).is_some() {
        return Some(Definition {
            based_on: None,
            look: Styles::new(),
        });
    }
    let found = BUILTIN.iter().find(|b| b.0 == id)?;
    Some(Definition {
        based_on: None,
        look: found
            .2
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect(),
    })
}

/// The name shown for an identifier.
fn title(id: &str) -> String {
    let name = id.replace('-', " ");
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// An identifier for a name the user typed.
pub(crate) fn slug(name: &str) -> Option<String> {
    let id = name
        .to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || unicode_mark(c)))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    (!id.is_empty()).then_some(id)
}

/// Vowel signs and the like, which are part of a word in many scripts.
fn unicode_mark(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036f}' | '\u{0900}'..='\u{0dff}' | '\u{200c}' | '\u{200d}')
        && !matches!(c, '\u{0964}' | '\u{0965}')
}

/// The source for a property. `None` rejects anything that is not plain data.
fn written(key: &str, value: &str) -> Option<String> {
    let points = || {
        let n: f64 = value.parse().ok()?;
        (0.0..=500.0).contains(&n).then(|| format!("{n}pt"))
    };
    match key {
        "font" | "size" | "weight" | "fill" => format::written(key, value),
        "italic" => Some("\"italic\"".into()),
        "align" => matches!(value, "left" | "center" | "right").then(|| value.to_owned()),
        "above" | "below" => points(),
        _ => None,
    }
}

fn read_value(key: &str, source: &str) -> Option<String> {
    let quoted = |text: &str| Some(text.strip_prefix('"')?.strip_suffix('"')?.to_owned());
    let value = match key {
        "font" => quoted(source)?,
        "size" | "above" | "below" => source.strip_suffix("pt")?.to_owned(),
        "weight" => quoted(source).unwrap_or_else(|| source.to_owned()),
        "italic" => String::new(),
        "fill" => quoted(source.strip_prefix("rgb(")?.strip_suffix(')')?)?,
        _ => source.to_owned(),
    };
    written(key, &value).map(|_| value)
}

/// Keys as they are written in a dictionary.
fn source_key(key: &str) -> &str {
    if key == "italic" { "style" } else { key }
}

fn arguments(look: &Styles, keys: &[&str]) -> Vec<String> {
    keys.iter()
        .filter_map(|key| {
            let value = written(key, look.get(*key)?)?;
            Some(format!("{}: {value}", source_key(key)))
        })
        .collect()
}

/// The properties of a style including those it inherits.
pub(crate) fn resolved(definitions: &Definitions, id: &str) -> Styles {
    let mut chain = Vec::new();
    let mut next = Some(id.to_owned());
    while let Some(id) = next {
        if chain.iter().any(|seen: &(String, Definition)| seen.0 == id) {
            break;
        }
        let Some(definition) = definitions.get(&id).cloned().or_else(|| builtin(&id)) else {
            break;
        };
        next = definition.based_on.clone();
        chain.push((id, definition));
    }
    let mut look = Styles::new();
    for (_, definition) in chain.into_iter().rev() {
        look.extend(definition.look);
    }
    look
}

/// Writes the block, with every style after the one it is based on.
pub(crate) fn block(definitions: &Definitions, eol: &str) -> Option<String> {
    let mut order: Vec<&String> = Vec::new();
    while order.len() < definitions.len() {
        let before = order.len();
        for (id, definition) in definitions {
            let ready = definition
                .based_on
                .as_ref()
                .is_none_or(|base| order.contains(&base));
            if ready && !order.contains(&id) {
                order.push(id);
            }
        }
        // Styles based on each other can never be written.
        if order.len() == before {
            return None;
        }
    }
    order.sort_by_key(|id| *id != "normal");
    let mut lines = vec![BEGIN.to_owned(), HELPER.to_owned()];
    for id in order {
        let definition = &definitions[id];
        let own = arguments(&definition.look, &KEYS);
        let dictionary = if own.is_empty() {
            "(:)".into()
        } else {
            format!("({})", own.join(", "))
        };
        lines.push(match &definition.based_on {
            Some(base) => format!("#let look-{id} = look-{base} + {dictionary}"),
            None => format!("#let look-{id} = {dictionary}"),
        });
        if id == "normal" {
            let text = arguments(&definition.look, &TEXT);
            if !text.is_empty() {
                lines.push(format!("#set text({})", text.join(", ")));
            }
        } else if let Some(level) = heading_level(id) {
            let look = resolved(definitions, id);
            let selector = format!("#show heading.where(level: {level}): set");
            let text = arguments(&look, &TEXT);
            if !text.is_empty() {
                lines.push(format!("{selector} text({})", text.join(", ")));
            }
            if let Some(side) = look.get("align") {
                lines.push(format!("{selector} align({side})"));
            }
            let spacing = arguments(&look, &["above", "below"]);
            if !spacing.is_empty() {
                lines.push(format!("{selector} block({})", spacing.join(", ")));
            }
        } else if id == "quote" {
            lines.push(format!(
                "#let style-{id}(body) = styled(look-{id}, quote(block: true, body))"
            ));
        } else {
            lines.push(format!("#let style-{id}(body) = styled(look-{id}, body)"));
        }
    }
    lines.push(END.to_owned());
    Some(lines.join("\n").replace('\n', eol))
}

/// Where the block is, without the line ending after it.
pub(crate) fn region(text: &str) -> Option<std::ops::Range<usize>> {
    let start = text.find(BEGIN)?;
    let end = start + text[start..].find(END)? + END.len();
    Some(start..end)
}

fn definition(binding: ast::LetBinding) -> Option<(String, Definition)> {
    let ast::LetBindingKind::Normal(ast::Pattern::Normal(ast::Expr::Ident(name))) = binding.kind()
    else {
        return None;
    };
    let id = name.as_str().strip_prefix("look-")?.to_owned();
    let (based_on, dictionary) = match binding.init()? {
        ast::Expr::Binary(sum) => {
            let ast::Expr::Ident(base) = sum.lhs() else {
                return None;
            };
            let base = base.as_str().strip_prefix("look-")?.to_owned();
            (Some(base), sum.rhs())
        }
        other => (None, other),
    };
    let mut look = Styles::new();
    let ast::Expr::Dict(dictionary) = dictionary else {
        return None;
    };
    for item in dictionary.items() {
        let ast::DictItem::Named(named) = item else {
            return None;
        };
        let key = match named.name().as_str() {
            "style" => "italic",
            key => key,
        };
        let value = read_value(key, &named.expr().to_untyped().full_text())?;
        look.insert(key.into(), value);
    }
    Some((id, Definition { based_on, look }))
}

/// The definitions in the block, or `None` if it was changed by hand in a way
/// that rewriting it would lose.
pub(crate) fn managed(text: &str) -> Option<Definitions> {
    let Some(range) = region(text) else {
        return Some(Definitions::new());
    };
    let found = &text[range];
    let source = Source::detached(found);
    let mut definitions = Definitions::new();
    let mut nodes = vec![LinkedNode::new(source.root())];
    while let Some(node) = nodes.pop() {
        if let Some(binding) = node.get().cast::<ast::LetBinding>()
            && let Some((id, definition)) = self::definition(binding)
        {
            definitions.insert(id, definition);
        }
        nodes.extend(node.children());
    }
    let expected = block(&definitions, "\n")?;
    (found.replace("\r\n", "\n") == expected).then_some(definitions)
}

/// Names of the styles that a document can apply through `#style-name[…]`.
pub(crate) fn functions(source: &Source) -> Vec<String> {
    let mut found = Vec::new();
    let mut nodes = vec![LinkedNode::new(source.root())];
    while let Some(node) = nodes.pop() {
        if node.kind() == SyntaxKind::LetBinding
            && let Some(binding) = node.get().cast::<ast::LetBinding>()
            && let ast::LetBindingKind::Closure(name) = binding.kind()
            && let Some(id) = name.as_str().strip_prefix("style-")
        {
            found.push(id.to_owned());
        }
        nodes.extend(node.children());
    }
    found.sort();
    found.dedup();
    found
}

/// Every style the document can use.
pub fn style_list(text: &str) -> Vec<StyleInfo> {
    let definitions = managed(text);
    let editable = definitions.is_some();
    let definitions = definitions.unwrap_or_default();
    let written = functions(&Source::detached(text));
    let builtins = ["normal", "no-spacing", "title", "subtitle"]
        .into_iter()
        .map(str::to_owned)
        .chain((1..=6).map(|level| format!("heading-{level}")))
        .chain(["quote", "caption", "code"].map(str::to_owned));
    let mut ids: Vec<String> = builtins.collect();
    for id in definitions.keys().chain(&written) {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    ids.into_iter()
        .map(|id| {
            let definition = definitions.get(&id).cloned().or_else(|| builtin(&id));
            let level = heading_level(&id);
            let name = match (level, BUILTIN.iter().find(|b| b.0 == id)) {
                (Some(level), _) => format!("Heading {level}"),
                (None, Some(found)) => found.1.into(),
                _ => title(&id),
            };
            StyleInfo {
                name,
                level,
                editable: editable && definition.is_some(),
                based_on: definition.as_ref().and_then(|d| d.based_on.clone()),
                look: definition.map(|d| d.look).unwrap_or_default(),
                id,
            }
        })
        .collect()
}

/// Adds a style to `definitions` along with what it is based on.
pub(crate) fn require(definitions: &mut Definitions, id: &str) -> Option<()> {
    if definitions.contains_key(id) {
        return Some(());
    }
    let definition = builtin(id)?;
    definitions.insert(id.into(), definition);
    Some(())
}

/// Whether every property is one that can be written.
pub(crate) fn usable(look: &Styles) -> bool {
    look.iter().all(|(k, v)| written(k, v).is_some())
}
