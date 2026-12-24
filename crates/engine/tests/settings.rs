use std::path::Path;

use typesmith_engine::{Document, Packages, Renderer, Setting, SettingKind, template_settings};

const LIB: &str = "#import \"src/main.typ\": shown as letter\n";
const MAIN: &str = r#"#let shown(
  /// The subject line.
  /// -> str | content
  subject: none,
  /// Who sends it.
  /// -> dictionary
  sender: (:),
  /// -> datetime
  date: datetime.today(),
  copies: 1,
  draft: false,
  theme: blue,
  body,
) = {
  [#subject #sender.at("name", default: "") #body]
}
"#;

fn installed(base: &Path) -> Packages {
    let folder = base.join("preview/letter/1.0.0");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    let manifest = "[package]\nname = \"letter\"\nversion = \"1.0.0\"\nentrypoint = \"lib.typ\"\n";
    std::fs::write(folder.join("typst.toml"), manifest).unwrap();
    std::fs::write(folder.join("lib.typ"), LIB).unwrap();
    std::fs::write(folder.join("src/main.typ"), MAIN).unwrap();
    Packages::new(None, Some(base.to_owned()))
}

fn setting<'a>(all: &'a [Setting], key: &str) -> &'a Setting {
    all.iter().find(|s| s.key == key).unwrap()
}

fn set(document: &mut Document, packages: &Packages, path: &[&str], value: Option<&str>) {
    let path: Vec<String> = path.iter().map(|p| p.to_string()).collect();
    document
        .set_setting(&path, value, 0, packages)
        .unwrap_or_else(|e| panic!("{path:?} {e:?}\n{}", document.text()));
}

fn renders(text: &str, packages: &Packages) {
    let mut renderer = Renderer::new();
    renderer.set_packages(packages.clone());
    let (pages, problems) = renderer.render(text);
    assert!(pages.is_some(), "{problems:?}\n{text}");
}

#[test]
fn settings_are_read_from_the_template_and_written_into_the_call() {
    let cache = tempfile::tempdir().unwrap();
    let packages = installed(cache.path());
    let text = r#"#import "@preview/letter:1.0.0": *
#show: letter.with(
  subject: [Old words], // kept
  sender: (name: "Jane", contact: (phone: "1"), tags: ("a",)),
)

Body
"#;
    let found = template_settings(text, &packages).unwrap();
    assert_eq!(found.name, "letter");
    let all = &found.settings;
    let kinds: Vec<_> = all.iter().map(|s| (s.key.as_str(), s.kind)).collect();
    use SettingKind::*;
    assert_eq!(
        kinds,
        [
            ("subject", Text),
            ("sender", Group),
            ("date", Date),
            ("copies", Number),
            ("draft", Bool),
            ("theme", Code)
        ]
    );
    assert_eq!(setting(all, "subject").value.as_deref(), Some("Old words"));
    assert_eq!(setting(all, "subject").help, "The subject line.");
    let sender = &setting(all, "sender").entries;
    assert_eq!(setting(sender, "name").value.as_deref(), Some("Jane"));
    assert_eq!(setting(sender, "contact").entries[0].key, "phone");

    let mut document = Document::new(text.into());
    set(&mut document, &packages, &["subject"], Some("New words"));
    set(
        &mut document,
        &packages,
        &["sender", "name"],
        Some("A \"B\""),
    );
    set(
        &mut document,
        &packages,
        &["sender", "contact", "phone"],
        Some("22"),
    );
    set(&mut document, &packages, &["date"], Some("2026-12-24"));
    set(&mut document, &packages, &["copies"], Some("3"));
    set(&mut document, &packages, &["draft"], Some("true"));
    let after = document.text();
    assert!(after.contains("subject: [New words], // kept"), "{after}");
    assert!(
        after.contains(r#"name: "A \"B\"", contact: (phone: "22")"#),
        "{after}"
    );
    assert!(
        after.contains("datetime(year: 2026, month: 12, day: 24)"),
        "{after}"
    );
    renders(after, &packages);
    let read = template_settings(after, &packages).unwrap().settings;
    assert_eq!(setting(&read, "date").value.as_deref(), Some("2026-12-24"));

    set(&mut document, &packages, &["copies"], None);
    set(&mut document, &packages, &["draft"], None);
    set(&mut document, &packages, &["subject"], None);
    let after = document.text();
    assert!(
        !after.contains("copies") && !after.contains("draft") && !after.contains("New words"),
        "{after}"
    );
    renders(after, &packages);
    let refused = document.set_setting(&["copies".into()], Some("many"), 0, &packages);
    assert!(refused.is_err());
}

#[test]
fn a_setting_is_added_to_every_shape_of_call() {
    let cache = tempfile::tempdir().unwrap();
    let packages = installed(cache.path());
    for call in [
        "#show: letter.with()",
        "#show: letter.with(copies: 2)",
        "#show: letter.with(copies: 2,)",
        "#show: letter.with(\n  copies: 2\n)",
        "#show: letter.with(\n  copies: 2, // two\n)",
        "#show: it => letter(it)",
        "#show: it => letter(copies: 2, it)",
        "#show: it => letter(\n  copies: 2,\n  it\n)",
    ] {
        let text = format!("#import \"@preview/letter:1.0.0\": letter\n{call}\n\nBody\n");
        let mut document = Document::new(text);
        set(&mut document, &packages, &["subject"], Some("Hello"));
        renders(document.text(), &packages);
        let read = template_settings(document.text(), &packages)
            .unwrap()
            .settings;
        assert_eq!(
            setting(&read, "subject").value.as_deref(),
            Some("Hello"),
            "{}",
            document.text()
        );
    }
    assert!(template_settings("#show: strong\n", &packages).is_none());
}

/// Needs both templates' packages in the usual cache.
#[test]
#[ignore]
fn the_two_templates_offer_their_settings() {
    let packages = Packages::default();
    for (name, function) in [
        ("invoice-pro:0.6.0", "invoice.typ"),
        ("basic-report:0.5.0", "main.typ"),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let destination = folder.path().join("new");
        let document = packages
            .create(&format!("@preview/{name}"), &destination)
            .unwrap();
        let text = std::fs::read_to_string(&document).unwrap();
        let found = template_settings(&text, &packages).unwrap_or_else(|| panic!("{function}"));
        for s in &found.settings {
            println!("{} {:?} {:?} {}", s.key, s.kind, s.value, s.entries.len());
        }
        let mut changed = Document::new(text);
        let (path, value): (&[&str], &str) = if name.starts_with("invoice") {
            (&["sender", "name"], "Sample Traders")
        } else {
            (&["doc-title"], "Sample report")
        };
        set(&mut changed, &packages, path, Some(value));
        set(
            &mut changed,
            &packages,
            &[if name.starts_with("invoice") {
                "order-nr"
            } else {
                "heading-font"
            }],
            Some("PO-1"),
        );
        let mut renderer = Renderer::new();
        renderer.set_root(Some(destination));
        let (pages, problems) = renderer.render(changed.text());
        assert!(pages.is_some(), "{problems:?}");
        assert!(renderer.printed(changed.text()).join(" ").contains(value));
    }
}
