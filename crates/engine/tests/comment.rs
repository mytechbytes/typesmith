use typesmith_engine::{
    CommentOp, Document, Edit, Message, Renderer, comments, outline, without_comments,
};

fn said(text: &str) -> Message {
    Message {
        author: "A".into(),
        date: "2026-01-01".into(),
        text: text.into(),
    }
}

fn add(document: &mut Document, from: usize, to: usize, text: &str) {
    let op = CommentOp::Add {
        from,
        to,
        message: said(text),
    };
    document.comment(&op, 0).unwrap();
}

/// Where every glyph lands.
fn places(text: &str) -> Vec<(i64, i64)> {
    let (pages, problems) = Renderer::new().render(text);
    let pages = pages.unwrap_or_else(|| panic!("{problems:?}\n{text}"));
    pages
        .iter()
        .flat_map(|p| &p.glyphs)
        .map(|g| ((g.x * 100.0) as i64, (g.y * 100.0) as i64))
        .collect()
}

const TEXT: &str = "= Title\n\nOne two three.\n\n- item here\n";

#[test]
fn comments_never_change_what_is_printed() {
    let mut document = Document::new(TEXT.into());
    let two = TEXT.find("two").unwrap();
    add(&mut document, two, two + 3, "nasty */ /* text");
    add(&mut document, 0, 7, "on a heading");
    let item = document.text().find("- item").unwrap();
    add(&mut document, item, item, "a spot before a list");
    let end = document.text().find("three").unwrap() + 5;
    add(&mut document, end, end, "a spot after a word");
    assert_eq!(places(document.text()), places(TEXT), "{}", document.text());
    assert_eq!(without_comments(document.text()), TEXT);
    assert_eq!(outline(document.text()).len(), 1);
    let found = comments(document.text());
    assert_eq!(found.len(), 4);
    let two = found.iter().find(|c| c.quote == "two").unwrap();
    assert_eq!(two.text, "nasty */ /* text");
    assert!(found.iter().any(|c| c.quote == "Title"), "{found:?}");
}

#[test]
fn threads_are_replied_to_resolved_and_deleted() {
    let mut document = Document::new("One two.\n".into());
    add(&mut document, 4, 7, "first");
    let op = |document: &mut Document, op: CommentOp| document.comment(&op, 0).unwrap();
    op(
        &mut document,
        CommentOp::Reply {
            id: 1,
            message: said("yes"),
        },
    );
    op(
        &mut document,
        CommentOp::Change {
            id: 1,
            reply: Some(0),
            text: "no".into(),
        },
    );
    op(
        &mut document,
        CommentOp::Resolve {
            id: 1,
            resolved: true,
        },
    );
    let found = &comments(document.text())[0];
    assert!(found.resolved);
    assert_eq!(found.replies[0].text, "no");
    op(
        &mut document,
        CommentOp::Delete {
            id: 1,
            reply: Some(0),
        },
    );
    assert!(comments(document.text())[0].replies.is_empty());
    let before = document.text().to_owned();
    op(&mut document, CommentOp::Delete { id: 1, reply: None });
    assert_eq!(document.text(), "One two.\n");
    document.undo();
    assert_eq!(document.text(), before);
}

#[test]
fn editing_beside_a_marker_leaves_it_whole() {
    let mut document = Document::new("One two.\n".into());
    add(&mut document, 4, 7, "c");
    let c = comments(document.text())[0].clone();
    // Backspace at the start of the words takes the space before the marker.
    document.apply(&Edit::Backspace { at: c.from }).unwrap();
    assert_eq!(without_comments(document.text()), "Onetwo.\n");
    let c = comments(document.text())[0].clone();
    document.apply(&Edit::Delete { at: c.to }).unwrap();
    assert_eq!(without_comments(document.text()), "Onetwo\n");
    // Selected words can be removed; the comment stays on the spot.
    let c = comments(document.text())[0].clone();
    let edit = Edit::Replace {
        from: c.from,
        to: c.to,
        text: String::new(),
    };
    document.apply(&edit).unwrap();
    assert_eq!(without_comments(document.text()), "One\n");
    assert_eq!(comments(document.text())[0].quote, "");
}

#[test]
fn a_comment_is_refused_where_it_would_print_or_break() {
    for (text, at) in [
        ("A `raw` b\n", 4),
        ("#let a = \"xy\"\n", 11),
        ("a// b\n", 2),
    ] {
        let mut document = Document::new(text.into());
        let op = CommentOp::Add {
            from: at,
            to: at,
            message: said("c"),
        };
        assert!(document.comment(&op, 0).is_err(), "{}", document.text());
        assert_eq!(document.text(), text);
    }
}
