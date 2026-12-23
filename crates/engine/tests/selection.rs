use typesmith_engine::{Block, BlockKind, Document, Edit, Renderer, Run, fragment};

fn replace(text: &str, from: &str, to: &str, with: &str) -> String {
    let mut document = Document::new(text.into());
    let start = text.find(from).unwrap();
    let end = text.find(to).unwrap() + to.len();
    document
        .apply(&Edit::Replace {
            from: start,
            to: end,
            text: with.into(),
        })
        .unwrap_or_else(|e| panic!("{e:?} in {text:?}"));
    let result = document.text().to_owned();
    while document.undo().is_some() {}
    assert_eq!(document.text(), text);
    while document.redo().is_some() {}
    assert_eq!(document.text(), result);
    let (pages, problems) = Renderer::new().render(&result);
    assert!(pages.is_some(), "{result:?}: {problems:?}");
    result
}

fn run(text: &str) -> Run {
    Run {
        text: text.into(),
        ..Run::default()
    }
}

#[test]
fn deleting_across_formatting_keeps_it_on_what_is_left() {
    assert_eq!(
        replace("one *two three* four", "e ", "two ", ""),
        "on#strong[three] four"
    );
    assert_eq!(
        replace("one, *two three* four", ", ", "two ", ""),
        "one#strong[three] four"
    );
    assert_eq!(
        replace("one *two three* four", "three", "four", ""),
        "one *two *"
    );
    assert_eq!(replace("a *bold* c", "bold", "bold", ""), "a  c");
}

#[test]
fn delimiters_left_inside_a_word_become_functions() {
    assert_eq!(
        replace("Hello *bold* end", "lo ", "bo", ""),
        "Hel#strong[ld] end"
    );
}

#[test]
fn replacing_inside_formatting_keeps_it() {
    assert_eq!(replace("a *bold* c", "bold", "bold", "new"), "a *new* c");
}

#[test]
fn deleting_keeps_code_and_comments() {
    let text = "#set page(paper: \"a5\")\nStart #lorem(2) // note\nfinish.";
    let result = replace(text, "Start", "finish", "x");
    assert_eq!(result, "#set page(paper: \"a5\")\nx#lorem(2)// note\n.");
}

#[test]
fn deleting_from_one_block_into_the_next_joins_them() {
    let text = "First line.\n\n== Title here\n\n- item one\n- item two\n";
    assert_eq!(
        replace(text, "line.", "Title ", ""),
        "First here\n\n- item one\n- item two\n"
    );
    assert_eq!(
        replace(text, "here", "item two", ""),
        "First line.\n\n== Title \n"
    );
}

#[test]
fn backspace_and_delete_handle_block_markers() {
    let apply = |text: &str, edit: Edit| {
        let mut document = Document::new(text.into());
        document.apply(&edit).unwrap();
        document.text().to_owned()
    };
    assert_eq!(
        apply("a\n\n= Title", Edit::Backspace { at: 5 }),
        "a\n\nTitle"
    );
    assert_eq!(apply("- a\n- b", Edit::Backspace { at: 6 }), "- a\nb");
    assert_eq!(apply("a\n\n= Title", Edit::Delete { at: 1 }), "aTitle");
    assert_eq!(
        apply("= Head\n\ntext", Edit::Backspace { at: 8 }),
        "= Headtext"
    );
}

#[test]
fn fragments_describe_formatting_and_skip_code() {
    let text = "= Top\n\nA *b* _c_ #underline[d] #link(\"https://x.test\")[e] \\# #lorem(1)\n\n- one\n- two\n";
    let blocks = fragment(text, 0, text.len());
    let kinds: Vec<_> = blocks.iter().map(|b| b.kind).collect();
    assert_eq!(
        kinds,
        [
            BlockKind::Heading,
            BlockKind::Paragraph,
            BlockKind::Bullet,
            BlockKind::Bullet
        ]
    );
    let runs = &blocks[1].runs;
    assert!(runs.iter().any(|r| r.bold && r.text == "b"));
    assert!(runs.iter().any(|r| r.italic && r.text == "c"));
    assert!(runs.iter().any(|r| r.underline && r.text == "d"));
    assert!(
        runs.iter()
            .any(|r| r.link.as_deref() == Some("https://x.test"))
    );
    let shown: String = runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(shown, "A b c d e #");
}

#[test]
fn pasted_fragments_read_back_the_same() {
    let bold = Run {
        bold: true,
        ..run("bold")
    };
    let linked = Run {
        link: Some("https://x.test/a\"b".into()),
        underline: true,
        italic: true,
        ..run("go")
    };
    let blocks = vec![
        Block {
            kind: BlockKind::Heading,
            level: 2,
            runs: vec![run("Notes *1*")],
        },
        Block {
            runs: vec![run("un"), bold.clone(), run("(x) #no = "), linked],
            ..Block::default()
        },
        Block {
            kind: BlockKind::Number,
            level: 0,
            runs: vec![run("- first"), bold],
        },
    ];
    let mut document = Document::new("Before.\n\nAfter.".into());
    let at = "Before.\n\n".len();
    document
        .apply(&Edit::Paste {
            from: at,
            to: at,
            blocks: blocks.clone(),
        })
        .unwrap();
    let text = document.text().to_owned();
    assert!(Renderer::new().render(&text).0.is_some(), "{text}");
    let back = fragment(&text, at, text.find("After.").unwrap());
    assert_eq!(back, blocks, "{text}");
    document.undo();
    assert_eq!(document.text(), "Before.\n\nAfter.");
}

#[test]
fn pasting_over_a_selection_is_one_undo_step() {
    let text = "keep *this* word";
    let mut document = Document::new(text.into());
    let from = text.find("word").unwrap();
    document
        .apply(&Edit::Paste {
            from,
            to: text.len(),
            blocks: vec![Block {
                runs: vec![run("thing")],
                ..Block::default()
            }],
        })
        .unwrap();
    assert_eq!(document.text(), "keep *this* thing");
    document.undo();
    assert_eq!(document.text(), text);
}
