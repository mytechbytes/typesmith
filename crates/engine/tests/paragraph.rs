use typesmith_engine::{Document, Edit, ListKind, ParagraphOp, Renderer, paragraph_styles};

fn set(style: &str, value: &str) -> ParagraphOp {
    ParagraphOp::Set {
        style: style.into(),
        value: Some(value.into()),
    }
}

fn unset(style: &str) -> ParagraphOp {
    ParagraphOp::Set {
        style: style.into(),
        value: None,
    }
}

const BULLETS: ParagraphOp = ParagraphOp::List {
    kind: ListKind::Bullet,
};
const NUMBERS: ParagraphOp = ParagraphOp::List {
    kind: ListKind::Number,
};

fn renders(text: &str) {
    let (pages, problems) = Renderer::new().render(text);
    assert!(pages.is_some(), "{text:?}: {problems:?}");
}

/// Applies to the range from `from` to the end of `to`, and checks that the
/// result renders and undoes cleanly.
fn change(text: &str, from: &str, to: &str, op: ParagraphOp) -> String {
    let mut document = Document::new(text.into());
    let start = text.find(from).unwrap();
    let end = start + text[start..].find(to).unwrap() + to.len();
    let (a, b) = document
        .paragraph(start, end, &op)
        .unwrap_or_else(|e| panic!("{e:?} in {text:?}"));
    let result = document.text().to_owned();
    renders(&result);
    assert!(result.get(a..b).is_some(), "{result:?} {a}..{b}");
    document.undo();
    assert_eq!(document.text(), text);
    result
}

#[test]
fn alignment_wraps_only_the_chosen_paragraph() {
    let text = "#set page(paper: \"a5\")\n\nFirst.\n\nSecond.\n\nThird.\n";
    let centred = change(text, "Second", "Second", set("align", "center"));
    assert_eq!(
        centred,
        "#set page(paper: \"a5\")\n\nFirst.\n\n#align(center)[Second.]\n\nThird.\n"
    );
    let right = change(&centred, "Second", "Second", set("align", "right"));
    assert!(right.contains("#align(right)[Second.]"), "{right}");
    assert_eq!(
        change(&right, "Second", "Second", set("align", "left")),
        text
    );
    let justified = change(text, "Second", "Second", set("align", "justify"));
    assert!(
        justified.contains("#par(justify: true)[Second.]"),
        "{justified}"
    );
}

#[test]
fn settings_stack_read_back_and_come_off() {
    let mut text = "One para.".to_owned();
    let settings = [
        ("align", "center"),
        ("leading", "1.2"),
        ("above", "12"),
        ("below", "6"),
        ("left", "1.5"),
        ("right", "1"),
        ("first", "0.5"),
        ("hanging", "0.5"),
        ("keep", ""),
        ("next", ""),
    ];
    for (style, value) in settings {
        text = change(&text, "One", "para", set(style, value));
    }
    let at = text.find("One").unwrap();
    let styles = paragraph_styles(&text, at, at);
    for (style, value) in settings {
        assert_eq!(
            styles.get(style).map(String::as_str),
            Some(value),
            "{style} in {text}"
        );
    }
    for (style, _) in settings {
        text = change(&text, "One", "para", unset(style));
    }
    assert_eq!(text, "One para.");
}

#[test]
fn handwritten_arguments_are_kept() {
    let text = "#block(fill: red, inset: 4pt)[Boxed.]\n";
    let result = change(text, "Boxed", "Boxed", set("above", "10"));
    assert_eq!(
        result,
        "#block(fill: red, inset: 4pt, above: 10pt)[Boxed.]\n"
    );
}

#[test]
fn unusable_values_never_reach_the_source() {
    let mut document = Document::new("word".into());
    assert!(document.paragraph(0, 4, &set("left", "1cm) #x(")).is_err());
    assert!(document.paragraph(0, 4, &set("align", "center]")).is_err());
    assert_eq!(document.text(), "word");
}

#[test]
fn page_breaks_go_before_and_come_off() {
    let text = "First.\n\nSecond.\n";
    let broken = change(text, "Second", "Second", set("break", ""));
    assert_eq!(broken, "First.\n\n#pagebreak(weak: true)\n\nSecond.\n");
    let at = broken.find("Second").unwrap();
    assert!(paragraph_styles(&broken, at, at).contains_key("break"));
    assert_eq!(change(&broken, "Second", "Second", unset("break")), text);
}

#[test]
fn paragraphs_become_lists_and_back() {
    let text = "Intro.\n\nOne.\n\nTwo.\n\nEnd.\n";
    let list = change(text, "One", "Two", BULLETS);
    assert_eq!(list, "Intro.\n\n- One.\n- Two.\n\nEnd.\n");
    let numbered = change(&list, "One", "Two", NUMBERS);
    assert_eq!(numbered, "Intro.\n\n+ One.\n+ Two.\n\nEnd.\n");
    assert_eq!(change(&numbered, "One", "Two", NUMBERS), text);
    let partly = change(&list, "Two", "Two", BULLETS);
    assert_eq!(partly, "Intro.\n\n- One.\n\nTwo.\n\nEnd.\n");
}

#[test]
fn levels_nest_and_leave_the_list() {
    let text = "- a\n- b\n- c\n";
    let deeper = change(text, "b", "b", ParagraphOp::Level { by: 1 });
    assert_eq!(deeper, "- a\n  - b\n- c\n");
    // Nothing can sit two levels below the item above it.
    assert_eq!(
        change(&deeper, "b", "b", ParagraphOp::Level { by: 1 }),
        deeper
    );
    assert_eq!(
        change(&deeper, "b", "b", ParagraphOp::Level { by: -1 }),
        text
    );
    let out = change(text, "c", "c", ParagraphOp::Level { by: -1 });
    assert_eq!(out, "- a\n- b\nc\n");
}

#[test]
fn numbering_restarts_and_continues() {
    let text = "+ a\n+ b\n\nBetween.\n\n+ c\n+ d\n";
    let continued = change(text, "c", "c", ParagraphOp::Number { start: None });
    assert_eq!(continued, "+ a\n+ b\n\nBetween.\n\n3. c\n+ d\n");
    let restarted = change(text, "b", "b", ParagraphOp::Number { start: Some(7) });
    assert_eq!(restarted, "+ a\n7. b\n\nBetween.\n\n+ c\n+ d\n");
}

#[test]
fn a_centred_list_and_heading_keep_their_markers() {
    let list = change("- a\n- b\n", "a", "b", set("align", "center"));
    assert_eq!(list, "#align(center)[\n- a\n- b\n]\n");
    let heading = change("== Title\n", "Title", "Title", set("align", "center"));
    assert_eq!(heading, "#align(center)[\n== Title\n]\n");
}

#[test]
fn enter_continues_and_ends_a_list() {
    let mut document = Document::new("- one".into());
    let at = document.apply(&Edit::Paragraph { at: 5 }).unwrap();
    assert_eq!(document.text(), "- one\n- ");
    let end = document.apply(&Edit::Paragraph { at }).unwrap();
    assert_eq!(document.text(), "- one\n\n");
    document
        .apply(&Edit::Insert {
            at: end,
            text: "after".into(),
        })
        .unwrap();
    assert_eq!(document.text(), "- one\n\nafter");
    renders(document.text());
}

#[test]
fn a_marker_typed_inside_a_wrapper_stays_literal() {
    let mut document = Document::new("#align(center)[]".into());
    document
        .apply(&Edit::Insert {
            at: 15,
            text: "-".into(),
        })
        .unwrap();
    assert_eq!(document.text(), "#align(center)[\\-]");
}

#[test]
fn a_handwritten_wrapper_is_never_taken_apart() {
    for text in [
        "#block(fill: red)[\nOne.\n\nTwo.\n]\n",
        "#block(fill: red)[\n#set text(size: 8pt)\nOne.\n]\n",
    ] {
        let result = change(text, "One", "One", set("align", "center"));
        assert_eq!(result, format!("#align(center)[\n{}\n]\n", text.trim_end()));
    }
}

#[test]
fn a_new_list_item_takes_text() {
    for (text, expected) in [
        ("- a", "- a\n- new"),
        ("+ a\n\nAfter.\n", "+ a\n+ new\n\nAfter.\n"),
        ("- a\n  - b\n\nAfter.\n", "- a\n  - b\n  - new\n\nAfter.\n"),
    ] {
        let mut document = Document::new(text.into());
        let end = text.find("\n\n").unwrap_or(text.len());
        let at = document.apply(&Edit::Paragraph { at: end }).unwrap();
        document
            .apply(&Edit::Insert {
                at,
                text: "new".into(),
            })
            .unwrap_or_else(|e| panic!("{e:?} in {text:?}"));
        assert_eq!(document.text(), expected);
        renders(expected);
    }
}

#[test]
fn the_paragraph_after_a_list_is_wrapped_on_its_own() {
    let result = change("- a\n\nAfter.\n", "After", "After", set("align", "center"));
    assert_eq!(result, "- a\n\n#align(center)[After.]\n");
    let result = change("Before.\n\n- a\n", "- a", "a", set("align", "right"));
    assert_eq!(result, "Before.\n\n#align(right)[\n- a\n]\n");
}

#[test]
fn a_caret_changes_the_kind_of_its_whole_list_level() {
    let text = "- a\n- b\n  - c\n- d\n";
    let mut document = Document::new(text.into());
    let at = text.find('b').unwrap();
    document.paragraph(at, at, &NUMBERS).unwrap();
    assert_eq!(document.text(), "+ a\n+ b\n  - c\n+ d\n");
    // Taking the number off only affects the line with the caret.
    let at = document.text().find('b').unwrap();
    document.paragraph(at, at, &NUMBERS).unwrap();
    assert_eq!(document.text(), "+ a\n\nb\n\n  - c\n+ d\n");
}

fn press(document: &mut Document, at: usize) -> usize {
    document.apply(&Edit::Paragraph { at }).unwrap()
}

#[test]
fn each_paragraph_after_enter_has_its_own_wrapper() {
    let mut document = Document::new("#align(right)[Date]".into());
    let at = press(&mut document, 18);
    assert_eq!(document.text(), "#align(right)[Date]\n\n#align(right)[]");
    document
        .apply(&Edit::Insert {
            at,
            text: "Dear".into(),
        })
        .unwrap();
    let start = document.text().find("Dear").unwrap();
    document
        .paragraph(start, start, &set("align", "left"))
        .unwrap();
    assert_eq!(document.text(), "#align(right)[Date]\n\nDear");
    renders(document.text());
}

#[test]
fn an_empty_wrapped_paragraph_can_be_aligned_or_removed() {
    let mut document = Document::new("#align(right)[Date]".into());
    let at = press(&mut document, 18);
    assert_eq!(paragraph_styles(document.text(), at, at)["align"], "right");
    let (at, _) = document.paragraph(at, at, &unset("align")).unwrap();
    assert_eq!(document.text(), "#align(right)[Date]\n\n");
    assert_eq!(at, document.text().len());

    let mut document = Document::new("#align(right)[Date]".into());
    let at = press(&mut document, 18);
    let back = document.apply(&Edit::Backspace { at }).unwrap();
    assert_eq!(document.text(), "#align(right)[Date]");
    assert_eq!(back, 18);
}

#[test]
fn enter_splits_stacked_wrappers() {
    let text = "#pad(left: 1cm)[#align(right)[OneTwo]]";
    let mut document = Document::new(text.into());
    press(&mut document, text.find("Two").unwrap());
    assert_eq!(
        document.text(),
        "#pad(left: 1cm)[#align(right)[One]]\n\n#pad(left: 1cm)[#align(right)[Two]]"
    );
    renders(document.text());
}

#[test]
fn an_empty_list_item_changes_level() {
    let mut document = Document::new("- a".into());
    let at = press(&mut document, 3);
    let (at, _) = document
        .paragraph(at, at, &ParagraphOp::Level { by: 1 })
        .unwrap();
    assert_eq!(document.text(), "- a\n  - ");
    assert_eq!(at, document.text().len());
    let (at, _) = document
        .paragraph(at, at, &ParagraphOp::Level { by: -1 })
        .unwrap();
    assert_eq!(document.text(), "- a\n- ");
    assert_eq!(at, document.text().len());
}

#[test]
fn a_list_starts_on_an_empty_line() {
    let mut document = Document::new("One\n\n\n\nTwo".into());
    let (cursor, _) = document.paragraph(5, 5, &NUMBERS).unwrap();
    document
        .apply(&Edit::Insert {
            at: cursor,
            text: "first".into(),
        })
        .unwrap();
    assert_eq!(document.text(), "One\n\n+ first\n\nTwo");
    renders(document.text());
}
