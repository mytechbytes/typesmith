//! The symbols and emoji Typst names, for the picker.

use serde::Serialize;
use typst::foundations::{Module, Value};
use typst::{Library, LibraryExt};

#[derive(Debug, Serialize)]
pub struct Named {
    /// As Typst names it, such as `arrow.r.long`.
    pub name: String,
    pub value: String,
}

fn collect(module: &Module, prefix: &str, out: &mut Vec<Named>) {
    for (name, binding) in module.scope().iter() {
        match binding.read() {
            Value::Symbol(symbol) => {
                for (modifiers, value, deprecated) in symbol.variants() {
                    if deprecated.is_some() {
                        continue;
                    }
                    let modifiers = modifiers.as_str();
                    let dot = if modifiers.is_empty() { "" } else { "." };
                    out.push(Named {
                        name: format!("{prefix}{name}{dot}{modifiers}"),
                        value: value.to_owned(),
                    });
                }
            }
            Value::Module(inner) => collect(inner, &format!("{prefix}{name}."), out),
            _ => {}
        }
    }
}

/// Everything in the `sym` or `emoji` module.
pub fn symbols(emoji: bool) -> Vec<Named> {
    let library = Library::default();
    let module = if emoji { "emoji" } else { "sym" };
    let mut out = Vec::new();
    if let Some(binding) = library.global.scope().get(module)
        && let Value::Module(module) = binding.read()
    {
        collect(module, "", &mut out);
    }
    out
}
