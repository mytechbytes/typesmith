use typesmith_engine::{Document, EditError, Properties, Renderer, outline, properties};

fn wanted(title: &str, author: &str) -> Properties {
    Properties {
        title: Some(title.into()),
        author: Some(author.into()),
    }
}

#[test]
fn headings_are_listed_with_their_levels() {
    let text = "= One\n\nText\n\n== Two *bold*\n";
    let found: Vec<_> = outline(text)
        .into_iter()
        .map(|h| (h.level, h.title, h.offset))
        .collect();
    assert_eq!(found, [(1, "One".into(), 2), (2, "Two *bold*".into(), 16)]);
}

#[test]
fn properties_patch_only_the_named_values() {
    let mut document = Document::new("= Hi\n".into());
    document.set_properties(&wanted("A \"b\"", "Me")).unwrap();
    assert_eq!(properties(document.text()), wanted("A \"b\"", "Me"));

    let mut document = Document::new("#set document(keywords: (\"k\",), title: \"Old\")\nx".into());
    document.set_properties(&wanted("New", "Me")).unwrap();
    assert_eq!(
        document.text(),
        "#set document(keywords: (\"k\",), title: \"New\", author: \"Me\")\nx"
    );
    document.set_properties(&wanted("", "Me")).unwrap();
    assert_eq!(
        document.text(),
        "#set document(keywords: (\"k\",), author: \"Me\")\nx"
    );
}

#[test]
fn computed_values_are_left_alone() {
    let text = "#let t = \"x\"\n#set document(title: t)\n";
    assert_eq!(properties(text).title, None);
    let mut document = Document::new(text.into());
    assert_eq!(
        document.set_properties(&wanted("y", "")),
        Err(EditError::Protected)
    );
    assert_eq!(document.text(), text);
}

#[test]
fn errors_name_the_enclosing_call_and_imported_file() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("part.typ"), "ok\n#missing").unwrap();
    let mut renderer = Renderer::new();
    let (_, found) = renderer.render("#table(columns: nope)");
    assert_eq!(found[0].context.as_deref(), Some("table"));
    assert_eq!(found[0].file, None);

    renderer.set_root(Some(folder.path().to_owned()));
    let (_, found) = renderer.render("#include \"part.typ\"");
    assert_eq!(found[0].file.as_deref(), Some("part.typ"));
    assert_eq!(found[0].line, Some(2));
}
