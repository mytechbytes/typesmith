use typesmith_engine::{
    Document, Edit, Query, Renderer, StyleOp, Styles, find, paragraph_styles, style_list,
};

fn renders(text: &str) {
    let (pages, problems) = Renderer::new().render(text);
    assert!(pages.is_some(), "{text}: {problems:?}");
}

fn look(pairs: &[(&str, &str)]) -> Styles {
    pairs
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect()
}

fn at(document: &Document, word: &str) -> usize {
    document.text().find(word).unwrap()
}

fn apply(document: &mut Document, word: &str, id: &str) {
    let place = at(document, word);
    document
        .style(place, place, &StyleOp::Apply { id: id.into() })
        .unwrap_or_else(|e| panic!("{e:?} applying {id} to {:?}", document.text()));
    renders(document.text());
    let place = at(document, word);
    assert_eq!(paragraph_styles(document.text(), place, place)["style"], id);
}

fn modify(document: &mut Document, id: &str, based_on: Option<&str>, pairs: &[(&str, &str)]) {
    let op = StyleOp::Modify {
        id: id.into(),
        based_on: based_on.map(str::to_owned),
        look: look(pairs),
    };
    document
        .style(0, 0, &op)
        .unwrap_or_else(|e| panic!("{e:?} changing {id}"));
    renders(document.text());
}

#[test]
fn every_built_in_style_applies_and_undoes_in_one_step() {
    let text = "First.\n\nSecond.\n";
    for style in style_list(text) {
        let mut document = Document::new(text.into());
        apply(&mut document, "Second", &style.id);
        if style.id != "normal" {
            document.undo();
        }
        assert_eq!(document.text(), text, "{}", style.id);
    }
}

#[test]
fn styles_replace_each_other() {
    let mut document = Document::new("Name.\n".into());
    apply(&mut document, "Name", "title");
    apply(&mut document, "Name", "heading-2");
    assert!(
        document.text().contains("\n== Name."),
        "{}",
        document.text()
    );
    apply(&mut document, "Name", "quote");
    assert!(document.text().contains("#style-quote[Name.]"));
    apply(&mut document, "Name", "normal");
    assert!(
        document.text().ends_with("\n\nName.\n"),
        "{}",
        document.text()
    );
}

#[test]
fn changing_a_style_updates_the_definition_only() {
    let mut document = Document::new("A.\n\nB.\n".into());
    apply(&mut document, "A.", "title");
    apply(&mut document, "B.", "title");
    let body = document.text()[at(&document, "// styles:end")..].to_owned();
    modify(
        &mut document,
        "title",
        None,
        &[("size", "30"), ("fill", "#ff0000")],
    );
    assert!(
        document
            .text()
            .contains("#let look-title = (size: 30pt, fill: rgb(\"#ff0000\"))")
    );
    assert_eq!(&document.text()[at(&document, "// styles:end")..], body);
    let title = style_list(document.text())
        .into_iter()
        .find(|s| s.id == "title")
        .unwrap();
    assert_eq!(title.look, look(&[("size", "30"), ("fill", "#ff0000")]));
}

#[test]
fn headings_and_normal_are_restyled_with_rules() {
    let mut document = Document::new("= Top\n\nBody.\n".into());
    modify(
        &mut document,
        "heading-1",
        None,
        &[("size", "20"), ("align", "center"), ("above", "4")],
    );
    modify(
        &mut document,
        "normal",
        None,
        &[("font", "Noto Sans"), ("size", "12")],
    );
    let text = document.text();
    assert!(
        text.contains("#show heading.where(level: 1): set text(size: 20pt)"),
        "{text}"
    );
    assert!(
        text.contains("#set text(font: \"Noto Sans\", size: 12pt)"),
        "{text}"
    );
}

#[test]
fn a_style_can_be_based_on_another() {
    let mut document = Document::new("Words.\n".into());
    modify(&mut document, "quote", None, &[("italic", "")]);
    modify(&mut document, "caption", Some("quote"), &[("size", "8")]);
    let text = document.text();
    assert!(
        text.contains("#let look-caption = look-quote + (size: 8pt)"),
        "{text}"
    );
    // Neither may end up based on the other.
    let op = StyleOp::Modify {
        id: "quote".into(),
        based_on: Some("caption".into()),
        look: Styles::new(),
    };
    assert!(document.style(0, 0, &op).is_err());
}

#[test]
fn a_style_is_made_from_the_selection() {
    let mut document = Document::new("#align(center)[#strong[Warm] regards.]\n".into());
    let from = at(&document, "Warm");
    let op = StyleOp::Create {
        name: "Sign Off!".into(),
    };
    document.style(from, from + 4, &op).unwrap();
    let text = document.text();
    assert!(
        text.contains("#let look-sign-off = (weight: \"bold\", align: center)"),
        "{text}"
    );
    assert!(text.contains("#style-sign-off["), "{text}");
    assert!(!text.contains("strong"), "{text}");
    renders(text);
    assert!(
        style_list(text)
            .iter()
            .any(|s| s.name == "Sign off" && s.editable)
    );
    document.undo();
    assert_eq!(document.text(), "#align(center)[#strong[Warm] regards.]\n");
}

#[test]
fn a_hand_edited_block_is_not_rewritten() {
    let mut document = Document::new("Words.\n".into());
    apply(&mut document, "Words", "title");
    let edited = document
        .text()
        .replace("// styles:end", "#let mine = 1\n// styles:end");
    let mut document = Document::new(edited.clone());
    let op = StyleOp::Modify {
        id: "title".into(),
        based_on: None,
        look: Styles::new(),
    };
    assert!(document.style(0, 0, &op).is_err());
    assert_eq!(document.text(), edited);
    apply(&mut document, "Words", "title");
}

#[test]
fn values_cannot_smuggle_code() {
    let mut document = Document::new("x".into());
    let op = StyleOp::Modify {
        id: "title".into(),
        based_on: None,
        look: look(&[("font", "a\") #panic(")]),
    };
    assert!(document.style(0, 0, &op).is_err());
    assert_eq!(document.text(), "x");
}

#[test]
fn enter_after_a_styled_paragraph_returns_to_normal() {
    let mut document = Document::new("#let style-x(body) = body\n\n#style-x[OneTwo]".into());
    let end = at(&document, "]");
    let cursor = document.apply(&Edit::Paragraph { at: end }).unwrap();
    assert!(document.text().ends_with("#style-x[OneTwo]\n\n"));
    assert_eq!(cursor, document.text().len());
    document.undo();
    let middle = at(&document, "Two");
    document.apply(&Edit::Paragraph { at: middle }).unwrap();
    assert!(document.text().ends_with("#style-x[One]\n\n#style-x[Two]"));
    renders(document.text());
}

fn query(text: &str) -> Query {
    Query {
        text: text.into(),
        ..Query::default()
    }
}

#[test]
fn find_reads_words_and_not_code() {
    let text = "#set text(font: \"cat\")\n// cat\n= Cat\n\nA #strong[ca]t, a category.\n";
    let all = find(text, &query("cat")).unwrap();
    assert_eq!(all.len(), 3);
    let word = Query {
        whole_word: true,
        ..query("cat")
    };
    assert_eq!(find(text, &word).unwrap().len(), 2);
    let case = Query {
        match_case: true,
        ..query("Cat")
    };
    assert_eq!(find(text, &case).unwrap().len(), 1);
    let pattern = Query {
        regex: true,
        ..query("c.t")
    };
    assert_eq!(find(text, &pattern).unwrap().len(), 3);
    let broken = Query {
        regex: true,
        ..query("(")
    };
    assert!(find(text, &broken).is_err());
}

#[test]
fn replace_all_keeps_code_and_is_one_undo_step() {
    let text = "#let cat = 1\n\nA cat, *cat* and ca#strong[t] \\# cat.\n";
    let mut document = Document::new(text.into());
    let done = document
        .replace_matches(&query("cat"), "dog", None)
        .unwrap();
    assert_eq!((done.count, done.skipped), (4, 0), "{}", document.text());
    assert!(document.text().starts_with("#let cat = 1\n"));
    assert_eq!(find(document.text(), &query("dog")).unwrap().len(), 4);
    renders(document.text());
    document.undo();
    assert_eq!(document.text(), text);
}

#[test]
fn regex_replacement_uses_groups() {
    let mut document = Document::new("Singh, Vivek.".into());
    let swap = Query {
        regex: true,
        ..query(r"(\w+), (\w+)")
    };
    document.replace_matches(&swap, "$2 $1", None).unwrap();
    assert_eq!(document.text(), "Vivek Singh.");
}

#[test]
fn a_centred_style_is_centred_on_the_page() {
    let mut document = Document::new("Hi.\n".into());
    let left = |text: &str| {
        let (pages, _) = Renderer::new().render(text);
        pages.unwrap()[0].glyphs[0].x
    };
    let before = left(document.text());
    apply(&mut document, "Hi", "title");
    assert!(
        left(document.text()) > before + 100.0,
        "{}",
        document.text()
    );
}
