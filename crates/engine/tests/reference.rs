use typesmith_engine::{
    ContentsKind, Document, Edit, NoteKind, ReferenceOp, Renderer, code_items, references,
};

const TEXT: &str = "= One\n\nFirst words.\n\n== Two\n\nMore words.\n";

fn words(document: &Document) -> String {
    let (pages, problems) = Renderer::new().render(document.text());
    let pages = pages.unwrap_or_else(|| panic!("{problems:?}\n{}", document.text()));
    pages
        .iter()
        .flat_map(|p| p.glyphs.iter())
        .filter_map(|g| document.text().get(g.start..g.end))
        .collect()
}

fn at(document: &Document, after: &str) -> usize {
    document.text().find(after).unwrap() + after.len()
}

fn run(document: &mut Document, op: ReferenceOp) -> usize {
    document.reference(&op, 0).unwrap()
}

#[test]
fn contents_are_inserted_changed_and_removed() {
    let mut document = Document::new(TEXT.into());
    for kind in [
        ContentsKind::Tables,
        ContentsKind::Figures,
        ContentsKind::Headings,
    ] {
        run(&mut document, ReferenceOp::InsertContents { at: 0, kind });
    }
    assert_eq!(references(document.text()).contents.len(), 3);
    words(&document);
    let change = ReferenceOp::ChangeContents {
        at: 0,
        title: Some("In this *report*".into()),
        depth: Some(1),
    };
    run(&mut document, change);
    assert!(
        document
            .text()
            .starts_with("#outline(title: [In this *report*], depth: 1)\n\n")
    );
    words(&document);
    let bad = ReferenceOp::ChangeContents {
        at: 0,
        title: Some("a] #panic[".into()),
        depth: None,
    };
    assert!(document.reference(&bad, 0).is_err());
    for _ in 0..3 {
        run(&mut document, ReferenceOp::Remove { at: 0 });
    }
    assert_eq!(document.text(), TEXT);
}

#[test]
fn footnotes_are_added_changed_and_removed() {
    let mut document = Document::new(TEXT.into());
    let here = at(&document, "First words");
    let end = run(
        &mut document,
        ReferenceOp::InsertNote {
            at: here,
            kind: NoteKind::Foot,
            text: "Seen".into(),
        },
    );
    assert!(document.text().contains("words#footnote[Seen];."));
    assert_eq!(end, here + "#footnote[Seen]".len());
    assert!(words(&document).contains("Seen"));
    run(
        &mut document,
        ReferenceOp::ChangeNote {
            at: here,
            text: "Heard".into(),
        },
    );
    assert_eq!(references(document.text()).notes[0].text, "Heard");
    // The new text is one letter longer.
    document.apply(&Edit::Backspace { at: end + 1 }).unwrap();
    assert_eq!(document.text(), TEXT);
}

#[test]
fn the_first_endnote_brings_its_list_and_the_last_takes_it_away() {
    let mut document = Document::new(TEXT.into());
    let insert = |d: &mut Document, after: &str, text: &str| {
        let here = at(d, after);
        run(
            d,
            ReferenceOp::InsertNote {
                at: here,
                kind: NoteKind::End,
                text: text.into(),
            },
        )
    };
    insert(&mut document, "More words.", "Later");
    insert(&mut document, "First words.", "Sooner");
    let written = document.text().to_owned();
    assert_eq!(written.matches("#dc-endnotes()").count(), 1, "{written}");
    let printed = words(&document);
    assert!(
        printed.contains("Sooner") && printed.contains("Later"),
        "{printed}"
    );
    // The functions added are not the reader's code.
    assert!(
        code_items(&written).is_empty(),
        "{:#?}",
        code_items(&written)
    );

    let first = references(document.text()).notes[0].from;
    run(&mut document, ReferenceOp::Remove { at: first });
    assert!(document.text().contains("#dc-endnotes()\n"));
    let last = references(document.text()).notes[0].from;
    run(&mut document, ReferenceOp::Remove { at: last });
    assert_eq!(document.text(), TEXT);
    document.undo();
    document.undo();
    assert_eq!(document.text(), written);
}
