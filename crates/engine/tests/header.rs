use typesmith_engine::{
    Document, Edit, HeaderOp, PageSetup, ParagraphOp, Renderer, page_setup, paragraph_styles,
    regions,
};

fn pages(text: &str) -> Vec<Vec<(usize, usize)>> {
    let (pages, problems) = Renderer::new().render(text);
    pages
        .unwrap_or_else(|| panic!("{problems:?}\n{text}"))
        .iter()
        .map(|p| p.glyphs.iter().map(|g| (g.start, g.end)).collect())
        .collect()
}

fn with_header(text: &str, first: bool, even: bool) -> Document {
    let mut document = Document::new(text.into());
    document
        .set_header(&HeaderOp::Set { first, even }, 0)
        .unwrap();
    document
}

fn region(document: &Document, name: &str) -> (usize, usize) {
    let found = regions(document.text());
    let region = found.iter().find(|r| r.name == name).unwrap();
    (region.from, region.to)
}

fn type_into(document: &mut Document, name: &str, text: &str) -> usize {
    let (_, to) = region(document, name);
    document
        .apply(&Edit::Insert {
            at: to,
            text: text.into(),
        })
        .unwrap()
}

#[test]
fn each_page_shows_its_own_variant() {
    let mut document = with_header(
        "One\n\n#pagebreak()\n\nTwo\n\n#pagebreak()\n\nThree",
        true,
        true,
    );
    type_into(&mut document, "header", "Odd");
    type_into(&mut document, "header-first", "First");
    type_into(&mut document, "header-even", "Even");
    let shown = pages(document.text());
    for (page, name) in ["header-first", "header-even", "header"].iter().enumerate() {
        let (from, to) = region(&document, name);
        assert!(
            shown[page].iter().any(|g| g.0 >= from && g.1 <= to),
            "{name}"
        );
    }
}

#[test]
fn variants_keep_the_content_that_stays() {
    let mut document = with_header("Body", false, false);
    type_into(&mut document, "footer", "Kept");
    document
        .set_header(
            &HeaderOp::Set {
                first: true,
                even: false,
            },
            0,
        )
        .unwrap();
    let (from, to) = region(&document, "footer");
    assert_eq!(&document.text()[from..to], "Kept");
    assert_eq!(regions(document.text()).len(), 4);
    document.set_header(&HeaderOp::Remove, 0).unwrap();
    assert_eq!(document.text(), "Body");
}

#[test]
fn editing_stays_inside_the_brackets() {
    let mut document = with_header("Body", false, false);
    let at = type_into(&mut document, "header", "Acme ] Ltd");
    let (from, to) = region(&document, "header");
    assert_eq!(&document.text()[from..to], "Acme \\] Ltd");
    assert_eq!(at, to);
    assert!(document.apply(&Edit::Backspace { at: from }).is_err());
    assert!(document.apply(&Edit::PageBreak { at }).is_err());
    let (from, to) = region(&document, "header");
    document
        .paragraph(
            from,
            to,
            &ParagraphOp::Set {
                style: "align".into(),
                value: Some("right".into()),
            },
        )
        .unwrap();
    let (from, to) = region(&document, "header");
    assert_eq!(&document.text()[from..to], "#align(right)[Acme \\] Ltd]");
    assert_eq!(
        paragraph_styles(document.text(), to - 1, to - 1)["align"],
        "right"
    );
    pages(document.text());
}

#[test]
fn page_numbers_are_typed_around_and_removed_whole() {
    let mut document = with_header("Body", false, false);
    let at = type_into(&mut document, "footer", "Page ");
    let at = document
        .apply(&Edit::PageField {
            at,
            count: false,
            format: "i".into(),
        })
        .unwrap();
    let shown = pages(document.text());
    let number = document.text().find("#context").unwrap();
    assert!(shown[0].contains(&(number, at)));
    let after = document
        .apply(&Edit::Insert {
            at,
            text: ".x".into(),
        })
        .unwrap();
    pages(document.text());
    let after = document.apply(&Edit::Backspace { at: after }).unwrap();
    let after = document.apply(&Edit::Backspace { at: after }).unwrap();
    document.apply(&Edit::Backspace { at: after }).unwrap();
    let (from, to) = region(&document, "footer");
    assert_eq!(&document.text()[from..to], "Page ");
}

#[test]
fn page_setup_and_headers_do_not_disturb_each_other() {
    let mut document = with_header("Body", false, false);
    let mut setup = page_setup(document.text(), 0).unwrap();
    setup.top = Some(4.0);
    document.set_page_setup(&setup, 0).unwrap();
    document
        .set_header(
            &HeaderOp::Set {
                first: true,
                even: true,
            },
            0,
        )
        .unwrap();
    assert_eq!(
        page_setup(document.text(), 0),
        Some(PageSetup {
            top: Some(4.0),
            ..setup
        })
    );
    pages(document.text());
}

#[test]
fn a_handwritten_block_is_left_alone() {
    let text = "// header:begin\n#let page-header = [Hi]\n#set page(header: page-header, footer: none)\n// header:end\n";
    let mut document = Document::new(text.into());
    assert!(document.set_header(&HeaderOp::Remove, 0).is_err());
}

#[test]
fn page_numbers_and_totals_follow_each_restart() {
    let section = "// section:begin\n#pagebreak(weak: true)\n#counter(page).update(1)\n\
                   #metadata(none) <page-restart>\n#metadata(none) <section>\n// section:end";
    let mut document = Document::new(format!(
        "#set page(header: [p  of ])\na\n#pagebreak()\nb\n#pagebreak()\nc\n{section}\nd\n\
         #pagebreak()\ne\n"
    ));
    let at = document.text().find(" of ").unwrap();
    for (at, count) in [(at + 4, true), (at, false)] {
        document
            .apply(&Edit::PageField {
                at,
                count,
                format: "i".into(),
            })
            .unwrap();
    }
    let (pages, problems) = Renderer::new().render(document.text());
    let pages = pages.unwrap_or_else(|| panic!("{problems:?}"));
    // In roman numerals up to three, a number has as many glyphs as its value.
    let from = document.text().find("[p ").unwrap();
    let to = document.text().find("])").unwrap();
    let count = document.text().find(" of ").unwrap() + 4;
    let shown: Vec<(usize, usize)> = pages
        .iter()
        .map(|p| {
            let header = p.glyphs.iter().filter(|g| from <= g.start && g.end <= to);
            let number = header.clone().filter(|g| g.end - g.start > 30);
            let total = number.clone().filter(|g| g.start >= count).count();
            (number.count() - total, total)
        })
        .collect();
    assert_eq!(shown, [(1, 3), (2, 3), (3, 3), (1, 2), (2, 2)]);
}
