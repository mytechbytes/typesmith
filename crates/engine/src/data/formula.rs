//! Spreadsheet-like formulas. A formula is parsed here and written out as
//! calls to the functions of `runtime.typ`, so nothing else can ever run.

use crate::picture::quoted;

#[derive(Debug)]
enum Expr {
    Number(f64),
    Text(String),
    Bool(bool),
    Path(String),
    Call(&'static str, Vec<Expr>),
    /// A total over a list, of an expression worked out for each item.
    Total(&'static str, String, Box<Expr>),
    /// Tax per rate over a list: the taxable value and rate of each item, and
    /// the number of parts the tax is split into.
    Tax(String, Box<[Expr; 3]>),
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Text(String),
    Name(String),
    Symbol(&'static str),
}

const SYMBOLS: [&str; 16] = [
    "==", "!=", "<=", ">=", "<", ">", "+", "-", "*", "/", "%", "(", ")", ",", ".", "=",
];

/// Operators from the loosest to the tightest binding.
const LEVELS: [&[(&str, &str)]; 6] = [
    &[("or", "dc-or")],
    &[("and", "dc-and")],
    &[("==", "dc-eq"), ("=", "dc-eq"), ("!=", "dc-ne")],
    &[
        ("<=", "dc-le"),
        (">=", "dc-ge"),
        ("<", "dc-lt"),
        (">", "dc-gt"),
    ],
    &[("+", "dc-add"), ("-", "dc-sub")],
    &[("*", "dc-mul"), ("/", "dc-div"), ("%", "dc-mod")],
];

/// The functions a formula can call, with the fewest and most arguments.
const FUNCTIONS: [(&str, &str, usize, usize); 12] = [
    ("words", "dc-words", 1, 1),
    ("inr", "dc-inr", 1, 2),
    ("number", "dc-number", 1, 2),
    ("round", "dc-round", 1, 2),
    ("date", "dc-date", 1, 2),
    ("days", "dc-days", 2, 2),
    ("adddays", "dc-adddays", 2, 2),
    ("if", "dc-if", 3, 3),
    ("default", "dc-default", 2, 2),
    ("upper", "dc-upper", 1, 1),
    ("lower", "dc-lower", 1, 1),
    ("trim", "dc-trim", 1, 1),
];

const TOTALS: [&str; 6] = ["sum", "count", "avg", "min", "max", "running"];

/// Names that only mean something within a repeating row or a total.
const LOCAL: [&str; 4] = ["item", "index", "group", "parent"];

pub fn is_local(path: &str) -> bool {
    LOCAL.contains(&path.split('.').next().unwrap_or_default())
}

/// Characters of a name. Anything outside ASCII but a space counts, so that
/// names in Indian scripts keep their vowel signs.
fn in_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || !c.is_ascii() && !c.is_whitespace()
}

fn tokens(text: &str) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let after_dot = out.last() == Some(&Token::Symbol("."));
        if first.is_ascii_digit() && !after_dot {
            let end = rest
                .find(|c: char| !c.is_ascii_digit() && c != '.')
                .unwrap_or(rest.len());
            out.push(Token::Number(rest[..end].parse().ok()?));
            rest = &rest[end..];
        } else if first == '"' || first == '\'' {
            let end = rest[1..].find(first)? + 1;
            out.push(Token::Text(rest[1..end].to_owned()));
            rest = &rest[end + 1..];
        } else if in_name(first) {
            let end = rest.find(|c| !in_name(c)).unwrap_or(rest.len());
            out.push(Token::Name(rest[..end].to_owned()));
            rest = &rest[end..];
        } else {
            let symbol = SYMBOLS.iter().find(|s| rest.starts_with(**s))?;
            out.push(Token::Symbol(symbol));
            rest = &rest[symbol.len()..];
        }
        rest = rest.trim_start();
    }
    Some(out)
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn take(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.at).cloned();
        self.at += 1;
        token
    }

    fn eat(&mut self, word: &str) -> bool {
        let found = match self.peek() {
            Some(Token::Symbol(s)) => *s == word,
            Some(Token::Name(n)) => n == word,
            _ => false,
        };
        self.at += usize::from(found);
        found
    }

    fn level(&mut self, level: usize) -> Option<Expr> {
        let Some(operators) = LEVELS.get(level) else {
            return self.unary();
        };
        let mut left = self.level(level + 1)?;
        while let Some((_, name)) = operators.iter().find(|(word, _)| self.eat(word)) {
            left = Expr::Call(name, vec![left, self.level(level + 1)?]);
        }
        Some(left)
    }

    fn unary(&mut self) -> Option<Expr> {
        self.depth += 1;
        // Keeps a long row of signs or brackets from exhausting the stack.
        if self.depth > 40 {
            return None;
        }
        let found = if self.eat("-") {
            Expr::Call("dc-neg", vec![self.unary()?])
        } else if self.eat("not") {
            Expr::Call("dc-not", vec![self.unary()?])
        } else {
            self.primary()?
        };
        self.depth -= 1;
        Some(found)
    }

    fn primary(&mut self) -> Option<Expr> {
        match self.take()? {
            Token::Number(n) => Some(Expr::Number(n)),
            Token::Text(t) => Some(Expr::Text(t)),
            Token::Symbol("(") => {
                let inner = self.level(0)?;
                self.eat(")").then_some(inner)
            }
            Token::Name(name) if name == "true" || name == "false" => {
                Some(Expr::Bool(name == "true"))
            }
            Token::Name(name) if self.peek() == Some(&Token::Symbol("(")) => self.call(&name),
            Token::Name(mut path) => {
                while self.eat(".") {
                    let Token::Name(next) = self.take()? else {
                        return None;
                    };
                    path = format!("{path}.{next}");
                }
                Some(Expr::Path(path))
            }
            Token::Symbol(_) => None,
        }
    }

    fn total(&mut self, kind: &'static str) -> Option<Expr> {
        self.eat("(").then_some(())?;
        let first = self.level(0)?;
        let second = if self.eat(",") {
            Some(self.level(0)?)
        } else {
            None
        };
        self.eat(")").then_some(())?;
        let nothing = Expr::Number(0.0);
        let (list, each) = match (kind, first, second) {
            ("running", each, None) => (String::new(), each),
            ("count", Expr::Path(list), None) => (list, nothing),
            ("count" | "running", ..) => return None,
            (_, Expr::Path(list), Some(each)) => (list, each),
            // `sum(items.price)` is the price of each of the items.
            (_, Expr::Path(path), None) => {
                let (list, key) = path.rsplit_once('.')?;
                (list.to_owned(), Expr::Path(format!("item.{key}")))
            }
            _ => return None,
        };
        Some(Expr::Total(kind, list, Box::new(each)))
    }

    /// `tax(items, taxable, rate, parts)`.
    fn tax(&mut self) -> Option<Expr> {
        self.eat("(").then_some(())?;
        let Expr::Path(list) = self.level(0)? else {
            return None;
        };
        self.eat(",").then_some(())?;
        let taxable = self.level(0)?;
        self.eat(",").then_some(())?;
        let rate = self.level(0)?;
        self.eat(",").then_some(())?;
        let parts = self.level(0)?;
        self.eat(")").then_some(())?;
        Some(Expr::Tax(list, Box::new([taxable, rate, parts])))
    }

    fn call(&mut self, name: &str) -> Option<Expr> {
        if name == "tax" {
            return self.tax();
        }
        if let Some(kind) = TOTALS.iter().find(|k| **k == name) {
            return self.total(kind);
        }
        let (_, written, fewest, most) = FUNCTIONS.iter().find(|f| f.0 == name)?;
        self.eat("(").then_some(())?;
        let mut args = Vec::new();
        while !self.eat(")") {
            if !args.is_empty() {
                self.eat(",").then_some(())?;
            }
            args.push(self.level(0)?);
        }
        if !(*fewest..=*most).contains(&args.len()) {
            return None;
        }
        // The values of arguments left out.
        if args.len() < *most {
            args.push(match name {
                "date" => Expr::Text("dd/mm/yyyy".into()),
                "round" => Expr::Number(0.0),
                _ => Expr::Number(2.0),
            });
        }
        Some(Expr::Call(written, args))
    }
}

fn parse(text: &str) -> Option<Expr> {
    if text.len() > 500 || text.chars().any(char::is_control) {
        return None;
    }
    let mut parser = Parser {
        tokens: tokens(text)?,
        at: 0,
        depth: 0,
    };
    let found = parser.level(0)?;
    (parser.at == parser.tokens.len()).then_some(found)
}

fn write(expr: &Expr, out: &mut String) {
    match expr {
        Expr::Number(n) => out.push_str(&format!("dc-lit({n:?})")),
        Expr::Text(t) => out.push_str(&format!("dc-lit({})", quoted(t))),
        Expr::Bool(b) => out.push_str(&format!("dc-lit({b})")),
        Expr::Path(p) => out.push_str(&format!("dc-get({})", quoted(p))),
        Expr::Call(name, args) => {
            out.push_str(name);
            out.push('(');
            for (index, arg) in args.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                write(arg, out);
            }
            out.push(')');
        }
        Expr::Tax(list, parts) => {
            out.push_str(&format!("dc-tax({}, dc-get => ", quoted(list)));
            write(&parts[0], out);
            out.push_str(", dc-get => ");
            write(&parts[1], out);
            out.push_str(", ");
            write(&parts[2], out);
            out.push(')');
        }
        Expr::Total(kind, list, each) => {
            out.push_str(&format!(
                "dc-agg({}, {}, dc-get => ",
                quoted(kind),
                quoted(list)
            ));
            write(each, out);
            out.push(')');
        }
    }
}

/// The Typst expression of a formula, `None` if it is not one.
pub(super) fn compile(text: &str) -> Option<String> {
    let mut out = String::new();
    write(&parse(text)?, &mut out);
    Some(out)
}

/// The path, if the formula is nothing but one.
pub(super) fn single_path(text: &str) -> Option<String> {
    match parse(text)? {
        Expr::Path(path) => Some(path),
        _ => None,
    }
}

/// Functions whose arguments are read as numbers.
const NUMERIC: [&str; 10] = [
    "dc-add",
    "dc-sub",
    "dc-mul",
    "dc-div",
    "dc-mod",
    "dc-neg",
    "dc-round",
    "dc-inr",
    "dc-number",
    "dc-words",
];

/// What a formula reads from each item of a list, as the list, the field and
/// whether it is used as a number. An empty field names the list alone. `row`
/// is the list of the repeating row the formula is in.
pub(super) fn item_reads(text: &str, row: Option<&str>) -> Vec<(String, String, bool)> {
    fn walk(expr: &Expr, row: Option<&str>, number: bool, out: &mut Vec<(String, String, bool)>) {
        // The list a total is over, as a path from the top of the data.
        let target = |list: &str| match list.strip_prefix("item.") {
            Some(inner) => row.map(|row| format!("{row}.{inner}")),
            None if list.is_empty() || is_local(list) => row.map(str::to_owned),
            None => Some(list.to_owned()),
        };
        match expr {
            Expr::Path(path) => {
                if let (Some(list), Some(field)) = (row, path.strip_prefix("item.")) {
                    out.push((list.to_owned(), field.to_owned(), number));
                }
            }
            Expr::Call(name, args) => {
                let number = NUMERIC.contains(name);
                args.iter().for_each(|a| walk(a, row, number, out));
            }
            Expr::Total(kind, list, each) => {
                if let Some(list) = target(list) {
                    out.push((list.clone(), String::new(), false));
                    walk(each, Some(&list), *kind != "count", out);
                }
            }
            Expr::Tax(list, parts) => {
                if let Some(list) = target(list) {
                    out.push((list.clone(), String::new(), false));
                    parts.iter().for_each(|p| walk(p, Some(&list), true, out));
                }
            }
            Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) => {}
        }
    }
    let mut out = Vec::new();
    if let Some(expr) = parse(text) {
        walk(&expr, row, false, &mut out);
    }
    out
}

/// The values a formula reads.
pub(super) fn paths(text: &str) -> Vec<String> {
    fn walk(expr: &Expr, out: &mut Vec<String>) {
        match expr {
            Expr::Path(p) if !is_local(p) && !out.contains(p) => out.push(p.clone()),
            Expr::Tax(list, parts) => {
                walk(&Expr::Path(list.clone()), out);
                for part in parts.iter() {
                    walk(part, out);
                }
            }
            Expr::Total(_, list, each) => {
                if !list.is_empty() {
                    walk(&Expr::Path(list.clone()), out);
                }
                walk(each, out);
            }
            // A value with a default is not missed when it is absent.
            Expr::Call("dc-default", args) => walk(&args[1], out),
            Expr::Call(_, args) => args.iter().for_each(|a| walk(a, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    if let Some(expr) = parse(text) {
        walk(&expr, &mut out);
    }
    out
}
