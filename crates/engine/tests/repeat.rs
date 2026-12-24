use typesmith_engine::{
    CellMove, DataOp, Document, Edit, Group, Page, Renderer, TableLook, TableOp, data_fields,
    data_setup, table_at, typed_field,
};

const DATA: &str = r#"{"rate": 0.5, "items": [
  {"name": "Pen", "cat": "Desk", "shop": "A", "qty": 2, "price": 10.005},
  {"name": "Mug", "cat": "Kitchen", "shop": "A", "qty": 1, "price": 100},
  {"name": "Pad", "cat": "Desk", "shop": "B", "qty": 1, "price": 10.005}
], "none": []}"#;

/// The pages, and each line of text on the first one.
fn render(text: &str) -> (Vec<Page>, Vec<String>) {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("a.data.json"), DATA).unwrap();
    let mut renderer = Renderer::new();
    renderer.set_root(Some(folder.path().to_owned()));
    let (pages, problems) = renderer.render(text);
    let pages = pages.unwrap_or_else(|| panic!("{text}\n{problems:?}"));
    let printed = renderer.printed(text);
    (pages, printed)
}

fn type_at(document: &mut Document, at: usize, text: &str) -> usize {
    document
        .apply(&Edit::Insert {
            at,
            text: text.into(),
        })
        .unwrap()
}

/// A table with a heading row, one row of cells to fill and a footer.
fn table(cells: &[&str]) -> Document {
    let columns = cells.len();
    let mut document = Document::new(String::new());
    let (mut at, _) = document
        .table(&TableOp::Insert {
            at: 0,
            rows: 3,
            columns,
            header_rows: 1,
            footer_rows: 1,
            percent: 100,
            look: TableLook::Grid,
        })
        .map(|(a, b)| (b, a))
        .unwrap();
    // Into the body row.
    for _ in 0..columns {
        (_, at) = document
            .table(&TableOp::Move {
                at,
                to: CellMove::Next,
            })
            .unwrap();
    }
    for (number, cell) in cells.iter().enumerate() {
        let open = document.text()[..at].rfind('[').unwrap() + 1;
        let end = open + document.text()[open..].find(']').unwrap();
        document
            .apply(&Edit::Replace {
                from: open,
                to: end,
                text: String::new(),
            })
            .ok();
        let written = format!(
            "{}{cell}{}",
            &document.text()[..open],
            &document.text()[open..]
        );
        document = Document::new(written);
        at = open + cell.len();
        if number + 1 < cells.len() {
            (_, at) = document
                .table(&TableOp::Move {
                    at,
                    to: CellMove::Next,
                })
                .unwrap();
        }
    }
    document
}

fn body_cell(document: &Document) -> usize {
    let text = document.text();
    text.find("#data-field(\"item")
        .or_else(|| text.find("#data-calc("))
        .unwrap()
}

fn rows(document: &mut Document, list: Option<&str>, groups: &[(&str, bool, bool)]) {
    let at = body_cell(document);
    document
        .table(&TableOp::Rows {
            at,
            list: list.map(str::to_owned),
            groups: groups
                .iter()
                .map(|(by, head, foot)| Group {
                    by: (*by).into(),
                    head: *head,
                    foot: *foot,
                })
                .collect(),
            empty: "No items".into(),
            file: "a.data.json".into(),
        })
        .unwrap();
}

const NAME: &str = "#data-field(\"item.name\")";
const AMOUNT: &str = "#data-calc(\"inr(item.price)\", dc-inr(dc-get(\"item.price\"), dc-lit(2.0)))";

#[test]
fn a_row_repeats_for_each_item_and_stays_editable() {
    let mut document = table(&[NAME, AMOUNT]);
    let before = document.text().to_owned();
    rows(&mut document, Some("items"), &[]);
    let (pages, lines) = render(document.text());
    assert_eq!(lines, ["Pen", "₹10.01", "Mug", "₹100.00", "Pad", "₹10.01"]);
    // Each drawn cell is a cell of the one row, at its own height.
    let body: Vec<_> = pages[0].cells.iter().filter(|c| c.row == 1).collect();
    assert_eq!(body.len(), 6);
    assert!(
        body.iter().all(|c| c.height > 10.0 && c.height < 40.0),
        "{body:?}"
    );
    let at = body_cell(&document);
    let state = table_at(document.text(), at).unwrap().repeat.unwrap();
    assert_eq!(
        (state.list.as_str(), state.part.as_deref()),
        ("items", Some("row"))
    );

    document.undo();
    assert_eq!(document.text(), before);
    document.redo();
    let at = body_cell(&document);
    document
        .table(&TableOp::InsertColumn { at, right: true })
        .unwrap();
    assert_eq!(render(document.text()).1.len(), 6);
    let at = body_cell(&document);
    document
        .table(&TableOp::InsertRow { at, below: true })
        .unwrap();
    assert!(
        table_at(document.text(), body_cell(&document))
            .unwrap()
            .rows
            == 4
    );
    render(document.text());
    rows(&mut document, None, &[]);
    assert!(!document.text().contains("..dc-rows("));
}

#[test]
fn rows_are_grouped_with_headings_and_exact_subtotals() {
    let mut document = table(&[NAME, AMOUNT]);
    rows(&mut document, Some("items"), &[("cat", true, true)]);
    let at = document.text().find("*Subtotal*").unwrap() + "*Subtotal*".len();
    type_at(&mut document, at, " ");
    let at = document.text().find("*Subtotal* ").unwrap() + "*Subtotal* ".len();
    let end = document.text()[at..].find(']').unwrap() + at;
    let formula = "#data-calc(\"inr(sum(group, item.price))\", dc-inr(dc-agg(\"sum\", \"group\", dc-get => dc-get(\"item.price\")), dc-lit(2.0)))";
    document = Document::new(format!(
        "{}{formula}{}",
        &document.text()[..end],
        &document.text()[end..]
    ));
    let lines = render(document.text()).1;
    assert_eq!(
        lines,
        [
            "Desk",
            "Pen",
            "₹10.01",
            "Pad",
            "₹10.01",
            "Subtotal",
            " ₹20.01",
            "Kitchen",
            "Mug",
            "₹100.00",
            "Subtotal",
            " ₹100.00"
        ]
    );
}

#[test]
fn two_levels_and_an_empty_list() {
    let mut document = table(&[NAME, "#data-field(\"index\")"]);
    rows(
        &mut document,
        Some("items"),
        &[("shop", true, false), ("cat", true, false)],
    );
    assert_eq!(
        render(document.text()).1,
        [
            "A", "Desk", "Pen", "1", "Kitchen", "Mug", "2", "B", "Desk", "Pad", "3"
        ]
    );
    rows(&mut document, Some("none"), &[]);
    assert_eq!(render(document.text()).1, ["No items"]);
}

#[test]
fn typed_totals_work_in_rows_and_outside_them() {
    let mut document = table(&[NAME, "{{running(item.qty)}} of {{sum(items, item.qty)}}"]);
    for _ in 0..2 {
        let end = document.text().rfind("}}").unwrap() + 2;
        let field = typed_field(document.text(), end).unwrap();
        assert!(field.uses.iter().all(|u| u == "items"), "{:?}", field.uses);
        document
            .data_field(&DataOp::Insert {
                from: field.from,
                to: field.to,
                path: field.path,
                file: "a.data.json".into(),
            })
            .unwrap();
    }
    rows(&mut document, Some("items"), &[]);
    let fields = data_fields(document.text());
    assert!(
        fields
            .iter()
            .all(|f| !f.uses.iter().any(|u| u.starts_with("item.")))
    );
    let lines = render(document.text()).1.join("");
    assert_eq!(lines, "Pen2 of 4Mug3 of 4Pad4 of 4");
}

#[test]
fn a_document_with_the_earlier_functions_is_brought_up_to_date() {
    let earlier = include_str!("../src/data/runtime-v1.typ");
    let text = format!(
        "// data:begin\n// {{\"file\":\"a.data.json\",\"mark\":true,\"parameters\":[]}}\n#let dc-file = \"a.data.json\"\n#let dc-mark = true\n#let dc-params = ()\n{earlier}// data:end\n\n#table(\n  columns: 1,\n  [#data-field(\"item.name\")],\n)\n"
    );
    assert!(data_setup(&text).is_some(), "{text}");
    let mut document = Document::new(text);
    rows(&mut document, Some("items"), &[]);
    assert_eq!(document.text().matches("// data:begin").count(), 1);
    assert_eq!(render(document.text()).1, ["Pen", "Mug", "Pad"]);
}

#[test]
fn shading_long_lists_and_removing_rows() {
    let mut document = table(&[NAME, AMOUNT]);
    rows(&mut document, Some("items"), &[("cat", true, true)]);
    let at = body_cell(&document);
    document
        .table(&TableOp::Band {
            at,
            color: Some("#eeeeee".into()),
        })
        .unwrap();
    assert!(document.text().contains("dc-count("));
    render(document.text());

    // A long list runs on to further pages.
    let folder = tempfile::tempdir().unwrap();
    let items = vec![r#"{"name": "Pen", "cat": "Desk", "price": 1}"#; 100].join(",");
    std::fs::write(
        folder.path().join("a.data.json"),
        format!(r#"{{"items": [{items}]}}"#),
    )
    .unwrap();
    let mut renderer = Renderer::new();
    renderer.set_root(Some(folder.path().to_owned()));
    let pages = renderer.render(document.text()).0.unwrap();
    assert!(pages.len() > 1, "{}", pages.len());

    // Deleting a subtotal row keeps the repetition; deleting the row that
    // repeats takes it all away.
    let at = document.text().find("*Subtotal*").unwrap();
    document.table(&TableOp::DeleteRow { at }).unwrap();
    assert!(document.text().contains("..dc-rows("));
    assert!(!document.text().contains("*Subtotal*"));
    let at = body_cell(&document);
    document.table(&TableOp::DeleteRow { at }).unwrap();
    assert!(!document.text().contains("..dc-rows("));
    render(document.text());
}
