use typesmith_engine::{
    DataOp, Document, Edit, HeaderOp, Page, ParamType, Parameter, Renderer, data_fields, data_file,
    data_setup, typed_field,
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
    assert!(typed_field("Hi {{a+}}", 9).is_none());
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

/// What a formula prints, with `JSON` as the data.
fn printed(formula: &str, mark: bool) -> String {
    let mut document = Document::new("x\n\n".into());
    insert(&mut document, 3, formula);
    if !mark {
        let mut setup = data_setup(document.text()).unwrap();
        setup.mark = false;
        document
            .data_field(&DataOp::Setup { at: 0, setup })
            .unwrap();
    }
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("a.data.json"), DATA).unwrap();
    // The value is read back out of the compiled page.
    let text = format!(
        "{}\n#metadata(json.encode({}))<out>",
        document.text(),
        document.text()
            [data_fields(document.text())[0].from + 1..data_fields(document.text())[0].to]
            .to_owned()
    );
    let mut renderer = Renderer::new();
    renderer.set_root(Some(folder.path().to_owned()));
    let value = renderer.label(&text, "out").unwrap();
    value.trim().trim_matches('"').replace("\\\"", "\"")
}

const DATA: &str = r#"{"price": 1234.5, "qty": 3, "name": "asha", "due": "2026-12-23",
 "paid": false, "items": [{"v": 2}], "big": 123456789.125, "half": 2.675, "neg": -0.001}"#;

#[test]
fn formulas_calculate_and_format() {
    for (formula, expected) in [
        ("price * qty", "3703.5"),
        ("inr(price * qty)", "₹3,703.50"),
        ("inr(big)", "₹12,34,56,789.13"),
        ("inr(big, 0)", "₹12,34,56,789"),
        ("inr(half)", "₹2.68"),
        ("inr(neg)", "₹0.00"),
        ("inr(-qty)", "-₹3.00"),
        ("number(100000)", "1,00,000.00"),
        ("0.1 + 0.2", "0.3"),
        ("round(price / 7, 3)", "176.357"),
        ("items.0.v + qty % 2", "3"),
        ("date(due)", "23/12/2026"),
        ("date(adddays(due, 10), 'dd mmm yyyy')", "02 Jan 2027"),
        ("days('2026-12-01', due)", "22"),
        ("upper(name) + \" R\"", "ASHA R"),
        ("if(paid, 'Paid', 'Due')", "Due"),
        ("qty >= 3 and not paid", "Yes"),
        ("default(city, 'Pune')", "Pune"),
        ("price * missing", "0*"),
        ("inr(price + missing)", "₹1,234.50*"),
        ("price / 0", "{{price / 0}}"),
        ("name * 2", "{{name * 2}}"),
        ("date('2026-02-30')", "{{date('2026-02-30')}}"),
    ] {
        assert_eq!(printed(formula, true), expected, "{formula}");
    }
    assert_eq!(printed("price * missing", false), "0");
}

#[test]
fn formulas_are_one_unit_and_nothing_else_is_accepted() {
    let mut document = Document::new("Total: ".into());
    let end = insert(&mut document, 7, "inr(price * qty)");
    let field = data_fields(document.text()).remove(0);
    assert_eq!(field.uses, ["price", "qty"]);
    let pages = render(document.text());
    assert!(
        pages[0]
            .glyphs
            .iter()
            .any(|g| g.start == field.from && g.end == end)
    );
    for bad in ["#panic()", "read(\"x\")", "a; b", "eval(a)", "((((", "a +"] {
        let op = DataOp::Insert {
            from: 0,
            to: 0,
            path: bad.into(),
            file: "a.data.json".into(),
        };
        assert!(document.data_field(&op).is_err(), "{bad}");
    }
}

#[test]
fn parameters_fill_in_for_missing_data_and_are_checked() {
    let mut document = Document::new("x ".into());
    insert(&mut document, 2, "heading");
    let mut setup = data_setup(document.text()).unwrap();
    setup.parameters = vec![Parameter {
        name: "heading".into(),
        kind: ParamType::Text,
        default: "Sales".into(),
    }];
    let op = DataOp::Setup {
        at: document.text().len(),
        setup: setup.clone(),
    };
    let (_, at) = document.data_field(&op).unwrap();
    assert_eq!(at, document.text().len());
    assert_eq!(data_setup(document.text()).unwrap(), setup);
    assert_eq!(render(document.text())[0].glyphs.len(), "x Sales".len());

    setup.parameters[0].kind = ParamType::Number;
    assert!(
        document
            .data_field(&DataOp::Setup { at: 0, setup })
            .is_err()
    );
}

#[test]
fn typed_formulas_are_recognised() {
    let text = "{{inr(price * qty)}}";
    assert_eq!(
        typed_field(text, text.len()).unwrap().path,
        "inr(price * qty)"
    );
    let text = r"{{if(paid, “Yes”, qty \- 1)}}";
    assert_eq!(
        typed_field(text, text.len()).unwrap().path,
        "if(paid, \"Yes\", qty - 1)"
    );
    assert!(typed_field("{{a b c (}}", 11).is_none());
}

#[test]
fn data_is_checked_against_a_schema_without_fetching_anything() {
    let schema = r#"{"type": "object", "required": ["qty"],
        "properties": {"qty": {"type": "number"}}}"#;
    let found = typesmith_engine::data_problems(None, r#"{"qty": "3"}"#, Some(schema));
    assert!(found[0].starts_with("qty: "), "{found:?}");
    assert!(typesmith_engine::data_problems(None, r#"{"qty": 3}"#, Some(schema)).is_empty());
    let remote = r#"{"$ref": "https://example.com/s.json"}"#;
    let found = typesmith_engine::data_problems(None, "{}", Some(remote));
    assert!(
        found[0].starts_with("The schema cannot be used"),
        "{found:?}"
    );
}

#[test]
fn number_date_and_yes_no_parameters_work_in_formulas() {
    let mut document = Document::new("x ".into());
    insert(
        &mut document,
        2,
        "if(show, inr(total * rate) + \" \" + date(from), \"\")",
    );
    let mut setup = data_setup(document.text()).unwrap();
    let parameter = |name: &str, kind, default: &str| Parameter {
        name: name.into(),
        kind,
        default: default.into(),
    };
    setup.parameters = vec![
        parameter("rate", ParamType::Number, "2"),
        parameter("from", ParamType::Date, "2026-04-01"),
        parameter("show", ParamType::Boolean, "true"),
    ];
    let at = document.text().len();
    document.data_field(&DataOp::Setup { at, setup }).unwrap();
    // The data holds a total of 1250.
    let shown = render(document.text())[0].glyphs.len();
    assert_eq!(shown, "x ₹2,500.00 01/04/2026".chars().count());
}
