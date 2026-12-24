use typesmith_engine::{Document, Edit, InlineKind, InlineOp, Renderer, inline_at, symbols};

fn marks(text: &str) -> (usize, String) {
    let (pages, problems) = Renderer::new().render(text);
    let pages = pages.unwrap_or_else(|| panic!("{problems:?}\n{text}"));
    (
        pages.iter().map(|p| p.marks.len()).sum(),
        pages.into_iter().map(|p| p.svg).collect(),
    )
}

fn insert(document: &mut Document, from: usize, to: usize, name: InlineKind) -> (usize, usize) {
    let op = InlineOp::Insert {
        from,
        to,
        name,
        url: Some("https://example.com/a?q=\"x\"".into()),
        text: None,
    };
    let selected = document.inline(&op).unwrap();
    marks(document.text());
    selected
}

#[test]
fn every_indicator_is_drawn_changed_and_backspaced() {
    use InlineKind::{Checkbox, Progress, Radio, Rating, Status};
    for name in [Checkbox, Radio, Progress, Status, Rating] {
        let mut document = Document::new("ab".into());
        insert(&mut document, 1, 1, name);
        let from = 1;
        let to = document.text().len() - ";b".len();
        assert_eq!(
            marks(document.text()).0,
            usize::from(name != Rating),
            "{name:?}"
        );

        let (start, end, mut item) = inline_at(document.text(), to).unwrap();
        assert_eq!((start, end, item.kind), (from, to, name));
        item.checked = true;
        if name == Progress {
            item.value = 80;
        }
        if name == Rating {
            item.value = 5;
        }
        document
            .inline(&InlineOp::Change { at: from, item })
            .unwrap();
        let to = document.text().len() - ";b".len();
        marks(document.text());
        document.apply(&Edit::Backspace { at: to }).unwrap();
        assert_eq!(document.text(), "ab", "{name:?}");
    }
}

#[test]
fn links_and_badges_take_the_selection_and_can_give_it_back() {
    for name in [InlineKind::Link, InlineKind::Badge] {
        let mut document = Document::new("see *this* now".into());
        insert(&mut document, 4, 10, name);
        let inside = document.text().find("this").unwrap();
        let (start, _, item) = inline_at(document.text(), inside).unwrap();
        assert_eq!(item.kind, name);
        document
            .inline(&InlineOp::Change { at: start, item })
            .unwrap();
        document
            .inline(&InlineOp::Remove {
                at: start,
                keep: true,
            })
            .unwrap();
        assert_eq!(document.text(), "see *this* now");
    }
}

#[test]
fn emoji_are_drawn_from_the_bundled_font() {
    let all = symbols(true);
    assert!(all.len() > 500);
    assert!(
        symbols(false)
            .iter()
            .any(|s| s.name == "arrow.r" && s.value == "→")
    );
    // The colour font draws bitmaps, which the page holds as images.
    assert!(marks("Smile 😀").1.contains("<image"));
    let renderer = Renderer::new();
    assert!(
        renderer
            .fonts()
            .iter()
            .any(|f| f.name == "Noto Color Emoji" && f.bundled)
    );
}

#[test]
fn a_badge_follows_a_selected_indicator_and_leaves_it_alone() {
    let mut document = Document::new(String::new());
    let (from, to) = insert(&mut document, 0, 0, InlineKind::Rating);
    assert_eq!(from, to);
    let end = document.text().len();
    insert(&mut document, 0, end, InlineKind::Badge);
    assert!(document.text().starts_with("#box(text("));
    assert!(document.text().ends_with("[Badge]"));
    assert_eq!(marks(document.text()).0, 0);
}
