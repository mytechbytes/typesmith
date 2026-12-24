use typesmith_engine::{
    DataOp, Document, Edit, HeaderOp, Page, Renderer, data_fields, data_file, typed_field,
};

const JSON: &str = r##"{"customer": {"name": "Asha *Rao* #panic()"}, "total": 1250, "paid": false,
 "items": [{"name": "Pen"}]}"##;

fn render(text: &str) -> Vec<Page> {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("a.data.json"), JSON).unwrap();
    let mut renderer = Renderer::new();
    renderer.set_root(Some(folder.path().to_owned()));
    let (pages, problems) = renderer.render(text);
    pages.unwrap_or_else(|| panic!("{text}: {problems:?}"))
}

fn insert(document: &mut Document, at: usize, path: &str) -> usize {
    let op = DataOp::Insert {
        from: at,
        to: at,
        path: path.into(),
        file: "a.data.json".into(),
    };
    document.data_field(&op).unwrap().1
}

#[test]
fn a_field_shows_data_as_one_unit_and_is_undone_in_one_step() {
    let mut document = Document::new("Dear , hello".into());
    let end = insert(&mut document, 5, "customer.name");
    let field = data_fields(document.text()).remove(0);
    assert_eq!(field.to, end);
    assert_eq!(data_file(document.text()).as_deref(), Some("a.data.json"));
    let pages = render(document.text());
    let shown: Vec<_> = pages[0]
        .glyphs
        .iter()
        .filter(|g| g.start == field.from && g.end == field.to)
        .collect();
    // The data is printed as it is, markup and code characters included.
    assert_eq!(shown.len(), "Asha *Rao* #panic()".len());

    document.undo();
    assert_eq!(document.text(), "Dear , hello");
}

#[test]
fn values_of_each_kind_and_missing_ones_render() {
    let mut document = Document::new("a b c d e".into());
    for (at, path) in [
        (9, "nothing.here"),
        (7, "items.0.name"),
        (5, "paid"),
        (3, "total"),
    ] {
        insert_keeping(&mut document, at, path);
    }
    render(document.text());
}

fn insert_keeping(document: &mut Document, at: usize, path: &str) {
    // Offsets are from before the function was added at the top.
    let shift = document.text().find("a ").unwrap_or(0);
    insert(document, at + shift, path);
}

#[test]
fn typing_and_deleting_around_a_field_keeps_it_whole() {
    let mut document = Document::new("Total: ".into());
    let end = insert(&mut document, 7, "total");
    let after = document
        .apply(&Edit::Insert {
            at: end,
            text: "(x).y [z]".into(),
        })
        .unwrap();
    render(document.text());
    assert_eq!(data_fields(document.text()).len(), 1);
    assert!(after > end);

    let mut document = Document::new("ab".into());
    let end = insert(&mut document, 1, "total");
    let cursor = document.apply(&Edit::Backspace { at: end }).unwrap();
    assert!(data_fields(document.text()).is_empty());
    assert!(document.text().ends_with("ab"), "{}", document.text());
    assert_eq!(&document.text()[cursor..], "b");

    let mut document = Document::new("ab".into());
    insert(&mut document, 1, "total");
    let from = data_fields(document.text())[0].from;
    document.apply(&Edit::Delete { at: from }).unwrap();
    assert!(data_fields(document.text()).is_empty());

    let mut document = Document::new("ab".into());
    let to = insert(&mut document, 1, "total");
    let from = data_fields(document.text())[0].from;
    document
        .apply(&Edit::Replace {
            from,
            to,
            text: String::new(),
        })
        .unwrap();
    render(document.text());
    assert!(
        data_fields(document.text()).is_empty(),
        "{}",
        document.text()
    );

    let mut document = Document::new("one two".into());
    let to = insert(&mut document, 4, "total");
    let from = data_fields(document.text())[0].from;
    document
        .apply(&Edit::Replace {
            from: from - 2,
            to,
            text: "X".into(),
        })
        .unwrap();
    render(document.text());
    assert!(document.text().ends_with("onXtwo"), "{}", document.text());
}

#[test]
fn backspace_at_the_first_paragraph_leaves_the_function_alone() {
    let mut document = Document::new("Hi ".into());
    insert(&mut document, 3, "total");
    let before = document.text().to_owned();
    let at = before.find("Hi ").unwrap();
    let _ = document.apply(&Edit::Backspace { at });
    render(document.text());
    assert_eq!(data_file(document.text()).as_deref(), Some("a.data.json"));
}

#[test]
fn a_header_added_afterwards_comes_after_the_function() {
    let mut document = Document::new("Hi ".into());
    insert(&mut document, 3, "total");
    document
        .set_header(
            &HeaderOp::Set {
                first: false,
                even: false,
            },
            0,
        )
        .unwrap();
    let open = "#let page-header = [";
    let at = document.text().find(open).unwrap() + open.len();
    insert(&mut document, at, "customer.name");
    render(document.text());
    assert_eq!(data_fields(document.text()).len(), 2);
}

#[test]
fn braces_typed_by_hand_are_recognised() {
    let found = typed_field("Hi {{ customer.name }}", 22).unwrap();
    assert_eq!(
        (found.from, found.to, found.path.as_str()),
        (3, 22, "customer.name")
    );
    assert!(typed_field("Hi {{a+b}}", 10).is_none());
    assert!(typed_field("Hi {{a}", 7).is_none());
}

#[test]
fn a_copied_field_keeps_its_braces() {
    let mut document = Document::new("Dear , hello".into());
    insert(&mut document, 5, "customer.name");
    let from = document.text().find("Dear").unwrap();
    let blocks = typesmith_engine::fragment(document.text(), from, document.text().len());
    let text: String = blocks[0].runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(text, "Dear {{customer.name}}, hello");
}
