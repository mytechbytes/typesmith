use typesmith_engine::{
    ContentsKind, Document, Edit, NoteKind, ReferenceOp, Renderer, Show, TargetKind, code_items,
    picture_at, references,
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
    document
        .reference(&op, 0)
        .unwrap_or_else(|e| panic!("{e:?} {op:?}\n{}", document.text()))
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

/// What is printed, read back from a PDF-free layout by the command line tool.
fn printed(document: &Document) -> String {
    let dir = std::env::temp_dir().join(format!("typesmith-ref-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let name = format!("{:?}.typ", std::thread::current().id()).replace(['(', ')'], "");
    std::fs::write(dir.join(&name), document.text()).unwrap();
    let out = std::process::Command::new("typst")
        .args(["compile", "--format", "html", "--features", "html"])
        .arg(dir.join(&name))
        .arg("-")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stderr),
        document.text()
    );
    String::from_utf8(out.stdout).unwrap()
}

const TABLE: &str = "#table(\n  columns: 2,\n  [a], [b],\n)";

fn target(document: &Document, kind: TargetKind, nth: usize) -> usize {
    references(document.text())
        .targets
        .into_iter()
        .filter(|t| t.kind == kind)
        .nth(nth)
        .unwrap()
        .from
}

#[test]
fn captions_are_put_around_tables_and_taken_away() {
    let start = format!("Words.\n\n{TABLE}\n\nAfter.\n");
    let mut document = Document::new(start.clone());
    let here = at(&document, "[a");
    let caption = |text: Option<&str>, at: usize| ReferenceOp::Caption {
        at,
        text: text.map(str::to_owned),
    };
    run(&mut document, caption(Some("Sales"), here));
    assert!(
        document
            .text()
            .contains(&format!("#figure(caption: [Sales])[\n{TABLE}\n]\n")),
        "{}",
        document.text()
    );
    words(&document);
    let here = at(&document, "[a");
    assert!(typesmith_engine::table_at(document.text(), here).is_some());
    run(&mut document, caption(Some("Sales in all"), here));
    assert_eq!(references(document.text()).targets[0].title, "Sales in all");
    let here = at(&document, "[a");
    run(&mut document, caption(None, here));
    assert_eq!(document.text(), start);
}

#[test]
fn references_print_numbers_pages_and_titles_by_chapter() {
    let mut document = Document::new(format!(
        "See here.\n\n= One\n\ntext\n\n= Two\n\n#figure(caption: [Sales])[\n{TABLE}\n]\n"
    ));
    run(
        &mut document,
        ReferenceOp::Numbering {
            headings: false,
            chapters: true,
        },
    );
    for (kind, nth, show) in [
        (TargetKind::Table, 0, Show::Number),
        (TargetKind::Table, 0, Show::Title),
        (TargetKind::Heading, 1, Show::Title),
        (TargetKind::Heading, 1, Show::Page),
    ] {
        let target = target(&document, kind, nth);
        let here = at(&document, "See here");
        run(
            &mut document,
            ReferenceOp::Link {
                at: here,
                target,
                show,
            },
        );
    }
    let page = printed(&document);
    let first = &page[..page.find("<h2").unwrap()];
    // The number is that of the table's chapter, not of the reference's.
    assert!(first.contains("2.1"), "{first}");
    assert!(
        first.contains("Sales") && first.contains("Two") && first.contains("page"),
        "{first}"
    );
    let found = references(document.text());
    assert_eq!(found.links.len(), 4);
    assert!(found.links.iter().all(|l| !l.broken));
    assert!(
        code_items(document.text()).is_empty(),
        "{:#?}",
        code_items(document.text())
    );
}

#[test]
fn a_heading_number_turns_numbering_on_and_labels_can_be_renamed() {
    let mut document = Document::new(TEXT.into());
    let here = at(&document, "More words");
    let to = target(&document, TargetKind::Heading, 0);
    run(
        &mut document,
        ReferenceOp::Link {
            at: here,
            target: to,
            show: Show::Number,
        },
    );
    assert!(references(document.text()).numbering.headings);
    assert!(document.text().contains("= One <sec-one>"));
    assert!(document.text().contains("More words#ref(<sec-one>);."));
    words(&document);
    run(
        &mut document,
        ReferenceOp::Rename {
            name: "sec-one".into(),
            to: "start".into(),
        },
    );
    assert!(document.text().contains("= One <start>") && document.text().contains("#ref(<start>)"));
    words(&document);
    let off = ReferenceOp::Numbering {
        headings: false,
        chapters: false,
    };
    assert!(document.reference(&off, 0).is_err());
    let link = references(document.text()).links[0].from;
    run(&mut document, ReferenceOp::Remove { at: link });
    document.reference(&off, 0).unwrap();
    assert!(
        !document.text().contains("numbering"),
        "{}",
        document.text()
    );
}

#[test]
fn bookmarks_go_with_their_references_and_broken_ones_are_told() {
    let mut document = Document::new(TEXT.into());
    let here = at(&document, "First");
    run(
        &mut document,
        ReferenceOp::Bookmark {
            at: here,
            name: "key-point".into(),
        },
    );
    for name in ["key-point", "two words", ""] {
        let again = ReferenceOp::Bookmark {
            at: 0,
            name: name.into(),
        };
        assert!(document.reference(&again, 0).is_err(), "{name}");
    }
    let to = target(&document, TargetKind::Bookmark, 0);
    let here = at(&document, "More words");
    let number = ReferenceOp::Link {
        at: here,
        target: to,
        show: Show::Number,
    };
    assert!(document.reference(&number, 0).is_err());
    run(
        &mut document,
        ReferenceOp::Link {
            at: here,
            target: to,
            show: Show::Page,
        },
    );
    words(&document);
    run(
        &mut document,
        ReferenceOp::RemoveBookmark {
            name: "key-point".into(),
        },
    );
    assert_eq!(document.text(), TEXT);
    let broken = Document::new("See @nothing.\n".into());
    assert!(references(broken.text()).links[0].broken);
}

#[test]
fn a_captioned_picture_keeps_its_label_however_wrapped() {
    let mut document = Document::new(
        "Look.\n\n#align(center, figure(image(\"a.png\"), caption: [Plan]))\n".into(),
    );
    let to = target(&document, TargetKind::Figure, 0);
    let here = at(&document, "Look");
    run(
        &mut document,
        ReferenceOp::Link {
            at: here,
            target: to,
            show: Show::Number,
        },
    );
    assert!(
        document
            .text()
            .contains("#align(center, [#figure(image(\"a.png\"), caption: [Plan]) <fig-1>])"),
        "{}",
        document.text()
    );
    let from = document.text().find("#align").unwrap();
    let (_, picture) = picture_at(document.text(), from).unwrap();
    assert_eq!(picture.label.as_deref(), Some("fig-1"));
}
