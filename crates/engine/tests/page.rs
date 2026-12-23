use typesmith_engine::{Document, Edit, PageSetup, Renderer, page_setup};

fn renders(text: &str) -> usize {
    let (pages, diagnostics) = Renderer::new().render(text);
    pages
        .unwrap_or_else(|| panic!("{diagnostics:?}\n{text}"))
        .len()
}

#[test]
fn page_setup_is_written_and_read_back() {
    let mut document = Document::new("Hello".into());
    let wanted = PageSetup {
        paper: "us-letter".into(),
        landscape: true,
        top: Some(2.0),
        left: Some(1.5),
        columns: 2,
        gutter: Some(1.0),
        fill: Some("#fff8e7".into()),
        ..PageSetup::default()
    };
    document.set_page_setup(&wanted, 0).unwrap();
    assert_eq!(page_setup(document.text(), 0), Some(wanted));
    renders(document.text());
    document.undo();
    assert_eq!(document.text(), "Hello");
}

#[test]
fn a_custom_size_has_no_paper() {
    let mut document = Document::new(String::new());
    let wanted = PageSetup {
        width: Some(10.0),
        height: Some(15.0),
        columns: 1,
        ..PageSetup::default()
    };
    document.set_page_setup(&wanted, 0).unwrap();
    assert_eq!(document.text(), "#set page(width: 10cm, height: 15cm)\n");
    assert_eq!(page_setup(document.text(), 0), Some(wanted));
}

#[test]
fn handwritten_page_arguments_are_kept() {
    let text = "#set page(numbering: \"1\", margin: 2cm)\n\nHello";
    let mut document = Document::new(text.into());
    let mut setup = page_setup(text, 0).unwrap();
    assert_eq!(setup.right, Some(2.0));
    setup.right = Some(3.0);
    document.set_page_setup(&setup, 0).unwrap();
    assert!(document.text().contains("numbering: \"1\")"));
    assert!(document.text().contains("right: 3cm"));
    renders(document.text());
}

#[test]
fn a_computed_page_is_left_alone() {
    let text = "#set page(margin: 1cm * 2)\n\nHello";
    assert_eq!(page_setup(text, 0), None);
    let mut document = Document::new(text.into());
    assert!(document.set_page_setup(&PageSetup::default(), 0).is_err());
    assert_eq!(document.text(), text);
}

#[test]
fn page_breaks_go_outside_containers_and_backspace_removes_them() {
    for (text, at, pages) in [
        ("One Two", 4, 2),
        ("= Head\n\nBody", 6, 2),
        ("#align(right)[Date]", 18, 2),
        ("#align(right)[OneTwo]", 17, 2),
        ("- a\n- b", 3, 2),
        ("End", 3, 2),
    ] {
        let mut document = Document::new(text.into());
        let cursor = document.apply(&Edit::PageBreak { at }).unwrap();
        assert!(document.text().contains("#pagebreak()"), "{text}");
        assert_eq!(renders(document.text()), pages, "{}", document.text());
        document.apply(&Edit::Backspace { at: cursor }).unwrap();
        assert!(!document.text().contains("#pagebreak()"), "{text}");
    }
}
