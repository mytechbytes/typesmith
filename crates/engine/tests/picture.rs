use typesmith_engine::{Document, Edit, Picture, PictureOp, Renderer, picture_at};

const DOT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20"/></svg>"#;

fn renderer() -> Renderer {
    let folder = std::env::temp_dir().join("typesmith-picture-test/assets");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("dot.svg"), DOT).unwrap();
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
        picture: picture.clone(),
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
    let text = "#image(\"assets/dot.svg\", height: 1cm)";
    assert!(picture_at(text, 0).is_none());
    assert!(placed(text).is_empty());
    let mut document = Document::new(text.into());
    let change = PictureOp::Change {
        at: 0,
        picture: Picture::default(),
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
