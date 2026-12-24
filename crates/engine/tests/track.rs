use typesmith_engine::{Document, Edit, Renderer, Reviewer, TrackOp, tracking, without_comments};

fn tracked(text: &str) -> Document {
    let mut document = Document::new(text.into());
    document.track(TrackOp::Switch { on: true }, 0).unwrap();
    document.set_reviewer(Reviewer {
        author: "A".into(),
        date: "2026-01-01".into(),
    });
    document
}

fn at(document: &Document, find: &str) -> usize {
    document.text().find(find).unwrap()
}

/// The text as it would be with everything accepted, and rejected.
fn both(document: &Document) -> (String, String) {
    let settle = |op: TrackOp| {
        let mut copy = Document::new(document.text().into());
        if copy.track(op.clone(), 0).is_err() {
            panic!("{op:?} failed on\n{}", document.text());
        }
        copy.track(TrackOp::Switch { on: false }, 0).unwrap();
        copy.text().to_owned()
    };
    (
        settle(TrackOp::AcceptAll { author: None }),
        settle(TrackOp::RejectAll { author: None }),
    )
}

fn lays_out(text: &str) {
    let (pages, problems) = Renderer::new().render(text);
    assert!(pages.is_some(), "{problems:?}\n{text}");
}

const TEXT: &str = "= Title\n\nOne two three.\n\n- item *bold* here\n";

#[test]
fn typing_is_one_insertion() {
    let mut document = tracked(TEXT);
    let mut cursor = at(&document, "two");
    for c in "a new ".chars() {
        let edit = Edit::Insert {
            at: cursor,
            text: c.into(),
        };
        cursor = document.apply(&edit).unwrap();
    }
    // A correction inside it leaves no trace.
    cursor = document.apply(&Edit::Backspace { at: cursor }).unwrap();
    cursor = document
        .apply(&Edit::Insert {
            at: cursor,
            text: "  ".into(),
        })
        .unwrap();
    let found = tracking(document.text()).changes;
    assert_eq!(found.len(), 1, "{}", document.text());
    assert_eq!(found[0].words.trim_end(), "a new");
    assert_eq!(&document.text()[cursor..cursor + 1], "/");
    let (accepted, rejected) = both(&document);
    assert_eq!(accepted, TEXT.replace("two", "a new  two"));
    assert_eq!(rejected, TEXT);
    lays_out(document.text());
}

#[test]
fn deleting_keeps_the_words_and_backspaces_join() {
    let mut document = tracked(TEXT);
    let mut cursor = at(&document, " three");
    for _ in 0..3 {
        cursor = document.apply(&Edit::Backspace { at: cursor }).unwrap();
    }
    let found = tracking(document.text()).changes;
    assert_eq!(found.len(), 1, "{}", document.text());
    assert!(found[0].deletion && found[0].words == "two", "{found:?}");
    for _ in 0..2 {
        cursor = document.apply(&Edit::Delete { at: cursor }).unwrap();
    }
    assert_eq!(
        tracking(document.text()).changes.len(),
        1,
        "{}",
        document.text()
    );
    let (accepted, rejected) = both(&document);
    assert_eq!(accepted, TEXT.replace("two t", ""), "{}", document.text());
    assert_eq!(rejected, TEXT);
    lays_out(document.text());
}

#[test]
fn replacing_and_new_paragraphs_are_tracked() {
    let mut document = tracked(TEXT);
    let from = at(&document, "two");
    let edit = Edit::Replace {
        from,
        to: from + 3,
        text: "2".into(),
    };
    document.apply(&edit).unwrap();
    let dot = at(&document, ".\n\n-") + 1;
    let cursor = document.apply(&Edit::Paragraph { at: dot }).unwrap();
    document
        .apply(&Edit::Insert {
            at: cursor,
            text: "More.".into(),
        })
        .unwrap();
    let bold = at(&document, "bold");
    let edit = Edit::Replace {
        from: bold,
        to: bold + 4,
        text: "strong".into(),
    };
    document.apply(&edit).unwrap();
    let (accepted, rejected) = both(&document);
    assert_eq!(rejected, TEXT, "{}", document.text());
    assert!(accepted.contains("One 2 three.\n\nMore."), "{accepted}");
    assert!(accepted.contains("*strong*"), "{accepted}");
    assert_eq!(without_comments(document.text()), accepted);
    lays_out(document.text());
}

#[test]
fn every_edit_can_be_rejected_and_undone() {
    // Each place in the text, edited each way, comes back exactly.
    let text = "= A title\n\nSome *bold* and _slanted_ words, a \\* star.\n\n- first\n- second\n";
    let mut refused = Vec::new();
    for spot in (0..=text.len()).filter(|&i| text.is_char_boundary(i)) {
        for edit in [
            Edit::Insert {
                at: spot,
                text: "x".into(),
            },
            Edit::Backspace { at: spot },
            Edit::Delete { at: spot },
            Edit::Paragraph { at: spot },
        ] {
            let mut plain = Document::new(text.into());
            if plain.apply(&edit).is_err() || plain.text() == text {
                continue;
            }
            let mut document = tracked(text);
            let by = document.text().len() - text.len();
            let shifted = match edit.clone() {
                Edit::Insert { at, text } => Edit::Insert { at: at + by, text },
                Edit::Backspace { at } => Edit::Backspace { at: at + by },
                Edit::Delete { at } => Edit::Delete { at: at + by },
                Edit::Paragraph { at } => Edit::Paragraph { at: at + by },
                other => other,
            };
            let before = document.text().to_owned();
            if document.apply(&shifted).is_err() {
                refused.push(edit);
                continue;
            }
            let (accepted, rejected) = both(&document);
            assert_eq!(rejected, text, "{edit:?}\n{}", document.text());
            assert_eq!(accepted, plain.text(), "{edit:?}\n{}", document.text());
            document.undo();
            assert_eq!(document.text(), before, "{edit:?}");
        }
    }
    assert!(refused.is_empty(), "{refused:#?}");
}

/// Long runs of edits, each starting where the last one left the caret.
#[test]
fn many_edits_together_still_accept_and_reject_cleanly() {
    let text =
        "= A title\n\nSome *bold* and _slanted_ words here, then more.\n\n- first\n- second\n";
    let mut seed = 7u64;
    let mut random = move |n: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    for run in 0..60 {
        let mut document = tracked(text);
        let mut plain = text.to_owned();
        let mut cursor = document.text().len() / 2;
        let mut log = Vec::new();
        for step in 0..25 {
            if step % 5 == 0 {
                // Move the caret somewhere in the words.
                let words: Vec<_> = ["title", "Some", "bold", "words", "more", "second"]
                    .iter()
                    .filter_map(|w| document.text().rfind(w))
                    .collect();
                if !words.is_empty() {
                    cursor = words[random(words.len())] + random(4);
                }
            }
            let edit = match random(6) {
                0 | 1 => Edit::Insert {
                    at: cursor,
                    text: "ab".into(),
                },
                2 => Edit::Insert {
                    at: cursor,
                    text: " ".into(),
                },
                3 => Edit::Backspace { at: cursor },
                4 => Edit::Delete { at: cursor },
                _ => Edit::Paragraph { at: cursor },
            };
            log.push(format!("{edit:?}"));
            let before = document.text().to_owned();
            match document.apply(&edit) {
                Ok(at) => cursor = at,
                Err(_) => assert_eq!(document.text(), before),
            }
            let (accepted, rejected) = both(&document);
            assert_eq!(rejected, text, "run {run} {log:#?}\n{}", document.text());
            plain = accepted;
        }
        assert_eq!(
            without_comments(document.text()),
            plain,
            "run {run} {log:#?}"
        );
        lays_out(document.text());
    }
}

#[test]
fn one_change_is_settled_alone_and_tracking_switches_off() {
    let mut document = tracked("One two.\n");
    let from = at(&document, "two");
    let edit = Edit::Replace {
        from,
        to: from + 3,
        text: "six".into(),
    };
    document.apply(&edit).unwrap();
    let ids: Vec<_> = tracking(document.text())
        .changes
        .iter()
        .map(|c| (c.id, c.deletion))
        .collect();
    assert_eq!(ids, [(1, true), (2, false)], "{}", document.text());
    document.track(TrackOp::Reject { id: 2 }, 0).unwrap();
    assert_eq!(tracking(document.text()).changes.len(), 1);
    document.track(TrackOp::Accept { id: 1 }, 0).unwrap();
    assert_eq!(document.text(), "/*track*/\nOne .\n");
    document.track(TrackOp::Switch { on: false }, 0).unwrap();
    assert_eq!(document.text(), "One .\n");
    document
        .apply(&Edit::Insert {
            at: 4,
            text: "x".into(),
        })
        .unwrap();
    assert_eq!(document.text(), "One x.\n");
}

#[test]
fn only_one_authors_changes_are_settled_when_asked() {
    let mut document = Document::new("/*track*/\nOne two.\n".to_owned());
    for (author, word) in [("Asha", "Asha-word "), ("Ben", "Ben-word ")] {
        document.set_reviewer(Reviewer {
            author: author.into(),
            date: "2026-01-01".into(),
        });
        let at = document.text().find("two").unwrap();
        document
            .apply(&Edit::Insert {
                at,
                text: word.into(),
            })
            .unwrap();
    }
    document
        .track(
            TrackOp::RejectAll {
                author: Some("Ben".into()),
            },
            0,
        )
        .unwrap();
    let left = tracking(document.text()).changes;
    assert_eq!(left.len(), 1, "{}", document.text());
    assert_eq!(left[0].author, "Asha");
    assert!(!document.text().contains("Ben-word"));
}
