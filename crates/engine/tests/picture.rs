use typesmith_engine::{Document, Edit, Picture, PictureOp, Renderer, picture_at};

const DOT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20"/></svg>"#;

fn renderer() -> Renderer {
    let folder = std::env::temp_dir().join("typesmith-picture-test/assets");
    // Written once: tests run side by side and would read it half written.
    static WRITTEN: std::sync::Once = std::sync::Once::new();
    WRITTEN.call_once(|| {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("dot.svg"), DOT).unwrap();
    });
    let mut renderer = Renderer::new();
    renderer.set_root(folder.parent().map(Into::into));
    renderer
}

fn placed(text: &str) -> Vec<(usize, usize, f64)> {
    let (pages, problems) = renderer().render(text);
    pages
        .unwrap_or_else(|| panic!("{problems:?}\n{text}"))
        .iter()
        .flat_map(|p| p.pictures.iter().map(|i| (i.from, i.to, i.width)))
        .collect()
}

fn insert(document: &mut Document, at: usize, inline: bool) -> usize {
    let op = PictureOp::Insert {
        at,
        path: "assets/dot.svg".into(),
        inline,
    };
    document.picture(&op).unwrap().0
}

#[test]
fn a_picture_on_its_own_line_is_found_changed_and_removed() {
    let mut document = Document::new("One\n\nTwo".into());
    let cursor = insert(&mut document, 3, false);
    assert_eq!(&document.text()[cursor..], "Two");
    let start = document.text().find('#').unwrap();
    assert_eq!(placed(document.text()).len(), 1);

    let (_, mut picture) = picture_at(document.text(), start).unwrap();
    picture.width = Some("3cm".into());
    picture.align = Some("right".into());
    picture.caption = Some("A *dot*".into());
    picture.alt = Some("Dot".into());
    let change = PictureOp::Change {
        at: start,
        picture: Box::new(picture.clone()),
    };
    let (from, to) = document.picture(&change).unwrap();
    assert_eq!(picture_at(document.text(), from).unwrap().1, picture);
    let shown = placed(document.text());
    assert_eq!((shown[0].0, shown[0].1), (from, to));
    assert!((shown[0].2 - 85.04).abs() < 0.1);

    document.picture(&PictureOp::Remove { at: from }).unwrap();
    assert_eq!(document.text(), "One\n\nTwo");
}

#[test]
fn a_picture_in_a_line_is_typed_around_and_backspaced_whole() {
    let mut document = Document::new("ab".into());
    let after = insert(&mut document, 1, true);
    assert_eq!(document.text(), "a#box(image(\"assets/dot.svg\"));b");
    assert_eq!(placed(document.text()).len(), 1);
    document.apply(&Edit::Backspace { at: after }).unwrap();
    assert_eq!(document.text(), "ab");

    let mut document = Document::new("See ".into());
    let after = insert(&mut document, 4, true);
    document
        .apply(&Edit::Insert {
            at: after,
            text: ".png".into(),
        })
        .unwrap();
    assert_eq!(placed(document.text()).len(), 1);
}

#[test]
fn a_handwritten_picture_with_other_settings_is_not_offered() {
    let text = "#image(\"assets/dot.svg\", fit: \"contain\")";
    assert!(picture_at(text, 0).is_none());
    assert!(placed(text).is_empty());
    let mut document = Document::new(text.into());
    let change = PictureOp::Change {
        at: 0,
        picture: Box::default(),
    };
    assert!(document.picture(&change).is_err());
}

#[test]
fn backspace_at_the_end_of_a_selected_picture_removes_all_of_it() {
    let text =
        "One\n\n#align(center, figure(image(\"assets/dot.svg\"), caption: [A #emph[dot]]))\n\nTwo";
    let mut document = Document::new(text.into());
    let end = text.find("\n\nTwo").unwrap();
    document.apply(&Edit::Backspace { at: end }).unwrap();
    assert_eq!(document.text(), "One\n\nTwo");
}

#[test]
fn a_frame_and_spacing_are_written_read_back_and_rendered() {
    let mut document = Document::new("#image(\"assets/dot.svg\")".into());
    let some = |v: &str| Some(v.to_owned());
    let picture = Picture {
        label: None,
        path: "assets/dot.svg".into(),
        width: some("50%"),
        height: some("1in"),
        alt: some("A \"dot\""),
        caption: some("Dot \\#1"),
        align: some("center"),
        inline: false,
        border: some("2pt"),
        border_color: some("#ff0000"),
        border_style: some("dashed"),
        radius: some("4pt"),
        fill: some("#eeeeee"),
        padding: some("6pt"),
        above: some("12pt"),
        below: some("0pt"),
    };
    let change = PictureOp::Change {
        at: 0,
        picture: Box::new(picture.clone()),
    };
    document.picture(&change).unwrap();
    assert_eq!(picture_at(document.text(), 0).unwrap().1, picture);
    assert_eq!(placed(document.text()).len(), 1);

    let inline = Picture {
        inline: true,
        caption: None,
        ..picture
    };
    let change = PictureOp::Change {
        at: 0,
        picture: Box::new(inline),
    };
    document.picture(&change).unwrap();
    let read = picture_at(document.text(), 0).unwrap().1;
    assert!(read.inline && read.above.is_none() && read.border.is_some());
    assert_eq!(placed(document.text()).len(), 1);
}

#[test]
fn a_setting_that_would_break_the_picture_is_refused() {
    let mut document = Document::new("#image(\"assets/dot.svg\")".into());
    for picture in [
        Picture {
            caption: Some("] #panic() [".into()),
            ..Picture::default()
        },
        Picture {
            fill: Some("red".into()),
            ..Picture::default()
        },
    ] {
        let picture = Picture {
            path: "assets/dot.svg".into(),
            ..picture
        };
        assert!(
            document
                .picture(&PictureOp::Change {
                    at: 0,
                    picture: Box::new(picture)
                })
                .is_err()
        );
    }
}
