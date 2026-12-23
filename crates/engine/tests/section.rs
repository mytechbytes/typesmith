use typesmith_engine::{Document, Edit, HeaderOp, Page, Renderer, page_setup, regions, section_at};

fn pages(text: &str) -> Vec<Page> {
    let (pages, problems) = Renderer::new().render(text);
    pages.unwrap_or_else(|| panic!("{problems:?}\n{text}"))
}

/// Two sections, with the caret returned in the second.
fn two() -> (Document, usize) {
    let mut document = Document::new("One Two".into());
    let at = document.apply(&Edit::SectionBreak { at: 4 }).unwrap();
    (document, at)
}

#[test]
fn a_section_break_starts_one_new_page() {
    let (mut document, at) = two();
    let shown = pages(document.text());
    assert_eq!(shown.iter().map(|p| p.section).collect::<Vec<_>>(), [0, 1]);
    assert_eq!(section_at(document.text(), at), 1);
    document.apply(&Edit::Backspace { at }).unwrap();
    assert_eq!(document.text(), "One\n\nTwo");
}

#[test]
fn a_section_follows_the_first_until_it_has_its_own_setup() {
    let (mut document, _) = two();
    let mut first = page_setup(document.text(), 0).unwrap();
    first.landscape = true;
    document.set_page_setup(&first, 0).unwrap();
    assert!(page_setup(document.text(), 1).unwrap().landscape);

    let mut second = page_setup(document.text(), 1).unwrap();
    second.landscape = false;
    second.top = Some(4.0);
    second.restart = true;
    document.set_page_setup(&second, 1).unwrap();
    assert_eq!(page_setup(document.text(), 1), Some(second.clone()));
    assert_eq!(page_setup(document.text(), 0), Some(first.clone()));
    let shown = pages(document.text());
    assert_eq!(shown.len(), 2);
    assert!(shown[0].width > shown[0].height && shown[1].width < shown[1].height);

    // Back to the same as the first.
    second.landscape = true;
    second.top = None;
    second.restart = false;
    document.set_page_setup(&second, 1).unwrap();
    assert!(
        !document
            .text()
            .contains("#set page(paper: \"a4\", flipped: false")
    );
    assert_eq!(page_setup(document.text(), 1), Some(first));
}

#[test]
fn a_section_can_have_its_own_header_and_first_page() {
    let (mut document, _) = two();
    let set = HeaderOp::Set {
        first: false,
        even: false,
    };
    document.set_header(&set, 0).unwrap();
    let base = regions(document.text())[0].clone();
    document
        .apply(&Edit::Insert {
            at: base.to,
            text: "Main".into(),
        })
        .unwrap();
    assert_eq!(regions(document.text()).len(), 2);

    // Its own header starts as a copy.
    document
        .set_header(
            &HeaderOp::Set {
                first: true,
                even: false,
            },
            1,
        )
        .unwrap();
    let own: Vec<_> = regions(document.text())
        .into_iter()
        .filter(|r| r.section == 1)
        .collect();
    let header = own.iter().find(|r| r.name == "header").unwrap();
    assert_eq!(&document.text()[header.from..header.to], "Main");
    let first = own.iter().find(|r| r.name == "header-first").unwrap();
    document
        .apply(&Edit::Insert {
            at: first.to,
            text: "Opening".into(),
        })
        .unwrap();
    let own: Vec<_> = regions(document.text())
        .into_iter()
        .filter(|r| r.section == 1)
        .collect();
    let first = own.iter().find(|r| r.name == "header-first").unwrap();
    let shown = pages(document.text());
    assert_eq!(shown.len(), 2);
    assert!(shown[1].glyphs.iter().any(|g| g.start == first.from));

    document.set_header(&HeaderOp::Remove, 1).unwrap();
    assert_eq!(regions(document.text()).len(), 2);
}
