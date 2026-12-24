//! A sample GST invoice with made-up details.

use crate::code::{self, Code, CodeKind};
use crate::condition;
use crate::data::{self, DataSetup};
use crate::document::{Document, EditError};
use crate::table::{Group, TableOp};

const SOURCE: &str = include_str!("sample/gst-invoice.typ");

/// The data the sample reads.
pub const GST_INVOICE_DATA: &str = include_str!("sample/gst-invoice.json");

const TAXABLE: &str = "sum(items, item.qty * item.rate)";
/// Each of CGST and SGST, then IGST.
const HALF: &str = "tax(items, item.qty * item.rate, item.gst, 2)";
const WHOLE: &str = "tax(items, item.qty * item.rate, item.gst, 1)";
const WITHIN_STATE: &str = "seller.state = buyer.state";

/// The total before it is rounded to the rupee.
fn exact() -> String {
    format!("{TAXABLE} + if({WITHIN_STATE}, 2 * {HALF}, {WHOLE})")
}

/// Puts the written call in place of each `{{formula}}`.
fn filled(template: &str) -> Option<String> {
    let exact = exact();
    let mut out = String::new();
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        let end = start + rest[start..].find("}}")?;
        let formula = rest[start + 2..end]
            .replace("TAXABLE", TAXABLE)
            .replace("HALF", HALF)
            .replace("WHOLE", WHOLE)
            .replace("EXACT", &exact);
        out.push_str(&rest[..start]);
        out.push_str(&data::write(&formula)?);
        rest = &rest[end + 2..];
    }
    out.push_str(rest);
    let link = format!(
        "\"upi://pay?pa=\" + seller.upi + \"&am=\" + round({exact}, 0) + \"&cu=INR&tn=\" + invoice.number"
    );
    let qr = code::write(&Code {
        kind: CodeKind::Qr,
        value: link,
        width: 3.0,
        height: 3.0,
    })?;
    Some(out.replace("<<qr>>", &qr))
}

/// The number of bytes up to the cell that starts with `text`, after `from`.
fn cell(document: &Document, from: usize, text: &str) -> Result<usize, EditError> {
    let found = document.text()[from..].find(text);
    found.map(|at| from + at + 1).ok_or(EditError::Protected)
}

fn leave_out(document: &mut Document, label: &str, when: &str) -> Result<(), EditError> {
    let at = cell(document, 0, &format!("[{label}]"))?;
    let op = TableOp::When {
        at,
        to: at,
        whole_row: true,
        when: Some(when.to_owned()),
        colour: None,
        fill: None,
        hide: true,
        file: String::new(),
    };
    document.table(&op).map(|_| ())
}

fn built(file: &str) -> Result<String, EditError> {
    let template = filled(SOURCE).ok_or(EditError::Protected)?;
    let mut document = Document::new(template);
    let setup = DataSetup {
        file: file.to_owned(),
        mark: true,
        parameters: Vec::new(),
    };
    // The functions go after the page setup.
    document.put_setup(0, &setup)?;

    let within = format!("not ({WITHIN_STATE})");
    leave_out(&mut document, "CGST", &within)?;
    leave_out(&mut document, "SGST", &within)?;
    leave_out(&mut document, "IGST", WITHIN_STATE)?;

    let start = cell(&document, 0, "[#data-field(\"index\")")?;
    document.table(&TableOp::Rows {
        at: start,
        list: Some("items".into()),
        groups: Vec::new(),
        empty: "No items".into(),
        file: file.to_owned(),
    })?;

    // The HSN summary has a subtotal for each code and no rows of its own.
    let summary = document
        .text()
        .find("[*HSN*], [*Taxable value*]")
        .ok_or(EditError::Protected)?;
    let empty = cell(&document, summary, "[], [], [], []")?;
    // A row for each rate within each HSN code.
    let group = |by: &str, foot| Group {
        by: by.into(),
        head: false,
        foot,
    };
    document.table(&TableOp::Rows {
        at: empty,
        list: Some("items".into()),
        groups: vec![group("hsn", false), group("gst", true)],
        empty: "No items".into(),
        file: file.to_owned(),
    })?;
    let taxable = "sum(group, item.qty * item.rate)";
    let percent = "group.key";
    let tax = format!(
        "if({WITHIN_STATE}, 2 * round({taxable} * {percent} / 200, 2), round({taxable} * {percent} / 100, 2))"
    );
    let cells = [
        data::write("parent.key"),
        data::write(&format!("inr({taxable})")),
        data::write(percent),
        data::write(&format!("inr({tax})")),
    ];
    let cells: Option<Vec<_>> = cells.into_iter().collect();
    let cells = cells.ok_or(EditError::Protected)?;
    let written: Vec<_> = cells.iter().map(|c| format!("[{c}],")).collect();
    let text = document.text();
    let foot = text[summary..]
        .find("foot2: ")
        .ok_or(EditError::Protected)?
        + summary;
    let from = text[foot..].find('\n').ok_or(EditError::Protected)? + foot + 1;
    let to = text[from..].find('\n').ok_or(EditError::Protected)? + from;
    let mut text = text.to_owned();
    text.replace_range(from..to, &format!("      {}", written.join(" ")));
    // The detail row is there to repeat by, and never shown.
    let never = condition::test("true").ok_or(EditError::Protected)?;
    let row = text[summary..]
        .find("    row: ")
        .ok_or(EditError::Protected)?
        + summary;
    let end = text[row..].find("\n    ),").ok_or(EditError::Protected)? + row + "\n    ),".len();
    text.replace_range(
        row..end,
        &format!("    row: (data-field, dc-get, dc-agg) => dc-hide({never}, ([], [], [], [],)),"),
    );
    Ok(text)
}

/// The invoice's source, reading `file`.
pub fn gst_invoice(file: &str) -> Option<String> {
    built(file).ok()
}
