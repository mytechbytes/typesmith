use std::collections::BTreeMap;

use typesmith_engine::{
    CiteOp, Document, Edit, Format, Renderer, citations, code_items, references, sources,
};

fn fields(all: &[(&str, &str)]) -> BTreeMap<String, String> {
    all.iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

const YAML: &str = "# mine\nharry:\n  type: Article\n  title: Magic # keep\n  author:\n  - Potter, Harry\n  - Weasley, Ron\n  date: 1998-05-02\n  note: kept\n  parent:\n    type: Periodical\n    title: Daily News\n    volume: 3\n";

const BIB: &str = "@article{harry,\n  title = {The {Great} Work},\n  author = {Potter, Harry and Weasley, Ron},\n  journaltitle = \"Daily News\",\n  year = 1998,\n  abstract = {kept},\n}\n";

#[test]
fn records_are_read_from_both_formats() {
    for (text, format) in [(YAML, Format::Yaml), (BIB, Format::Bib)] {
        let found = sources(text, format).unwrap();
        assert_eq!(found[0].key, "harry");
        let value = |n: &str| found[0].fields.get(n).map(String::as_str);
        assert_eq!(
            value("author"),
            Some("Potter, Harry; Weasley, Ron"),
            "{found:?}"
        );
        assert_eq!(value("year"), Some("1998"));
        assert_eq!(value("journal"), Some("Daily News"));
        assert_eq!(value("type"), Some("article"));
    }
}

#[test]
fn only_changed_fields_are_rewritten() {
    for (text, format) in [(YAML, Format::Yaml), (BIB, Format::Bib)] {
        let mut wanted = sources(text, format).unwrap()[0].fields.clone();
        let (same, _) =
            typesmith_engine::save_source(text, format, Some("harry"), &wanted).unwrap();
        assert_eq!(same, text);
        wanted.extend(fields(&[
            ("title", "Potions & \"such\": part 2"),
            ("publisher", "Hogwarts"),
            ("journal", "Weekly"),
            ("pages", "1-9"),
            ("doi", "10.1/x_y"),
            ("author", "Granger, Hermione"),
        ]));
        let (out, _) = typesmith_engine::save_source(text, format, Some("harry"), &wanted).unwrap();
        let back = &sources(&out, format).unwrap()[0].fields;
        for (name, value) in &wanted {
            assert_eq!(back.get(name), Some(value), "{name} in\n{out}");
        }
        assert!(out.contains("kept"), "{out}");
        wanted.insert("publisher".into(), String::new());
        wanted.insert("journal".into(), String::new());
        let (out, _) = typesmith_engine::save_source(&out, format, Some("harry"), &wanted).unwrap();
        let back = &sources(&out, format).unwrap()[0].fields;
        assert!(
            !back.contains_key("publisher") && !back.contains_key("journal"),
            "{out}"
        );
    }
}

#[test]
fn records_are_added_removed_and_brought_in() {
    let new = fields(&[
        ("type", "article"),
        ("title", "A: \"study\""),
        ("author", "Rao, Asha"),
        ("year", "2024"),
        ("journal", "Review"),
        ("volume", "7"),
    ]);
    for format in [Format::Yaml, Format::Bib] {
        let (one, key) = typesmith_engine::save_source("", format, None, &new).unwrap();
        assert_eq!(key, "rao2024");
        let (two, key) = typesmith_engine::save_source(&one, format, None, &new).unwrap();
        assert_eq!(key, "rao2024a");
        let found = sources(&two, format).unwrap();
        assert_eq!(found.len(), 2, "{two}");
        assert_eq!(found[0].fields["journal"], "Review", "{two}");
        assert_eq!(found[0].fields["title"], "A: \"study\"", "{two}");
        let less = typesmith_engine::remove_source(&two, format, "rao2024").unwrap();
        assert_eq!(sources(&less, format).unwrap().len(), 1);
        let (merged, added) = typesmith_engine::merge_sources(&less, format, &two, format).unwrap();
        assert_eq!(added, 1, "{merged}");
    }
    let (merged, added) = typesmith_engine::merge_sources(
        YAML,
        Format::Yaml,
        &BIB.replace("harry", "other"),
        Format::Bib,
    )
    .unwrap();
    assert_eq!(added, 1);
    assert_eq!(sources(&merged, Format::Yaml).unwrap().len(), 2, "{merged}");
    assert!(typesmith_engine::merge_sources(BIB, Format::Bib, YAML, Format::Yaml).is_err());
}

#[test]
fn a_first_citation_brings_the_list_and_every_style_lays_out() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("a.sources.yml"), YAML).unwrap();
    let mut renderer = Renderer::new();
    renderer.set_root(Some(folder.path().to_owned()));
    let mut document = Document::new("Seen here.\n".into());
    let cite = |at, supplement: Option<&str>, prose| CiteOp::Cite {
        at,
        key: "harry".into(),
        supplement: supplement.map(str::to_owned),
        prose,
        file: "a.sources.yml".into(),
    };
    document.cite(&cite(4, Some("p. 4"), false), 0).unwrap();
    let end = document.cite(&cite(0, None, true), 0).unwrap();
    assert_eq!(document.text().matches("#bibliography(").count(), 1);
    assert_eq!(citations(document.text()).cites.len(), 2);
    for style in typesmith_engine::STYLES {
        let style = CiteOp::Style {
            style: style.into(),
        };
        document.cite(&style, 0).unwrap();
        let (pages, problems) = renderer.render(document.text());
        assert!(pages.is_some(), "{problems:?}\n{}", document.text());
    }
    assert!(references(document.text()).links.is_empty());
    assert!(
        code_items(document.text()).is_empty(),
        "{:#?}",
        code_items(document.text())
    );
    document.apply(&Edit::Backspace { at: end }).unwrap();
    assert_eq!(citations(document.text()).cites.len(), 1);
    assert!(
        document
            .cite(&cite(0, Some("] #panic["), false), 0)
            .is_err()
    );

    // The list goes with the last citation, in one undo step.
    let before = document.text().to_owned();
    let at = citations(&before).cites[0].from;
    document.cite(&CiteOp::Remove { at }, 0).unwrap();
    assert_eq!(document.text(), "Seen here.\n");
    document.undo();
    assert_eq!(document.text(), before);
}
