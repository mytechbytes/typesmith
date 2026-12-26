use typesmith_engine::{CodeItemKind, Document, Renderer, code_items};

const TEXT: &str = r#"#set text(size: 11pt, font: "Libertinus Serif")
#let company = "Acme" // ours
#let note(body) = block(body)
#show heading: set text(fill: blue)

= Title #company

#counter("n").step()#context counter("n").display()
#table([a]) #note[hi]
"#;

fn renders(text: &str) {
    let (pages, problems) = Renderer::new().render(text);
    assert!(pages.is_some(), "{problems:?}\n{text}");
}

#[test]
fn the_code_is_listed_apart_from_what_the_page_handles() {
    use CodeItemKind::*;
    let found = code_items(TEXT);
    let kinds: Vec<_> = found.iter().map(|i| i.kind).collect();
    // `#company`, `#table` and the words stay with the page's own tools.
    assert_eq!(
        kinds,
        [Set, Variable, Function, Show, Code, Code, Code],
        "{:#?}",
        found.iter().map(|i| &i.title).collect::<Vec<_>>()
    );
    assert_eq!(found[0].fields.len(), 2);
    assert_eq!(found[1].fields[0].value, "Acme");
}

#[test]
fn values_and_code_are_changed_and_removed() {
    let mut document = Document::new(TEXT.into());
    let at = |d: &Document, word: &str| {
        code_items(d.text())
            .into_iter()
            .find(|i| i.source.starts_with(word))
            .unwrap()
            .from
    };
    let set = at(&document, "#set");
    document.set_code_field(set, "size", "14pt", 0).unwrap();
    let variable = at(&document, "#let company");
    document
        .set_code_field(variable, "value", "Sample \"Co\"", 0)
        .unwrap();
    assert!(document.text().contains("size: 14pt, font:"));
    assert!(
        document
            .text()
            .contains(r#"#let company = "Sample \"Co\"" // ours"#)
    );
    renders(document.text());

    let show = at(&document, "#show");
    document
        .change_code(show, "#show heading: set text(fill: red)", 0)
        .unwrap();
    assert!(document.change_code(show, "#show heading: (", 0).is_err());
    assert!(document.change_code(show, "plain words", 0).is_err());
    let function = at(&document, "#let note");
    document.change_code(function, "", 0).unwrap();
    assert!(!document.text().contains("let note"));
    assert!(
        document.text().contains("\"Co\\\"\" // ours\n#show"),
        "{}",
        document.text()
    );
}

#[test]
fn every_example_goes_in_and_lays_out() {
    for code in [
        "#let company = \"Your Company\"",
        "#set text(size: 11pt)",
        "#show heading: set text(fill: rgb(\"#1a5fd0\"))",
        "#let note(body) = block(fill: luma(240), inset: 8pt, body)",
        "#counter(\"item\").step()#context counter(\"item\").display()",
        "#context counter(page).display()",
        "#context { let found = query(heading.where(level: 1).before(here())); if found.len() > 0 { found.last().body } }",
        "#metadata(\"note\")",
    ] {
        let mut document = Document::new("= Head\n\nSome words.\n".into());
        let at = document.text().find("words").unwrap();
        document.insert_code(at, code).unwrap();
        renders(document.text());
        assert!(
            code_items(document.text())
                .iter()
                .any(|i| code.contains(&i.source)),
            "{}",
            document.text()
        );
        if code.starts_with("#set") || code.starts_with("#let") {
            assert!(document.text().contains(&format!("{code}\nSome words.")));
        }
    }
}

#[test]
fn the_data_functions_are_not_listed() {
    let mut document = Document::new("a\n".into());
    document
        .data_field(&typesmith_engine::DataOp::Insert {
            from: 1,
            to: 1,
            path: "name".into(),
            file: "a.data.json".into(),
        })
        .unwrap();
    assert!(
        code_items(document.text()).is_empty(),
        "{:#?}",
        code_items(document.text())
    );
}

#[test]
fn a_rule_goes_in_after_a_call_of_several_lines() {
    let call = "#block(\n  [Inside],\n)";
    for (text, expected) in [
        // At the end of the call, and in words that share its last line.
        (
            format!("{call}\n"),
            format!("#set text(size: 9pt)\n{call}\n"),
        ),
        (
            format!("Head\n\n{call} after words\n"),
            format!("Head\n\n#set text(size: 9pt)\n{call} after words\n"),
        ),
        // Two calls that share a line, each over several.
        (
            format!("{call} {call}\n"),
            format!("#set text(size: 9pt)\n{call} {call}\n"),
        ),
        // On the next line it stays there.
        (
            format!("{call}\nMore words\n"),
            format!("{call}\n#set text(size: 9pt)\nMore words\n"),
        ),
    ] {
        let at = text
            .find("words")
            .unwrap_or_else(|| text.rfind(')').unwrap() + 1);
        let mut document = Document::new(text.clone());
        document
            .insert_code(at, "#set text(size: 9pt)")
            .unwrap_or_else(|e| panic!("{e:?} in {text:?}"));
        assert_eq!(document.text(), expected);
        renders(document.text());
    }
}
