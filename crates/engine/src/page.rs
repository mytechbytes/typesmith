//! Page setup, read from and written to the `#set page(...)` rule that starts a
//! document. Arguments the Studio does not own are left as they were written.

use serde::{Deserialize, Serialize};
use typst_syntax::ast;
use typst_syntax::{LinkedNode, Source, SyntaxKind};

use crate::document::{Document, EditError};
use crate::header;
use crate::section::{self, Section};

/// Lengths are in centimetres. `None` leaves Typst's own value.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PageSetup {
    /// A Typst paper name, or empty when the size is given.
    pub paper: String,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub landscape: bool,
    pub top: Option<f64>,
    pub bottom: Option<f64>,
    pub left: Option<f64>,
    pub right: Option<f64>,
    pub columns: u32,
    pub gutter: Option<f64>,
    /// `#rrggbb`.
    pub fill: Option<String>,
    /// Numbering starts again at this section.
    #[serde(default)]
    pub restart: bool,
}

const OWNED: [&str; 7] = [
    "paper", "width", "height", "flipped", "margin", "columns", "fill",
];
const SIDES: [&str; 4] = ["top", "bottom", "left", "right"];

/// The first `set` rule for `target` that comes before any content.
fn rule<'a>(root: &LinkedNode<'a>, root_text: &str, target: &str) -> Option<LinkedNode<'a>> {
    root.children()
        .take_while(|node| {
            matches!(
                node.kind(),
                SyntaxKind::Hash
                    | SyntaxKind::Space
                    | SyntaxKind::Parbreak
                    | SyntaxKind::LineComment
                    | SyntaxKind::BlockComment
                    | SyntaxKind::LetBinding
                    | SyntaxKind::SetRule
                    | SyntaxKind::ShowRule
                    | SyntaxKind::ModuleImport
            )
        })
        .filter(|node| !header::inside_block(root_text, node.offset()))
        // A watermark has a rule of its own.
        .filter(|node| !root_text[node.offset()..].starts_with("set page(background:"))
        .find(|node| {
            node.get()
                .cast::<ast::SetRule>()
                .is_some_and(|r| matches!(r.target(), ast::Expr::Ident(i) if i.as_str() == target))
        })
}

fn args<'a>(rule: &LinkedNode<'a>) -> Option<LinkedNode<'a>> {
    rule.children().find(|c| c.kind() == SyntaxKind::Args)
}

fn length(expr: ast::Expr) -> Option<f64> {
    let ast::Expr::Numeric(number) = expr else {
        return None;
    };
    let (value, unit) = number.get();
    let cm = match unit {
        ast::Unit::Cm => value,
        ast::Unit::Mm => value / 10.0,
        ast::Unit::In => value * 2.54,
        ast::Unit::Pt => value * 2.54 / 72.0,
        _ => return None,
    };
    Some((cm * 1000.0).round() / 1000.0)
}

fn margins(expr: ast::Expr, setup: &mut PageSetup) -> Option<()> {
    match expr {
        ast::Expr::Auto(_) => {}
        ast::Expr::Dict(dict) => {
            for item in dict.items() {
                let ast::DictItem::Named(named) = item else {
                    return None;
                };
                let value = match named.expr() {
                    ast::Expr::Auto(_) => None,
                    other => Some(length(other)?),
                };
                match named.name().as_str() {
                    "top" => setup.top = value,
                    "bottom" => setup.bottom = value,
                    "left" => setup.left = value,
                    "right" => setup.right = value,
                    "x" => (setup.left, setup.right) = (value, value),
                    "y" => (setup.top, setup.bottom) = (value, value),
                    "rest" => {
                        for side in [
                            &mut setup.top,
                            &mut setup.bottom,
                            &mut setup.left,
                            &mut setup.right,
                        ] {
                            *side = side.or(value);
                        }
                    }
                    _ => return None,
                }
            }
        }
        other => {
            let all = Some(length(other)?);
            (setup.top, setup.bottom, setup.left, setup.right) = (all, all, all, all);
        }
    }
    Some(())
}

fn colour(expr: ast::Expr) -> Option<Option<String>> {
    match expr {
        ast::Expr::Auto(_) | ast::Expr::None(_) => Some(None),
        ast::Expr::FuncCall(call) if matches!(call.callee(), ast::Expr::Ident(i) if i.as_str() == "rgb") => {
            match call.args().items().next()? {
                ast::Arg::Pos(ast::Expr::Str(value)) => Some(Some(value.get().to_string())),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The setup at the top of `text`.
fn read(text: &str) -> Option<PageSetup> {
    let source = Source::detached(text);
    let root = LinkedNode::new(source.root());
    let mut setup = PageSetup {
        paper: "a4".into(),
        columns: 1,
        ..PageSetup::default()
    };
    if let Some(found) = rule(&root, text, "page") {
        for arg in args(&found)?.get().cast::<ast::Args>()?.items() {
            let named = match arg {
                ast::Arg::Named(named) => named,
                ast::Arg::Pos(ast::Expr::Str(paper)) => {
                    setup.paper = paper.get().to_string();
                    continue;
                }
                _ => return None,
            };
            let value = named.expr();
            match named.name().as_str() {
                "paper" => match value {
                    ast::Expr::Str(paper) => setup.paper = paper.get().to_string(),
                    _ => return None,
                },
                "width" => setup.width = Some(length(value)?),
                "height" => setup.height = Some(length(value)?),
                "flipped" => match value {
                    ast::Expr::Bool(on) => setup.landscape = on.get(),
                    _ => return None,
                },
                "margin" => margins(value, &mut setup)?,
                "columns" => match value {
                    ast::Expr::Int(n) => setup.columns = u32::try_from(n.get()).ok()?,
                    _ => return None,
                },
                "fill" => setup.fill = colour(value)?,
                _ => {}
            }
        }
    }
    if setup.width.is_some() || setup.height.is_some() {
        setup.paper.clear();
    }
    if let Some(found) = rule(&root, text, "columns") {
        for arg in args(&found)?.get().cast::<ast::Args>()?.items() {
            if let ast::Arg::Named(named) = arg
                && named.name().as_str() == "gutter"
            {
                setup.gutter = match named.expr() {
                    ast::Expr::Numeric(n) if n.get().1 == ast::Unit::Percent => None,
                    other => Some(length(other)?),
                };
            }
        }
    }
    Some(setup)
}

/// A section's page setup, or `None` when code computes part of it.
pub fn page_setup(text: &str, section: usize) -> Option<PageSetup> {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut setup = read(&text[section::scope(text, 0)?])?;
    for index in 1..=section {
        let parts = Section::read(&text[section::scope(text, index)?], eol)?;
        // A section's own rules say everything, so they replace what it follows.
        if !parts.rules.is_empty() {
            setup = read(&parts.rules.join(eol))?;
        }
        setup.restart = parts.restart;
    }
    Some(setup)
}

/// Every setting, so that nothing of an earlier section shows through.
fn complete(setup: &PageSetup) -> Vec<String> {
    let mut page = Vec::new();
    if setup.paper.is_empty() {
        for (name, value) in [("width", setup.width), ("height", setup.height)] {
            if let Some(value) = value {
                page.push(format!("{name}: {}", cm(value)));
            }
        }
    } else {
        page.push(format!("paper: \"{}\"", setup.paper));
    }
    page.push(format!("flipped: {}", setup.landscape));
    let sides: Vec<String> = SIDES
        .iter()
        .zip([setup.top, setup.bottom, setup.left, setup.right])
        .map(|(side, value)| format!("{side}: {}", value.map_or("auto".into(), cm)))
        .collect();
    page.push(format!("margin: ({})", sides.join(", ")));
    page.push(format!("columns: {}", setup.columns));
    page.push(match &setup.fill {
        Some(fill) => format!("fill: rgb(\"{fill}\")"),
        None => "fill: auto".into(),
    });
    let gutter = setup.gutter.map_or("4%".into(), cm);
    vec![
        format!("#set page({})", page.join(", ")),
        format!("#set columns(gutter: {gutter})"),
    ]
}

fn cm(value: f64) -> String {
    format!("{}cm", (value * 1000.0).round() / 1000.0)
}

fn owned(setup: &PageSetup) -> Vec<String> {
    let mut out = Vec::new();
    if setup.paper.is_empty() {
        for (name, value) in [("width", setup.width), ("height", setup.height)] {
            if let Some(value) = value {
                out.push(format!("{name}: {}", cm(value)));
            }
        }
    } else {
        out.push(format!("paper: \"{}\"", setup.paper));
    }
    if setup.landscape {
        out.push("flipped: true".into());
    }
    let sides: Vec<String> = SIDES
        .iter()
        .zip([setup.top, setup.bottom, setup.left, setup.right])
        .filter_map(|(side, value)| Some(format!("{side}: {}", cm(value?))))
        .collect();
    if !sides.is_empty() {
        out.push(format!("margin: ({})", sides.join(", ")));
    }
    if setup.columns > 1 {
        out.push(format!("columns: {}", setup.columns));
    }
    if let Some(fill) = &setup.fill {
        out.push(format!("fill: rgb(\"{fill}\")"));
    }
    out
}

fn valid(setup: &PageSetup) -> bool {
    let sizes = [setup.width, setup.height];
    let spaces = [
        setup.top,
        setup.bottom,
        setup.left,
        setup.right,
        setup.gutter,
    ];
    setup
        .paper
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-')
        && sizes.iter().flatten().all(|v| v.is_finite() && *v >= 1.0)
        && spaces.iter().flatten().all(|v| v.is_finite() && *v >= 0.0)
        && (1..=6).contains(&setup.columns)
        && setup.fill.as_ref().is_none_or(|f| {
            f.len() == 7 && f.starts_with('#') && f[1..].chars().all(|c| c.is_ascii_hexdigit())
        })
}

/// Where a new rule goes: after the document's leading rules.
fn insertion(text: &str) -> usize {
    let styles = text
        .find("// styles:end")
        .map(|at| at + text[at..].find('\n').map_or(text.len() - at, |i| i + 1))
        .unwrap_or(0);
    styles.max(crate::data::definition_end(text))
}

/// The text with `target` set to `parts`, keeping the arguments not in `names`.
fn with_rule(text: &str, target: &str, names: &[&str], mut parts: Vec<String>) -> String {
    let source = Source::detached(text);
    let root = LinkedNode::new(source.root());
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut result = text.to_owned();
    let found = rule(&root, text, target);
    if let Some(args) = found.as_ref().and_then(args) {
        for child in args.children() {
            let kept = match child.get().cast::<ast::Arg>() {
                Some(ast::Arg::Named(n)) => !names.contains(&n.name().as_str()),
                Some(ast::Arg::Spread(_)) => true,
                _ => false,
            };
            if kept {
                parts.push(text[child.range()].to_owned());
            }
        }
    }
    let written = format!("set {target}({})", parts.join(", "));
    match found {
        Some(rule) => {
            let mut range = rule.range();
            if parts.is_empty() {
                // Take the `#` and the line with it.
                range.start -= 1;
                let rest = &text[range.end..];
                range.end += rest.len() - rest.trim_start_matches(['\r', '\n']).len();
                result.replace_range(range, "");
            } else {
                result.replace_range(range, &written);
            }
        }
        None if !parts.is_empty() => {
            let at = insertion(text);
            result.insert_str(at, &format!("#{written}{eol}"));
        }
        None => {}
    }
    result
}

impl Document {
    /// Changes a section's page setup as one undo step.
    pub fn set_page_setup(&mut self, wanted: &PageSetup, section: usize) -> Result<(), EditError> {
        let current = page_setup(self.text(), section).ok_or(EditError::Protected)?;
        if !valid(wanted) {
            return Err(EditError::Protected);
        }
        let eol = self.line_ending();
        let mut text = self.text().to_owned();
        if section == 0 {
            if owned(wanted) != owned(&current) {
                text = with_rule(&text, "page", &OWNED, owned(wanted));
            }
            if wanted.gutter != current.gutter {
                let gutter = wanted.gutter.map(|g| format!("gutter: {}", cm(g)));
                text = with_rule(&text, "columns", &["gutter"], gutter.into_iter().collect());
            }
        } else {
            let scope = section::scope(&text, section).ok_or(EditError::InvalidOffset)?;
            let mut parts = Section::read(&text[scope.clone()], eol).ok_or(EditError::Protected)?;
            parts.restart = wanted.restart;
            if complete(wanted) != complete(&current) {
                let previous = page_setup(&text, section - 1).ok_or(EditError::Protected)?;
                // Matching the previous section links to it again.
                parts.rules = if complete(wanted) == complete(&previous) {
                    Vec::new()
                } else {
                    complete(wanted)
                };
            }
            text.replace_range(scope, &parts.write(eol));
        }
        self.set_text(&text);
        Ok(())
    }
}
