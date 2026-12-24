use std::collections::HashSet;

use typesmith_engine::{Proofer, accessibility, counts, printed};

const TEXT: &str = "#set text(size: 11pt)\n= The reprot\n\nShe have *two* two apples and #emph[a] colour. // nto checked\n\nRun `teh` or $x$ now.\n";

#[test]
fn faults_are_found_in_prose_and_fixed_in_place() {
    let mut proofer = Proofer::new("british");
    let found = proofer.check(TEXT, &HashSet::new());
    let said: Vec<_> = found
        .iter()
        .map(|f| (f.words.as_str(), f.kind.as_str()))
        .collect();
    let typo = found
        .iter()
        .find(|f| f.words == "reprot")
        .expect("misspelling");
    assert_eq!(&TEXT[typo.from..typo.to], "reprot", "{said:?}");
    assert!(typo.fixes.iter().any(|f| f.text == "report"), "{typo:?}");
    assert!(said.iter().any(|f| f.0 == "have"), "{said:?}");
    assert!(said.iter().any(|f| f.1 == "Repetition"), "{said:?}");
    assert!(
        !said
            .iter()
            .any(|f| ["nto", "teh", "colour", "size"].contains(&f.0)),
        "{said:?}"
    );
    let known = HashSet::from(["reprot".to_owned()]);
    assert!(
        !proofer
            .check(TEXT, &known)
            .iter()
            .any(|f| f.words == "reprot")
    );
}

#[test]
fn a_doubled_word_is_offered_for_removal() {
    let text = "We met the target target, and had had enough.\n\nenough\n";
    let found = Proofer::new("british").check(text, &HashSet::new());
    let twice: Vec<_> = found
        .iter()
        .filter(|f| f.message == "This word is written twice.")
        .collect();
    assert_eq!(twice.len(), 1, "{found:?}");
    let fix = &twice[0].fixes[0];
    assert_eq!(&text[fix.from..fix.to], " target");
}

#[test]
fn words_and_characters_are_counted() {
    let text = "= A title\n\nOne *two* three. // four\n";
    let all = counts(text, 0, text.len());
    assert_eq!(
        (all.words, all.characters, all.without_spaces),
        (5, 21, 18),
        "{all:?}"
    );
    let from = text.find("One").unwrap();
    assert_eq!(counts(text, from, from + 3).words, 1);
    assert_eq!(printed(text, 0, text.len()), "A title\n\nOne two three.");
}

#[test]
fn accessibility_faults_are_named() {
    let text = "= A\n\n=== Deep\n\n#image(\"a.png\")\n#table(columns: 2, [a], [b])\n#link(\"https://typst.app\")[here]\n";
    let words: Vec<_> = accessibility(text).into_iter().map(|f| f.words).collect();
    assert_eq!(words, ["Title", "Deep", "Picture", "Table", "here"]);
    let good = "#set document(title: \"T\")\n= A\n\n#image(\"a.png\", alt: \"x\")\n#table(columns: 1, table.header([h]), [a])\n";
    assert!(accessibility(good).is_empty(), "{:?}", accessibility(good));
}
