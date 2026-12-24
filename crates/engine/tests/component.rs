use typesmith_engine::{
    Component, ComponentOp, Document, Edit, FormatOp, Kind, ParagraphOp, Renderer, component_at,
};

fn renders(text: &str) {
    let (pages, problems) = Renderer::new().render(text);
    assert!(pages.is_some(), "{problems:?}\n{text}");
}

fn insert(document: &mut Document, at: usize, name: &str) -> (usize, usize) {
    let op = ComponentOp::Insert {
        at,
        name: name.into(),
    };
    let selected = document.component(&op).unwrap();
    renders(document.text());
    selected
}

fn at(document: &Document, needle: &str) -> usize {
    document.text().find(needle).unwrap()
}

fn change(document: &mut Document, from: usize, component: Component) {
    let op = ComponentOp::Change {
        at: from,
        component: Box::new(component),
    };
    let (_, cursor) = document.component(&op).unwrap();
    renders(document.text());
    // Its settings are still the ones shown.
    assert_eq!(
        component_at(document.text(), cursor).map(|(at, _)| at),
        Some(from)
    );
}

#[test]
fn text_in_a_container_is_typed_split_and_formatted() {
    let mut document = Document::new("One\n\nTwo".into());
    let (from, to) = insert(&mut document, 3, "container");
    assert_eq!(&document.text()[from..to], "Text");
    let replace = Edit::Replace {
        from,
        to,
        text: "Hello there".into(),
    };
    let end = document.apply(&replace).unwrap();
    document.apply(&Edit::Paragraph { at: end }).unwrap();
    document
        .apply(&Edit::Insert {
            at: at(&document, "]"),
            text: "More".into(),
        })
        .unwrap();
    let start = at(&document, "there");
    let bold = FormatOp::Toggle {
        style: "bold".into(),
    };
    document.format(start, start + 5, &bold).unwrap();
    let centre = ParagraphOp::Set {
        style: "align".into(),
        value: Some("center".into()),
    };
    let more = at(&document, "More");
    document.paragraph(more, more, &centre).unwrap();
    renders(document.text());

    // Everything stayed inside the container.
    let (from, container) = component_at(document.text(), at(&document, "More")).unwrap();
    assert_eq!(container.kind, Kind::Box);
    let text = document.text();
    assert!(text[from..].starts_with("#block(width: 100%"), "{text}");
    assert!(text.ends_with("]\n\nTwo"), "{text}");
    assert!(text.contains("#align(center)[More]"), "{text}");
}

#[test]
fn columns_are_added_and_taken_away_without_losing_text() {
    let mut document = Document::new(String::new());
    insert(&mut document, 0, "columns");
    let (from, mut columns) = component_at(document.text(), at(&document, "Right")).unwrap();
    columns.widths = vec!["2fr".into(), "1fr".into(), "1fr".into()];
    change(&mut document, from, columns.clone());
    assert!(document.text().contains("[Left], [Right], [Column 3]"));
    columns.widths.truncate(2);
    change(&mut document, from, columns);
    assert!(document.text().contains("Right\n\nColumn 3"));
}

#[test]
fn settings_are_read_back_and_bad_ones_refused() {
    let mut document = Document::new(String::new());
    insert(&mut document, 0, "card");
    let (from, mut card) = component_at(document.text(), at(&document, "Text")).unwrap();
    card.height = Some("3cm".into());
    card.stroke = Some("1pt".into());
    card.stroke_color = Some("#ff0000".into());
    card.stroke_style = Some("dotted".into());
    card.above = Some("20pt".into());
    change(&mut document, from, card.clone());
    assert_eq!(
        component_at(document.text(), at(&document, "Text"))
            .unwrap()
            .1
            .height,
        card.height
    );
    card.fill = Some("red".into());
    let op = ComponentOp::Change {
        at: from,
        component: Box::new(card),
    };
    assert!(document.component(&op).is_err());
}

#[test]
fn dividers_and_spacers_go_with_one_backspace() {
    for name in ["divider", "spacer"] {
        let mut document = Document::new("One\n\nTwo".into());
        let (cursor, _) = insert(&mut document, 3, name);
        assert_eq!(&document.text()[cursor..], "Two");
        assert!(component_at(document.text(), cursor).is_some());
        document.apply(&Edit::Backspace { at: cursor }).unwrap();
        assert_eq!(document.text(), "One\n\nTwo");
    }
}

#[test]
fn an_emptied_container_goes_with_backspace_and_removing_can_keep_text() {
    let mut document = Document::new(String::new());
    let (from, to) = insert(&mut document, 0, "container");
    let empty = Edit::Replace {
        from,
        to,
        text: String::new(),
    };
    document.apply(&empty).unwrap();
    document.apply(&Edit::Backspace { at: from }).unwrap();
    assert_eq!(document.text(), "");

    let mut document = Document::new("A\n\nB".into());
    insert(&mut document, 1, "columns");
    let start = at(&document, "#grid");
    document
        .component(&ComponentOp::Remove {
            at: start,
            keep: true,
        })
        .unwrap();
    assert_eq!(document.text(), "A\n\nLeft\n\nRight\n\nB");
}

fn shapes(text: &str) -> Vec<(usize, usize, f64, f64)> {
    let (pages, problems) = Renderer::new().render(text);
    pages
        .unwrap_or_else(|| panic!("{problems:?}\n{text}"))
        .iter()
        .flat_map(|p| p.shapes.iter().map(|s| (s.from, s.to, s.width, s.height)))
        .collect()
}

#[test]
fn every_shape_is_placed_changed_and_removed() {
    for name in ["rectangle", "square", "circle", "ellipse", "line"] {
        let mut document = Document::new("One\n\nTwo".into());
        let (from, to) = insert(&mut document, 3, name);
        let placed = shapes(document.text());
        assert_eq!((placed[0].0, placed[0].1), (from, to), "{name}");
        assert!(placed[0].2 > 50.0, "{name} {placed:?}");

        let (_, mut shape) = component_at(document.text(), to).unwrap();
        assert!(shape.kind.is_shape());
        shape.align = Some("center".into());
        if name != "line" {
            (shape.stroke, shape.stroke_color) = (None, None);
            shape.fill = Some("#00ff00".into());
        } else {
            shape.angle = Some("30deg".into());
        }
        change(&mut document, from, shape.clone());
        assert_eq!(shapes(document.text()).len(), 1, "{}", document.text());
        assert_eq!(
            component_at(document.text(), at(&document, "\n\nTwo"))
                .unwrap()
                .1,
            shape
        );

        let end = at(&document, "\n\nTwo");
        document.apply(&Edit::Backspace { at: end }).unwrap();
        assert_eq!(document.text(), "One\n\nTwo", "{name}");
    }
}

#[test]
fn a_shape_in_a_line_is_typed_around_and_a_divider_can_be_picked() {
    let mut document = Document::new("ab".into());
    let (from, _) = insert(&mut document, 2, "circle");
    let (_, mut circle) = component_at(document.text(), shapes(document.text())[0].1).unwrap();
    circle.inline = true;
    change(&mut document, from, circle);
    assert!(document.text().contains("#box(circle("));

    let mut document = Document::new("a#box(square(width: 1cm, stroke: none))b".into());
    let start = 1;
    let end = document.text().len() - 1;
    assert_eq!(component_at(document.text(), end).unwrap().0, start);
    document.apply(&Edit::Backspace { at: end }).unwrap();
    assert_eq!(document.text(), "ab");

    let mut document = Document::new(String::new());
    insert(&mut document, 0, "divider");
    assert_eq!(shapes(document.text()).len(), 1);
}
