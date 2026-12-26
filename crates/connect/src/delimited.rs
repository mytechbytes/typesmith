//! CSV and other delimited text, as a list of rows.

use serde_json::{Map, Number, Value};

/// A plain number, and short enough to keep its digits. A leading zero, as in
/// a code or a telephone number, keeps a value as text.
fn number(text: &str) -> Option<Number> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (whole, part) = digits.split_once('.').unwrap_or((digits, "0"));
    let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let plain = all_digits(whole)
        && all_digits(part)
        && (whole == "0" || !whole.starts_with('0'))
        && digits.len() <= 15;
    plain.then(|| text.parse().ok())?
}

pub(crate) fn rows(
    text: &str,
    delimiter: &str,
    header: bool,
    numbers: bool,
) -> Result<Value, String> {
    let delimiter = match delimiter.as_bytes() {
        [one] => *one,
        b"\\t" => b'\t',
        _ => return Err("The separator is one character, such as , or ;".into()),
    };
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let mut names: Vec<String> = Vec::new();
    let mut found = Vec::new();
    for (index, record) in reader.records().enumerate() {
        let record = record.map_err(|e| format!("The file could not be read: {e}"))?;
        if index == 0 && header {
            for name in &record {
                let name = name.trim().to_owned();
                if name.is_empty() || names.contains(&name) {
                    return Err("The first row needs a different name for each column.".into());
                }
                names.push(name);
            }
            continue;
        }
        let row: Map<String, Value> = record
            .iter()
            .enumerate()
            .map(|(column, text)| {
                let name = names
                    .get(column)
                    .cloned()
                    .unwrap_or_else(|| format!("column{}", column + 1));
                let value = numbers
                    .then(|| number(text))
                    .flatten()
                    .map_or_else(|| Value::from(text), Value::Number);
                (name, value)
            })
            .collect();
        found.push(Value::Object(row));
    }
    Ok(Value::Array(found))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_numbers_become_numbers() {
        for text in ["0", "-3", "12.50", "0.5"] {
            assert!(number(text).is_some(), "{text}");
        }
        for text in [
            "007",
            "1,000",
            "1e5",
            "+1",
            ".5",
            "5.",
            "",
            "1234567890123456",
        ] {
            assert!(number(text).is_none(), "{text}");
        }
    }

    #[test]
    fn columns_without_names_are_numbered() {
        let found = rows("a\tb", "\\t", false, true).unwrap();
        assert_eq!(found.to_string(), r#"[{"column1":"a","column2":"b"}]"#);
        assert!(rows("a,a\n1,2", ",", true, true).is_err());
        assert!(rows("a,b\n1", ",", true, true).is_err());
    }
}
