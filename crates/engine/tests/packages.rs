use std::path::Path;

use typesmith_engine::{Packages, Renderer};

fn package(base: &Path, name: &str, lib: &str) {
    let folder = base.join(format!("preview/{name}/1.0.0"));
    std::fs::create_dir_all(&folder).unwrap();
    let manifest =
        format!("[package]\nname = \"{name}\"\nversion = \"1.0.0\"\nentrypoint = \"lib.typ\"\n");
    std::fs::write(folder.join("typst.toml"), manifest).unwrap();
    std::fs::write(folder.join("lib.typ"), lib).unwrap();
}

const DOCUMENT: &str = "#import \"@preview/outer:1.0.0\": hello\n#hello\n";

#[test]
fn what_is_missing_is_found_through_packages_and_local_files() {
    let cache = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let packages = Packages::new(None, Some(cache.path().to_owned()));
    assert_eq!(packages.missing(DOCUMENT, None), ["@preview/outer:1.0.0"]);
    assert!(
        packages
            .missing("// import \"@preview/no:1.0.0\"\n", None)
            .is_empty()
    );

    let lib = "#import \"part.typ\": hello\n";
    package(cache.path(), "outer", lib);
    let part = "#import \"@preview/inner:1.0.0\": word\n#let hello = [Hello #word]\n";
    std::fs::write(cache.path().join("preview/outer/1.0.0/part.typ"), part).unwrap();
    assert_eq!(packages.missing(DOCUMENT, None), ["@preview/inner:1.0.0"]);

    std::fs::write(folder.path().join("own.typ"), DOCUMENT).unwrap();
    let through = "#include \"own.typ\"\n#include \"../outside.typ\"\n";
    assert_eq!(
        packages.missing(through, Some(folder.path())),
        ["@preview/inner:1.0.0"]
    );
}

#[test]
fn an_installed_package_is_used_without_the_network() {
    let cache = tempfile::tempdir().unwrap();
    package(
        cache.path(),
        "outer",
        "#let hello = [Hello from a package, in #datetime.today().year()]\n",
    );
    let packages = Packages::new(None, Some(cache.path().to_owned()));
    let mut renderer = Renderer::new();
    renderer.set_packages(packages.clone());
    let (pages, problems) = renderer.render(DOCUMENT);
    assert!(pages.is_some(), "{problems:?}");
    assert!(
        renderer
            .printed(DOCUMENT)
            .join("")
            .contains("Hello from a package, in 20")
    );
    assert!(packages.fetch(DOCUMENT, None).unwrap().is_empty());

    let (pages, problems) = renderer.render("#import \"@preview/gone:1.0.0\": x\n");
    assert!(pages.is_none());
    assert!(problems[0].message.contains("gone"), "{problems:?}");
}

/// Uses the network: `cargo test -p typesmith-engine --test packages -- --ignored`.
#[test]
#[ignore]
fn the_two_templates_download_once_and_then_lay_out() {
    let cache = tempfile::tempdir().unwrap();
    let packages = Packages::new(None, Some(cache.path().to_owned()));
    for (name, file) in [
        ("invoice-pro:0.6.0", "invoice.typ"),
        ("basic-report:0.5.0", "main.typ"),
    ] {
        let import = format!("#import \"@preview/{name}\": *\n");
        let fetched = packages.fetch(&import, None).unwrap();
        println!("{name}: {fetched:?}");
        let template = cache
            .path()
            .join(format!("preview/{}/template", name.replace(':', "/")));
        let text = std::fs::read_to_string(template.join(file)).unwrap();
        let mut renderer = Renderer::new();
        renderer.set_packages(packages.clone());
        renderer.set_root(Some(template));
        let (pages, problems) = renderer.render(&text);
        assert!(pages.is_some(), "{problems:?}");
        assert!(packages.missing(&text, None).is_empty());
    }
}

#[test]
fn a_template_becomes_a_new_folder_named_after_the_document() {
    let cache = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    package(cache.path(), "starter", "#let title(t) = [= #t]\n");
    let base = cache.path().join("preview/starter/1.0.0");
    let mut manifest = std::fs::read_to_string(base.join("typst.toml")).unwrap();
    manifest.push_str("\n[template]\npath = \"template\"\nentrypoint = \"main.typ\"\n");
    std::fs::write(base.join("typst.toml"), manifest).unwrap();
    std::fs::create_dir_all(base.join("template/assets")).unwrap();
    let text = "#import \"@preview/starter:1.0.0\": title\n#title[Hi]\n";
    std::fs::write(base.join("template/main.typ"), text).unwrap();
    std::fs::write(base.join("template/assets/logo.svg"), "<svg/>").unwrap();

    let packages = Packages::new(None, Some(cache.path().to_owned()));
    let destination = folder.path().join("March report");
    let document = packages
        .create("@preview/starter:1.0.0", &destination)
        .unwrap();
    assert_eq!(document, destination.join("March report.typ"));
    assert!(destination.join("assets/logo.svg").is_file());
    assert!(!destination.join("main.typ").exists());
    // Nothing already there is touched.
    assert!(
        packages
            .create("@preview/starter:1.0.0", &destination)
            .is_err()
    );
    package(cache.path(), "library", "");
    let other = folder.path().join("other");
    assert!(packages.create("@preview/library:1.0.0", &other).is_err());
    assert!(!other.exists());
}

/// Uses the network, as above.
#[test]
#[ignore]
fn the_two_templates_make_documents_that_lay_out() {
    let cache = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let packages = Packages::new(None, Some(cache.path().to_owned()));
    for name in ["invoice-pro:0.6.0", "basic-report:0.5.0"] {
        let destination = folder.path().join(name.split(':').next().unwrap());
        let document = packages
            .create(&format!("@preview/{name}"), &destination)
            .unwrap();
        let text = std::fs::read_to_string(&document).unwrap();
        let mut renderer = Renderer::new();
        renderer.set_packages(packages.clone());
        renderer.set_root(Some(destination));
        let (pages, problems) = renderer.render(&text);
        assert!(pages.is_some(), "{problems:?}");
    }
    let listed = typesmith_engine::templates().unwrap();
    println!("{} templates", listed.len());
    assert!(listed.iter().any(|t| t.name == "invoice-pro"));
}
