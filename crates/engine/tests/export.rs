use typesmith_engine::{ExportFormat, ExportOptions, Renderer, page_numbers, zip};

const TEXT: &str =
    "#set page(width: 100pt, height: 100pt)\nOne\n#pagebreak()\nTwo\n#pagebreak()\nThree\n";

fn export(format: ExportFormat, pages: &str) -> Vec<typesmith_engine::Exported> {
    let asked = ExportOptions {
        format,
        pages: pages.into(),
        dpi: 144,
    };
    Renderer::new().export(TEXT, &asked).unwrap()
}

#[test]
fn page_choices_are_read_and_checked() {
    assert_eq!(page_numbers("", 3).unwrap(), [1, 2, 3]);
    assert_eq!(page_numbers("3, 1-2, 2", 3).unwrap(), [1, 2, 3]);
    assert!(page_numbers("4", 3).unwrap_err().contains("no page 4"));
    assert!(page_numbers("2-1", 3).is_err());
    assert!(page_numbers("x", 3).is_err());
    assert!(page_numbers(",", 3).is_err());
}

#[test]
fn archival_pdf_says_what_it_is() {
    let has = |bytes: &[u8], word: &str| bytes.windows(word.len()).any(|w| w == word.as_bytes());
    for (format, part) in [(ExportFormat::PdfA2b, "2"), (ExportFormat::PdfA3b, "3")] {
        let files = export(format, "");
        assert!(files[0].bytes.starts_with(b"%PDF"));
        assert!(has(
            &files[0].bytes,
            &format!("<pdfaid:part>{part}</pdfaid:part>")
        ));
    }
    assert!(!has(&export(ExportFormat::Pdf, "")[0].bytes, "pdfaid"));
    assert!(
        export(ExportFormat::Pdf, "2")[0].bytes.len()
            < export(ExportFormat::Pdf, "")[0].bytes.len()
    );
}

#[test]
fn pictures_are_one_to_a_page_at_the_asked_size() {
    let png = export(ExportFormat::Png, "2-3");
    assert_eq!(
        png.iter().map(|f| f.page).collect::<Vec<_>>(),
        [Some(2), Some(3)]
    );
    // 100pt at 144 dots per inch is 200 dots, held in the PNG header.
    assert_eq!(png[0].bytes[16..20], 200u32.to_be_bytes());
    assert!(
        export(ExportFormat::Jpeg, "1")[0]
            .bytes
            .starts_with(&[0xff, 0xd8, 0xff])
    );
    assert!(export(ExportFormat::Svg, "1")[0].bytes.starts_with(b"<svg"));
}

#[test]
fn files_go_into_a_zip() {
    let packed = zip(&[("a.svg".into(), b"<svg/>".to_vec())]).unwrap();
    assert!(packed.starts_with(b"PK"));
}
