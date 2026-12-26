//! A request for a template with made-up values, for whoever will call it.
//! Nothing in it comes from sample data.

use std::path::Path;

use serde_json::{Map, Value, json};
use typesmith_engine::{ParamType, data_fields, data_lists, data_setup};

use crate::render::{ENTRY, schema_of};
use typesmith_connect::report::{Parameter, Report};

fn from_schema(schema: &Value, depth: usize) -> Value {
    let kind = schema.get("type").and_then(Value::as_str);
    let properties = schema.get("properties").and_then(Value::as_object);
    if depth > 8 {
        return Value::Null;
    }
    match kind {
        _ if properties.is_some() => Value::Object(
            properties
                .into_iter()
                .flatten()
                .map(|(name, inner)| (name.clone(), from_schema(inner, depth + 1)))
                .collect(),
        ),
        Some("object") => json!({}),
        Some("array") => match schema.get("items") {
            Some(items) => json!([from_schema(items, depth + 1)]),
            None => json!([]),
        },
        Some("number" | "integer") => json!(0),
        Some("boolean") => json!(false),
        _ => json!("text"),
    }
}

/// Puts a value at a dotted path, making the objects on the way.
fn place(data: &mut Map<String, Value>, path: &str, value: Value) {
    match path.split_once('.') {
        None => {
            data.entry(path).or_insert(value);
        }
        Some((head, rest)) => {
            let inner = data.entry(head).or_insert_with(|| json!({}));
            if !inner.is_object() {
                *inner = json!({});
            }
            if let Some(inner) = inner.as_object_mut() {
                place(inner, rest, value);
            }
        }
    }
}

/// Puts a list of one item at a dotted path. A list within a list goes in the
/// outer one's item.
fn place_list(data: &mut Map<String, Value>, path: &str, item: Map<String, Value>) {
    let Some((head, rest)) = path.split_once('.') else {
        data.insert(path.to_owned(), json!([item]));
        return;
    };
    let mut inner = data.entry(head).or_insert_with(|| json!({}));
    if inner.is_array() {
        inner = &mut inner[0];
    }
    if !inner.is_object() {
        *inner = json!({});
    }
    if let Some(inner) = inner.as_object_mut() {
        place_list(inner, rest, item);
    }
}

/// The data a template without queries expects: from its schema if it has one,
/// and otherwise from the names it reads.
fn data(folder: &Path) -> Value {
    let text = std::fs::read_to_string(folder.join(ENTRY)).unwrap_or_default();
    let Some(setup) = data_setup(&text) else {
        return json!({});
    };
    let schema = std::fs::read_to_string(folder.join(schema_of(&setup.file)))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok());
    if let Some(schema) = schema {
        return from_schema(&schema, 0);
    }
    let mut data = Map::new();
    for parameter in &setup.parameters {
        let value = match parameter.kind {
            ParamType::Number => json!(0),
            ParamType::Boolean => json!(false),
            ParamType::Date => json!("2026-01-31"),
            ParamType::Text => json!("text"),
        };
        place(&mut data, &parameter.name, value);
    }
    // Longer names first, so that a name with parts becomes an object.
    let mut names: Vec<String> = data_fields(&text)
        .into_iter()
        .flat_map(|f| f.uses)
        .collect();
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    for name in names {
        place(&mut data, &name, json!("text"));
    }
    // Outer lists come first, so that an inner one finds its place.
    for (list, fields) in data_lists(&text) {
        let mut item = Map::new();
        for (field, number) in fields {
            let value = if number { json!(0) } else { json!("text") };
            place(&mut item, &field, value);
        }
        place_list(&mut data, &list, item);
    }
    Value::Object(data)
}

/// What has to be asked of whoever runs the template in `folder`.
pub fn asked(folder: &Path) -> Result<Value, String> {
    Ok(match Report::load(folder)? {
        Some(report) => json!({
            "query": true,
            "params": report.parameters(),
            "list": report.listing().map(|email| json!({ "email": email })),
        }),
        None => {
            let text = std::fs::read_to_string(folder.join(ENTRY)).unwrap_or_default();
            let example = data_setup(&text).map(|_| data(folder));
            json!({ "query": false, "params": [], "list": null, "example": example })
        }
    })
}

/// The body to send to render `template`, and its parameters if it has queries.
pub fn example(folder: &Path, template: &str) -> Result<(Value, Vec<Parameter>), String> {
    match Report::load(folder)? {
        Some(report) => {
            let parameters = report.parameters();
            let params: Map<String, Value> = parameters
                .iter()
                .map(|p| {
                    let value = serde_json::from_str(&p.sample).unwrap_or(Value::Null);
                    (p.name.clone(), value)
                })
                .collect();
            Ok((
                json!({ "template": template, "params": params }),
                parameters,
            ))
        }
        None => Ok((
            json!({ "template": template, "data": data(folder) }),
            Vec::new(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_without_a_schema_is_given_its_lists_as_lists() {
        let folder = tempfile::tempdir().unwrap();
        let document = typesmith_engine::gst_invoice("data.json").unwrap();
        std::fs::write(folder.path().join(ENTRY), document).unwrap();
        let made = data(folder.path());
        let item = &made["items"][0];
        assert_eq!(item["name"], "text");
        assert_eq!(item["qty"], 0);
        assert_eq!(item["rate"], 0);
    }
}
