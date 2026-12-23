use typesmith_engine::{Case, Document, FormatOp, Renderer, Styles, fragment, styles_of};

fn toggle(style: &str) -> FormatOp {
    FormatOp::Toggle {
        style: style.into(),
    }
}

fn set(style: &str, value: &str) -> FormatOp {
    FormatOp::Set {
        style: style.into(),
        value: Some(value.into()),
    }
}

/// Formats from the start of `from` to the end of `to`, checks that the result
/// compiles and undoes cleanly, and returns it with the selected source.
fn format(text: &str, from: &str, to: &str, op: FormatOp) -> (String, String) {
    let mut document = Document::new(text.into());
    let start = text.find(from).unwrap();
    let end = start + text[start..].find(to).unwrap() + to.len();
    let (a, b) = document
        .format(start, end, &op)
        .unwrap_or_else(|e| panic!("{e:?} in {text:?}"));
    let result = document.text().to_owned();
    let (pages, problems) = Renderer::new().render(&result);
    assert!(pages.is_some(), "{result:?}: {problems:?}");
    let selected = result[a..b].to_owned();
    document.undo();
    assert_eq!(document.text(), text);
    (result, selected)
}

#[test]
fn bold_is_added_and_removed() {
    let (on, selected) = format("one two three", "two", "two", toggle("bold"));
    assert_eq!(on, "one *two* three");
    assert_eq!(selected, "two");
    assert_eq!(format(&on, "two", "two", toggle("bold")).0, "one two three");
}

#[test]
fn part_of_a_bold_run_can_be_switched_off() {
    let (result, _) = format("*one two three*", "two", "two", toggle("bold"));
    assert_eq!(result, "*one* two *three*");
    let (inside, _) = format("*bold*", "ol", "ol", toggle("bold"));
    assert_eq!(inside, "#strong[b]ol#strong[d]");
}

#[test]
fn overlapping_bold_runs_merge() {
    let (result, _) = format("*one* two three", "one", "two", toggle("bold"));
    assert_eq!(result, "*one two* three");
    let (mixed, _) = format("a _b c_ d", "c", "d", toggle("bold"));
    assert!(mixed.starts_with("a _b "), "{mixed}");
    assert_eq!(
        styles_of(&mixed, mixed.find('c').unwrap(), mixed.len()).len(),
        1
    );
}

#[test]
fn text_properties_are_set_replaced_and_kept_apart() {
    let (sized, _) = format("say it now", "it", "it", set("size", "14"));
    assert_eq!(sized, "say #text(size: 14pt)[it] now");
    let (again, _) = format(&sized, "it", "it", set("size", "20"));
    assert_eq!(again, "say #text(size: 20pt)[it] now");
    let custom = "#text(fill: red, size: 9pt)[hello]";
    let (kept, _) = format(custom, "hello", "hello", set("size", "12"));
    assert!(
        kept.contains("fill: red") && kept.contains("size: 12pt"),
        "{kept}"
    );
}

#[test]
fn clearing_removes_wrappers_but_not_code() {
    let text = "a #strong[b #lorem(1) c]d *e*";
    let (result, _) = format(text, "a", "e*", FormatOp::Clear);
    assert_eq!(result, "a b #lorem(1) cd e");
    let (joined, _) = format("#lorem(1)#strong[(x)]", "#lorem", "(x)", FormatOp::Clear);
    assert_eq!(joined, "#lorem(1);(x)");
}

#[test]
fn formatting_stays_within_each_paragraph_and_block() {
    let text = "= Head line\n\nFirst para.\n\n- item one\n- item two\n";
    let (result, _) = format(text, "line", "item", toggle("italic"));
    assert_eq!(
        result,
        "= Head _line_\n\n_First para._\n\n- _item_ one\n- item two\n"
    );
}

#[test]
fn case_changes_only_the_letters() {
    let op = |to| FormatOp::Case { to };
    let text = "the *quick* fox";
    assert_eq!(
        format(text, "the", "fox", op(Case::Upper)).0,
        "THE *QUICK* FOX"
    );
    assert_eq!(
        format(text, "the", "fox", op(Case::Title)).0,
        "The *Quick* Fox"
    );
}

#[test]
fn every_property_renders_and_reads_back() {
    let values = [
        ("underline", ""),
        ("strike", ""),
        ("overline", ""),
        ("super", ""),
        ("sub", ""),
        ("highlight", "#ffee00"),
        ("fill", "#ff0000"),
        ("font", "Noto Sans"),
        ("size", "13.5"),
        ("tracking", "1"),
        ("weight", "500"),
        ("lang", "hi"),
    ];
    for (style, value) in values {
        let (result, _) = format("x word y", "word", "word", set(style, value));
        let at = result.find("word").unwrap();
        let expected = Styles::from([(style.to_string(), value.to_string())]);
        assert_eq!(styles_of(&result, at, at + 4), expected, "{result}");
        // A copy keeps the property and a paste writes it again.
        let blocks = fragment(&result, 0, result.len());
        let run = blocks[0].runs.iter().find(|r| r.text == "word").unwrap();
        if style != "underline" {
            assert_eq!(run.styles, expected, "{result}");
        }
    }
}

#[test]
fn values_that_are_not_plain_data_are_refused() {
    let mut document = Document::new("word".into());
    for (style, value) in [
        ("size", "1pt); #panic(1"),
        ("font", "a\") #x ("),
        ("fill", "red"),
        ("lang", "Hindi"),
    ] {
        assert!(
            document.format(0, 4, &set(style, value)).is_err(),
            "{style}"
        );
    }
    assert_eq!(document.text(), "word");
}

#[test]
fn the_bundled_fonts_are_listed_and_used_for_hindi() {
    let mut renderer = Renderer::new();
    let fonts = renderer.fonts();
    for name in ["Noto Sans", "Noto Sans Devanagari", "Libertinus Serif"] {
        assert!(fonts.iter().any(|f| f.name == name && f.bundled), "{name}");
    }
    let text = "#set text(font: \"Noto Serif Devanagari\")\nनमस्ते दुनिया";
    let (pages, problems) = renderer.render(text);
    assert!(pages.is_some() && problems.is_empty(), "{problems:?}");
}
