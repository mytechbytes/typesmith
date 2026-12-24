use typesmith_engine::{
    Code, CodeKind, CodeOp, DataOp, Document, Edit, GST_INVOICE_DATA, Page, Renderer, code_files,
    codes, gst_invoice,
};

const DATA: &str = r#"{"id": "INV-2026-001", "total": 123456.5, "one": 1, "crore": 123456789,
 "items": [{"p": 100.05, "r": 18}, {"p": 100.05, "r": 18}, {"p": 10, "r": 5}]}"#;

fn render(text: &str) -> (Vec<Page>, String) {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("a.data.json"), DATA).unwrap();
    let mut renderer = Renderer::new();
    renderer.set_root(Some(folder.path().to_owned()));
    let (pages, problems) = renderer.render(text);
    let pages = pages.unwrap_or_else(|| panic!("{problems:?}\n{text}"));
    let printed = renderer.printed(text).join("|");
    (pages, printed)
}

fn insert(document: &mut Document, at: usize, kind: CodeKind, value: &str) -> usize {
    let code = Code {
        kind,
        value: value.into(),
        width: 3.0,
        height: if kind == CodeKind::Qr { 3.0 } else { 1.5 },
    };
    document
        .code(&CodeOp::Insert {
            from: at,
            to: at,
            code,
            file: "a.data.json".into(),
        })
        .unwrap()
        .1
}

#[test]
fn a_code_is_drawn_from_data_and_handled_as_one_thing() {
    let mut document = Document::new("Scan\n\nEnd\n".into());
    insert(&mut document, 6, CodeKind::Qr, "\"upi://pay?am=\" + total");
    let found = codes(document.text()).remove(0);
    assert_eq!(found.uses, ["total"]);
    let (pages, _) = render(document.text());
    let placed = &pages[0].codes[0];
    assert_eq!((placed.from, placed.to), (found.from, found.to));
    assert!((placed.width - 85.04).abs() < 0.1);
    // At the left margin, between the two lines, its top where it starts.
    let text_left = pages[0].glyphs[0].x;
    assert!((placed.x - text_left).abs() < 1.0, "{placed:?}");
    let end = document.text().find("End").unwrap();
    let below = pages[0].glyphs.iter().find(|g| g.start == end).unwrap();
    assert!(placed.y > pages[0].glyphs[0].y && below.y >= placed.y + placed.height - 1.0);

    document
        .code(&CodeOp::Change {
            at: found.from,
            code: Code {
                kind: CodeKind::Code128,
                value: "id".into(),
                width: 6.0,
                height: 1.5,
            },
        })
        .unwrap();
    render(document.text());
    let found = codes(document.text()).remove(0);
    document.apply(&Edit::Backspace { at: found.to }).unwrap();
    assert!(codes(document.text()).is_empty(), "{}", document.text());
    assert!(!document.text().contains("#dc-code(metadata"));
}

#[test]
fn a_code_with_nothing_to_hold_still_lays_out() {
    let mut document = Document::new("a\n".into());
    insert(&mut document, 1, CodeKind::Qr, "nothing");
    let at = document.text().len();
    insert(&mut document, at, CodeKind::Code128, "\"हिन्दी\"");
    assert_eq!(render(document.text()).0[0].codes.len(), 2);
}

#[test]
fn the_package_files_are_complete() {
    let names: Vec<_> = code_files().iter().map(|f| f.0).collect();
    assert!(names.contains(&"lib.typ") && names.contains(&"LICENSE-BSD-3-CLAUSE"));
}

fn shown(formula: &str) -> String {
    let mut document = Document::new(String::new());
    document
        .data_field(&DataOp::Insert {
            from: 0,
            to: 0,
            path: formula.into(),
            file: "a.data.json".into(),
        })
        .unwrap();
    render(document.text()).1.replace('|', "")
}

#[test]
fn amounts_in_words_and_tax_per_rate() {
    assert_eq!(
        shown("words(total)"),
        "One Lakh Twenty Three Thousand Four Hundred Fifty Six Rupees and Fifty Paise Only"
    );
    assert_eq!(
        shown("words(crore)"),
        "Twelve Crore Thirty Four Lakh Fifty Six Thousand Seven Hundred Eighty Nine Rupees Only"
    );
    assert_eq!(shown("words(one - 1)"), "Zero Rupees Only");
    // 18% of 200.10 is 36.018, halved 18.009; 5% of 10, halved 0.25.
    assert_eq!(shown("number(tax(items, item.p, item.r, 2))"), "18.26");
    assert_eq!(shown("number(tax(items, item.p, item.r, 1))"), "36.52");
}

/// Indian grouping of an amount in paise.
fn rupees(paise: i64) -> String {
    let digits = (paise.abs() / 100).to_string();
    let cut = digits.len().saturating_sub(3);
    let mut out = digits[cut..].to_owned();
    let mut rest = &digits[..cut];
    while !rest.is_empty() {
        let cut = rest.len().saturating_sub(2);
        out = format!("{},{out}", &rest[cut..]);
        rest = &rest[..cut];
    }
    let sign = if paise < 0 { "-" } else { "" };
    format!("{sign}₹{out}.{:02}", paise.abs() % 100)
}

/// Halves go up.
fn part(value: i64, by: i64, of: i64) -> i64 {
    (2 * value * by + of) / (2 * of)
}

/// The invoice's text for the data, and its printed lines.
fn invoice(data: &str) -> String {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("invoice.data.json"), data).unwrap();
    let text = gst_invoice("invoice.data.json").unwrap();
    let mut renderer = Renderer::new();
    renderer.set_root(Some(folder.path().to_owned()));
    let (pages, problems) = renderer.render(&text);
    let pages = pages.unwrap_or_else(|| panic!("{problems:?}\n{text}"));
    assert_eq!(
        pages[0].codes.len() + pages.last().unwrap().codes.len(),
        2,
        "one page"
    );
    // The bold rupee sign comes from another font, and so prints apart.
    renderer.printed(&text).join("|").replace("₹|", "₹")
}

#[test]
fn the_gst_invoice_agrees_with_totals_worked_out_on_their_own() {
    // In paise, with each item's rate of tax.
    let items: [(i64, i64, i64); 5] = [
        (2, 4_525_050, 18),
        (3, 899_999, 18),
        (4, 333_333, 12),
        (10, 12_525, 5),
        (5, 79_995, 18),
    ];
    let taxable: i64 = items.iter().map(|i| i.0 * i.1).sum();
    let at = |rate: i64| -> i64 {
        items
            .iter()
            .filter(|i| i.2 == rate)
            .map(|i| i.0 * i.1)
            .sum()
    };
    let half: i64 = [5, 12, 18].iter().map(|r| part(at(*r), *r, 200)).sum();
    let exact = taxable + 2 * half;
    let total = part(exact, 1, 100) * 100;

    let printed = invoice(GST_INVOICE_DATA);
    for amount in [taxable, half, total - exact, total, at(12), at(5)] {
        assert!(
            printed.contains(&rupees(amount)),
            "{}\n{printed}",
            rupees(amount)
        );
    }
    assert!(
        printed.contains("CGST") && !printed.contains("IGST"),
        "{printed}"
    );
    assert!(printed.contains("Rupees Only"), "{printed}");

    // A buyer in another state pays IGST.
    let other = GST_INVOICE_DATA.replacen(
        "\"state\": \"Maharashtra\"\n  },\n  \"invoice\"",
        "\"state\": \"Goa\"\n  },\n  \"invoice\"",
        1,
    );
    assert_ne!(other, GST_INVOICE_DATA);
    let whole: i64 = [5, 12, 18].iter().map(|r| part(at(*r), *r, 100)).sum();
    let total = part(taxable + whole, 1, 100) * 100;
    let printed = invoice(&other);
    assert!(
        printed.contains("IGST") && !printed.contains("CGST"),
        "{printed}"
    );
    for amount in [whole, total] {
        assert!(
            printed.contains(&rupees(amount)),
            "{}\n{printed}",
            rupees(amount)
        );
    }
}
