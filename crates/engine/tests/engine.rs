use typesmith_engine::{Document, Edit, EditError, Page, Renderer};

const HANDWRITTEN: &str = "// Keep  this   comment\n#set page(paper: \"a5\")\n#let  total(a) = { a*2 }\n\n= Heading\n\nHello world.\n\nTotal: #total(21)\n";

fn pages(renderer: &mut Renderer, text: &str) -> Vec<Page> {
    let (pages, diagnostics) = renderer.render(text);
    pages.unwrap_or_else(|| panic!("{diagnostics:?}"))
}

/// Source text covered by the glyphs, in page order.
fn mapped(text: &str, page: &Page) -> String {
    let mut last = None;
    let mut out = String::new();
    for glyph in &page.glyphs {
        if last != Some(glyph.start) {
            out.push_str(&text[glyph.start..glyph.end]);
            last = Some(glyph.start);
        }
    }
    out
}

#[test]
fn typing_patches_only_the_typed_bytes() {
    let mut document = Document::new(HANDWRITTEN.into());
    let at = HANDWRITTEN.find(" world").unwrap();
    let mut cursor = at;
    for c in " big".chars() {
        cursor = document
            .apply(&Edit::Insert {
                at: cursor,
                text: c.into(),
            })
            .unwrap();
    }
    let text = document.text();
    assert_eq!(&text[..at], &HANDWRITTEN[..at]);
    assert_eq!(&text[at..at + 4], " big");
    assert_eq!(&text[at + 4..], &HANDWRITTEN[at..]);
    while document.undo().is_some() {}
    assert_eq!(document.text(), HANDWRITTEN);
}

#[test]
fn typed_markup_stays_literal() {
    let mut renderer = Renderer::new();
    let typed = "#x *a* _b_ $c$ <d> @e [f] \\ ~ `g` http://h /* i -- ...";
    for start in ["", "Intro "] {
        let mut document = Document::new(start.into());
        let mut at = start.len();
        for c in typed.chars() {
            at = document
                .apply(&Edit::Insert { at, text: c.into() })
                .unwrap_or_else(|e| panic!("{c:?} after {:?}: {e:?}", document.text()));
        }
        let page = &pages(&mut renderer, document.text())[0];
        let shown = mapped(document.text(), page).replace('\\', "");
        assert!(shown.starts_with(&format!("{start}#x")), "{shown}");
        assert!(shown.contains("http://h /* i -- ..."), "{shown}");
    }
}

#[test]
fn line_start_markers_stay_literal() {
    for typed in ["= a", "- a", "+ a", "/ a: b", "12. a"] {
        let mut document = Document::new(String::new());
        let mut at = 0;
        for c in typed.chars() {
            at = document
                .apply(&Edit::Insert { at, text: c.into() })
                .unwrap();
        }
        assert!(
            document.text().contains('\\'),
            "{typed} became {}",
            document.text()
        );
    }
}

#[test]
fn code_is_protected() {
    let mut document = Document::new(HANDWRITTEN.into());
    let inside = HANDWRITTEN.find("paper").unwrap();
    assert_eq!(
        document.apply(&Edit::Insert {
            at: inside,
            text: "x".into()
        }),
        Err(EditError::Protected)
    );
    let after_call = HANDWRITTEN.find("(21)").unwrap() + 4;
    assert_eq!(
        document.apply(&Edit::Backspace { at: after_call }),
        Err(EditError::Protected)
    );
    assert_eq!(document.text(), HANDWRITTEN);
}

#[test]
fn enter_then_backspace_restores_the_text() {
    let mut document = Document::new("One two".into());
    let at = document.apply(&Edit::Paragraph { at: 3 }).unwrap();
    assert_eq!(document.text(), "One\n\n two");
    document.apply(&Edit::Backspace { at }).unwrap();
    assert_eq!(document.text(), "One two");
}

#[test]
fn backspace_removes_one_devanagari_mark_but_a_whole_emoji() {
    let mut document = Document::new("कि 👩🏾‍🔬".into());
    let end = document.text().len();
    let at = document.apply(&Edit::Backspace { at: end }).unwrap();
    assert_eq!(document.text(), "कि ");
    let at = document.apply(&Edit::Backspace { at: at - 1 }).unwrap();
    assert_eq!(&document.text()[..at], "क");
}

#[test]
fn glyphs_map_back_to_source() {
    let mut renderer = Renderer::new();
    let page = &pages(&mut renderer, HANDWRITTEN)[0];
    let shown = mapped(HANDWRITTEN, page);
    assert!(shown.contains("Heading"), "{shown}");
    assert!(shown.contains("Hello world."), "{shown}");
    // The computed total comes from code and is not editable.
    assert!(!shown.contains("42"), "{shown}");

    let hindi = "नमस्ते दुनिया";
    let page = &pages(&mut renderer, hindi)[0];
    assert!(!page.glyphs.is_empty());
    assert!(
        page.glyphs
            .iter()
            .all(|g| hindi.get(g.start..g.end).is_some())
    );
    assert_eq!(page.glyphs.iter().map(|g| g.end).max(), Some(hindi.len()));
}

#[test]
fn errors_report_line_and_column_and_pdf_is_exported() {
    let mut renderer = Renderer::new();
    let (pages, diagnostics) = renderer.render("ok\n\n#missing");
    assert!(pages.is_none());
    assert_eq!(
        (diagnostics[0].line, diagnostics[0].column),
        (Some(3), Some(2))
    );
    assert!(renderer.pdf("Hello").unwrap().starts_with(b"%PDF"));
}

#[test]
fn ten_page_refresh() {
    let paragraph = "The quick brown fox jumps over the lazy dog. ".repeat(12);
    let body = format!("{paragraph}\n\n").repeat(70);
    let mut renderer = Renderer::new();
    let mut document = Document::new(body);
    let count = pages(&mut renderer, document.text()).len();
    assert!(count >= 10, "{count}");
    let mut at = 3;
    let mut times = Vec::new();
    for _ in 0..10 {
        at = document
            .apply(&Edit::Insert {
                at,
                text: "a".into(),
            })
            .unwrap();
        let start = std::time::Instant::now();
        pages(&mut renderer, document.text());
        times.push(start.elapsed().as_millis());
    }
    times.sort();
    println!(
        "{count} pages, edit-to-pages median {} ms, worst {} ms",
        times[5], times[9]
    );
}

#[test]
fn pasted_lines_become_literal_paragraphs() {
    let mut document = Document::new(String::new());
    document
        .apply(&Edit::Insert {
            at: 0,
            text: "one\n- two\r\n= three".into(),
        })
        .unwrap();
    assert_eq!(document.text(), "one\n\n\\- two\n\n\\= three");
}

#[test]
fn typing_at_a_heading_start_adds_only_what_was_typed() {
    let mut document = Document::new("= Title".into());
    let mut at = 2;
    for c in " New ".chars() {
        at = document
            .apply(&Edit::Insert { at, text: c.into() })
            .unwrap();
    }
    assert_eq!(document.text(), "=  New Title");
}

#[test]
fn typing_right_after_an_expression_keeps_it_intact() {
    let mut document = Document::new("#let n = 1\n#n".into());
    let at = document.text().len();
    document
        .apply(&Edit::Insert {
            at,
            text: "s".into(),
        })
        .unwrap();
    assert_eq!(document.text(), "#let n = 1\n#n;s");
}
