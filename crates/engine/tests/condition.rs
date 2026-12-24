use typesmith_engine::{
    BlockOp, Document, Edit, Renderer, TableOp, Watermark, conditions, table_at, watermark,
};

const DATA: &str = r#"{"status": "paid", "discount": 0, "items": [
  {"name": "Pen", "amount": 10}, {"name": "Mug", "amount": 900}, {"name": "Pad", "amount": 0}
]}"#;

fn renderer() -> (tempfile::TempDir, Renderer) {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("a.data.json"), DATA).unwrap();
    let mut renderer = Renderer::new();
    renderer.set_root(Some(folder.path().to_owned()));
    (folder, renderer)
}

fn printed(text: &str) -> String {
    let (_folder, mut renderer) = renderer();
    let (pages, problems) = renderer.render(text);
    assert!(pages.is_some(), "{text}\n{problems:?}");
    renderer.printed(text).join("|")
}

fn when(document: &mut Document, find: &str, when: Option<&str>, hide: bool, whole_row: bool) {
    let at = document.text().find(find).unwrap() + find.len();
    let colour = (!hide).then(|| "#cc0000".to_owned());
    document
        .table(&TableOp::When {
            at,
            to: at,
            whole_row,
            when: when.map(str::to_owned),
            colour: colour.clone(),
            fill: colour.map(|_| "#ffeeee".to_owned()),
            hide,
            file: "a.data.json".into(),
        })
        .unwrap();
}

const TABLE: &str = "#table(\n  columns: 2,\n  [Name], [Note],\n  [Discount], [none],\n  table.footer(\n    repeat: false,\n    [Total], [all],\n  ),\n)\n";

#[test]
fn cells_are_coloured_and_rows_left_out_when_a_formula_holds() {
    let mut document = Document::new(TABLE.into());
    when(
        &mut document,
        "[Name",
        Some("status = \"paid\""),
        false,
        false,
    );
    assert!(
        document
            .text()
            .contains("#set text(fill: rgb(\"#cc0000\")) if dc-when(")
    );
    let at = document
        .text()
        .find("Name];")
        .unwrap_or_else(|| document.text().find(";Name").unwrap() + 1);
    let state = table_at(document.text(), at).unwrap();
    assert_eq!(state.text_when.unwrap().when, "status = \"paid\"");
    assert_eq!(state.fill_when.unwrap().colour, "#ffeeee");
    assert_eq!(state.fill, None);
    assert_eq!(
        printed(document.text()),
        "Name|Note|Discount|none|Total|all"
    );
    // Typing goes into the cell, after the rule.
    document
        .apply(&Edit::Insert {
            at,
            text: "Item ".into(),
        })
        .unwrap();
    assert!(document.text().contains(";Item Name]"));

    when(&mut document, "[Discount", Some("discount = 0"), true, true);
    assert!(document.text().contains("..dc-hide(dc-when("));
    assert_eq!(printed(document.text()), "Item Name|Note|Total|all");
    // A column added later belongs to the hidden row too.
    let at = document.text().find("[Discount").unwrap() + 1;
    document
        .table(&TableOp::InsertColumn { at, right: true })
        .unwrap();
    assert_eq!(printed(document.text()), "Item Name|Note|Total|all");
    let at = document.text().find("[Discount").unwrap() + 1;
    assert!(table_at(document.text(), at).unwrap().hidden_when.is_some());

    when(&mut document, "[Discount", None, false, true);
    assert!(!document.text().contains("dc-hide(dc-when("));
    assert!(printed(document.text()).contains("Discount"));
}

#[test]
fn repeating_rows_take_conditions_for_each_item() {
    let text = "#table(\n  columns: 2,\n  table.header(\n    [N], [A],\n  ),\n  [#data-field(\"item.name\")], [x],\n  table.footer(\n    repeat: false,\n    [T], [y],\n  ),\n)\n";
    let mut document = Document::new(text.into());
    let at = document.text().find("[x").unwrap() + 1;
    let rows = TableOp::Rows {
        at,
        list: Some("items".into()),
        groups: Vec::new(),
        empty: "None".into(),
        file: "a.data.json".into(),
    };
    document.table(&rows).unwrap();
    when(&mut document, "[x", Some("item.amount > 500"), false, true);
    assert_eq!(printed(document.text()), "N|A|Pen|x|Mug|x|Pad|x|T|y");
    when(&mut document, ";x", Some("item.amount = 0"), true, true);
    assert_eq!(printed(document.text()), "N|A|Pen|x|Mug|x|T|y");
    let at = document.text().find(";x").unwrap() + 1;
    let state = table_at(document.text(), at).unwrap();
    assert_eq!(state.hidden_when.as_deref(), Some("item.amount = 0"));
    assert_eq!(state.repeat.unwrap().part.as_deref(), Some("row"));
    document
        .table(&TableOp::Band {
            at,
            color: Some("#eeeeee".into()),
        })
        .unwrap();
    assert!(document.text().contains("hidden: dc-get => dc-when("));
    printed(document.text());
}

#[test]
fn a_footer_prints_once_unless_asked_to_repeat() {
    let rows = "[a], [b],\n".repeat(200);
    let text = format!(
        "#table(\n  columns: 2,\n{rows}  table.footer(\n    repeat: false,\n    [Total], [all],\n  ),\n)\n"
    );
    let count = |text: &str| {
        let (_folder, mut renderer) = renderer();
        let pages = renderer.render(text).0.unwrap();
        assert!(pages.len() > 1);
        renderer
            .printed(text)
            .iter()
            .filter(|t| *t == "Total")
            .count()
    };
    assert_eq!(count(&text), 0);
    let mut document = Document::new(text);
    let at = document.text().find("[Total").unwrap() + 1;
    assert!(!table_at(document.text(), at).unwrap().repeat_footer);
    document
        .table(&TableOp::RepeatFooter { at, on: true })
        .unwrap();
    assert_eq!(count(document.text()), 1);
}

fn add(document: &mut Document, find: &str, formula: &str) {
    let at = document.text().find(find).unwrap();
    document
        .condition(&BlockOp::Add {
            from: at,
            to: at,
            when: formula.into(),
            file: "a.data.json".into(),
        })
        .unwrap();
}

#[test]
fn a_paragraph_is_shown_only_when_its_condition_holds() {
    let mut document = Document::new("Intro\n\nPAID in full\n\nEnd\n".into());
    add(&mut document, "PAID", "status = \"paid\"");
    let found = conditions(document.text());
    assert_eq!(found[0].preview, "PAID in full");
    assert_eq!(printed(document.text()), "Intro|PAID in full|End");

    // Typing inside it, and Backspace after it, keep the block whole.
    let at = document.text().find(" in full").unwrap();
    document
        .apply(&Edit::Insert {
            at,
            text: " up".into(),
        })
        .unwrap();
    assert!(printed(document.text()).contains("PAID up in full"));
    let at = document.text().find("End").unwrap();
    let before = document.text().to_owned();
    let _ = document.apply(&Edit::Backspace { at });
    assert!(
        document.text().contains("PAID up in full"),
        "{before}\n{}",
        document.text()
    );
    assert_eq!(conditions(document.text()).len(), 1);
    printed(document.text());

    let at = conditions(document.text())[0].from;
    document
        .condition(&BlockOp::Change {
            at,
            when: "status = \"due\"".into(),
        })
        .unwrap();
    assert!(!printed(document.text()).contains("PAID"));
    let at = conditions(document.text())[0].from;
    document.condition(&BlockOp::Remove { at }).unwrap();
    assert!(conditions(document.text()).is_empty());
    assert!(printed(document.text()).contains("PAID up in full"));
}

#[test]
fn the_setup_at_the_top_cannot_be_made_conditional() {
    let mut document = Document::new("#set page(paper: \"a5\")\n\nText\n".into());
    let op = BlockOp::Add {
        from: 0,
        to: 0,
        when: "true".into(),
        file: "a.data.json".into(),
    };
    assert!(document.condition(&op).is_err());
}

#[test]
fn a_watermark_is_drawn_on_the_page_and_removed_again() {
    let mut document = Document::new("Text\n".into());
    let mark = Watermark {
        text: "DRAFT".into(),
        when: None,
    };
    document.set_watermark(Some(&mark), "a.data.json").unwrap();
    assert_eq!(watermark(document.text()), Some(mark));
    assert!(!document.text().contains("data:begin"));
    assert!(printed(document.text()).contains("DRAFT"));

    let mark = Watermark {
        text: "COPY".into(),
        when: Some("status != \"paid\"".into()),
    };
    document.set_watermark(Some(&mark), "a.data.json").unwrap();
    assert_eq!(watermark(document.text()), Some(mark));
    assert!(!printed(document.text()).contains("COPY"));
    document.set_watermark(None, "a.data.json").unwrap();
    assert_eq!(watermark(document.text()), None);
    assert!(!document.text().contains("background"));
}
