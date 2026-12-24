use typesmith_engine::{
    Block, CellMove, ClipCell, Document, Edge, Edit, FormatOp, Line, Renderer, Run, TableClip,
    TableLook, TableOp, table_at, table_copy,
};

fn renders(text: &str) {
    let (pages, problems) = Renderer::new().render(text);
    assert!(pages.is_some(), "{text}: {problems:?}");
}

fn run(document: &mut Document, op: TableOp) -> (usize, usize) {
    let selected = document.table(&op).unwrap();
    renders(document.text());
    selected
}

fn type_at(document: &mut Document, at: usize, text: &str) -> usize {
    document
        .apply(&Edit::Insert {
            at,
            text: text.into(),
        })
        .unwrap()
}

fn table(rows: usize, columns: usize) -> (Document, usize) {
    let mut document = Document::new("Before\n\nAfter".into());
    let (at, _) = run(
        &mut document,
        TableOp::Insert {
            at: 6,
            rows,
            columns,
            header_rows: 1,
            footer_rows: 0,
            percent: 100,
            look: TableLook::ShadedHeader,
        },
    );
    (document, at)
}

#[test]
fn text_is_typed_in_cells_and_tab_moves_and_adds_rows() {
    let (mut document, mut at) = table(2, 2);
    for (number, word) in ["a", "b", "c", "d"].iter().enumerate() {
        type_at(&mut document, at, word);
        at += word.len();
        (_, at) = run(
            &mut document,
            TableOp::Move {
                at,
                to: CellMove::Next,
            },
        );
        let state = table_at(document.text(), at).unwrap();
        assert_eq!(state.row * 2 + state.column, number + 1);
    }
    assert_eq!(table_at(document.text(), at).unwrap().rows, 3);
    assert!(
        document
            .text()
            .contains("table.header(\n    [a], [b],\n  ),\n  [c], [d],\n  [], [],")
    );
}

#[test]
fn backspace_stops_at_the_start_of_a_cell() {
    let (mut document, at) = table(2, 2);
    let before = document.text().to_owned();
    let _ = document.apply(&Edit::Backspace { at });
    assert_eq!(document.text(), before);
}

#[test]
fn rows_and_columns_are_added_and_deleted() {
    let (mut document, at) = table(2, 2);
    type_at(&mut document, at, "Name");
    let (at, _) = run(&mut document, TableOp::InsertColumn { at, right: false });
    let (at, _) = run(&mut document, TableOp::InsertRow { at, below: true });
    let state = table_at(document.text(), at).unwrap();
    assert_eq!((state.rows, state.columns, state.header_rows), (3, 3, 2));
    let (at, _) = run(&mut document, TableOp::Header { at, on: false });
    let (at, _) = run(&mut document, TableOp::Footer { at, on: true });
    let state = table_at(document.text(), at).unwrap();
    assert_eq!((state.header_rows, state.footer_rows), (1, 2));
    let (at, _) = run(&mut document, TableOp::Repeat { at, on: false });
    assert!(!table_at(document.text(), at).unwrap().repeat_header);
    let (at, _) = run(&mut document, TableOp::DeleteColumn { at });
    let (at, _) = run(&mut document, TableOp::DeleteRow { at });
    assert_eq!(table_at(document.text(), at).unwrap().rows, 2);
    assert!(document.text().contains("[Name]"));
    run(&mut document, TableOp::Delete { at });
    assert_eq!(document.text(), "Before\n\nAfter");
}

#[test]
fn a_simple_handwritten_table_keeps_its_settings_and_others_are_left_alone() {
    let text = "#table(columns: 2, align: left, [a], [*b*], [c])";
    let at = text.find("[a]").unwrap() + 1;
    let mut document = Document::new(text.into());
    run(&mut document, TableOp::InsertRow { at, below: true });
    assert_eq!(
        document.text(),
        "#table(\n  columns: 2,\n  align: left,\n  [a], [*b*],\n  [], [],\n  [c], [],\n)"
    );
    for other in [
        "#table(columns: 2, \"a\", [b])",
        "#table(columns: 2, ..rows)",
        "#table(columns: 2, // note\n [a], [b])",
        "#table(columns: 2, table.cell(x: 1)[a])",
    ] {
        let at = other.find('[').map_or(0, |i| i + 1);
        assert!(table_at(other, at).is_none(), "{other}");
    }
}

#[test]
fn every_cell_is_placed_and_empty_ones_can_be_clicked() {
    let (document, _) = table(3, 2);
    let (pages, problems) = Renderer::new().render(document.text());
    let page = &pages.unwrap_or_else(|| panic!("{problems:?}"))[0];
    assert_eq!(page.cells.len(), 6);
    for cell in &page.cells {
        assert!(cell.width > 100.0 && cell.height > 10.0, "{cell:?}");
        assert!(page.glyphs.iter().any(|g| g.start == cell.from));
    }
}

fn cell(document: &Document, row: usize, column: usize) -> usize {
    let (pages, _) = Renderer::new().render(document.text());
    let cells = &pages.unwrap()[0].cells;
    cells
        .iter()
        .find(|c| c.row == row && c.column == column)
        .unwrap_or_else(|| panic!("no cell {row},{column}\n{}", document.text()))
        .from
}

#[test]
fn cells_merge_split_and_survive_row_and_column_changes() {
    let (mut document, at) = table(4, 3);
    type_at(&mut document, at, "Head");
    let at = cell(&document, 1, 0);
    type_at(&mut document, at, "one");
    let at = cell(&document, 2, 1);
    type_at(&mut document, at, "two");
    let (from, to) = (cell(&document, 1, 0), cell(&document, 2, 1));
    let (at, _) = run(&mut document, TableOp::Merge { at: from, to });
    assert!(
        document
            .text()
            .contains("table.cell(colspan: 2, rowspan: 2)[one\n\ntwo], [],")
    );
    assert!(table_at(document.text(), at).unwrap().merged);

    // The merged cell grows and shrinks with what passes through it.
    let right = cell(&document, 1, 2);
    run(
        &mut document,
        TableOp::InsertRow {
            at: right,
            below: true,
        },
    );
    assert!(document.text().contains("rowspan: 3"));
    let at = cell(&document, 1, 0);
    run(&mut document, TableOp::DeleteColumn { at });
    assert!(document.text().contains("table.cell(rowspan: 3)[one"));
    let at = cell(&document, 1, 0);
    run(&mut document, TableOp::Split { at });
    assert!(!document.text().contains("table.cell"));
    assert_eq!(
        table_at(document.text(), cell(&document, 1, 0))
            .unwrap()
            .rows,
        5
    );

    // A merge cannot run from the header into the body.
    let (from, to) = (cell(&document, 0, 0), cell(&document, 1, 0));
    assert!(document.table(&TableOp::Merge { at: from, to }).is_err());
}

#[test]
fn columns_rows_and_the_whole_table_are_sized() {
    let (mut document, at) = table(3, 2);
    let (at, _) = run(
        &mut document,
        TableOp::Size {
            at,
            to: at,
            width: Some("3cm".into()),
            height: Some("30pt".into()),
        },
    );
    assert!(
        document
            .text()
            .contains("columns: (3cm, 1fr),\n  rows: (30pt, auto, auto),")
    );
    let (at, _) = run(
        &mut document,
        TableOp::Columns {
            at,
            widths: vec![300.0, 100.0],
        },
    );
    assert!(document.text().contains("columns: (1.5fr, 0.5fr),"));
    let (at, _) = run(&mut document, TableOp::AutoFit { at });
    assert!(document.text().contains("columns: 2,"));
    assert!(!document.text().contains("rows:"));
    let (at, _) = run(&mut document, TableOp::Width { at, percent: 60 });
    assert_eq!(table_at(document.text(), at).unwrap().percent, 60);
    let (at, _) = run(&mut document, TableOp::Width { at, percent: 100 });
    assert!(!document.text().contains("#block"));
    let (at, _) = run(&mut document, TableOp::Width { at, percent: 40 });
    run(&mut document, TableOp::Delete { at });
    assert_eq!(document.text(), "Before\n\nAfter");
}

#[test]
fn edits_cannot_break_a_table_apart() {
    let (mut document, at) = table(2, 2);
    type_at(&mut document, at, "Head");
    let (a, b) = (cell(&document, 0, 0), cell(&document, 1, 1));
    let before = document.text().to_owned();
    for edit in [
        Edit::Replace {
            from: a,
            to: b,
            text: String::new(),
        },
        Edit::Replace {
            from: 0,
            to: a,
            text: "x".into(),
        },
        Edit::Delete { at: b },
        Edit::Backspace { at: b },
        Edit::PageBreak { at: a },
    ] {
        let _ = document.apply(&edit);
        assert_eq!(document.text(), before, "{edit:?}");
    }
    assert!(
        document
            .table(&TableOp::Insert {
                at: a,
                rows: 1,
                columns: 1,
                header_rows: 0,
                footer_rows: 0,
                percent: 100,
                look: TableLook::Grid,
            })
            .is_err()
    );
}

#[test]
fn a_narrow_table_is_typed_in_like_any_other() {
    let (mut document, at) = table(2, 2);
    let (at, _) = run(&mut document, TableOp::Width { at, percent: 50 });
    let at = type_at(&mut document, at, "x");
    renders(document.text());
    let (from, _) = run(
        &mut document,
        TableOp::Move {
            at,
            to: CellMove::Next,
        },
    );
    type_at(&mut document, from, "y");
    document.apply(&Edit::Paragraph { at: from + 1 }).unwrap();
    renders(document.text());
    assert!(document.text().contains("[x], [y"), "{}", document.text());
    assert!(typesmith_engine::component_at(document.text(), from).is_none());
}

#[test]
fn a_long_table_repeats_its_header_on_the_next_page() {
    let (document, _) = table(60, 2);
    let (pages, problems) = Renderer::new().render(document.text());
    let pages = pages.unwrap_or_else(|| panic!("{problems:?}"));
    assert_eq!(pages.len(), 2);
    let heads: Vec<usize> = pages
        .iter()
        .map(|p| p.cells.iter().filter(|c| c.row == 0).count())
        .collect();
    assert_eq!(heads, [2, 2]);
    for page in &pages {
        for c in &page.cells {
            // Typst may split a row at the foot of a page, leaving a short piece.
            assert!(c.height > 5.0 && c.height < 40.0, "{c:?}");
            assert!(c.width > 220.0 && c.width < 235.0, "{c:?}");
        }
    }
}

#[test]
fn a_merged_cell_is_as_large_as_what_it_covers() {
    let (mut document, _) = table(3, 3);
    let (from, to) = (cell(&document, 1, 0), cell(&document, 2, 1));
    run(&mut document, TableOp::Merge { at: from, to });
    let (pages, _) = Renderer::new().render(document.text());
    let cells = &pages.unwrap()[0].cells;
    let size = |row, column| {
        let c = cells
            .iter()
            .find(|c| c.row == row && c.column == column)
            .unwrap();
        (c.width.round(), c.height.round())
    };
    let one = size(0, 0);
    let merged = size(1, 0);
    assert_eq!(merged.0, (2.0 * one.0).round());
    assert!(merged.1 > 1.9 * size(1, 2).1, "{merged:?}");
}

#[test]
fn cells_are_measured_without_borders_too() {
    let mut text = "#table(\n  columns: (1fr, 1fr),\n  inset: 7pt,\n  stroke: none,\n".to_owned();
    text.push_str(&"  [], [],\n".repeat(60));
    text.push(')');
    let (pages, problems) = Renderer::new().render(&text);
    for page in &pages.unwrap_or_else(|| panic!("{problems:?}")) {
        for c in &page.cells {
            assert!(c.width < 235.0 && c.height < 40.0, "{c:?}");
        }
    }
}

#[test]
fn cells_are_filled_aligned_and_padded_and_new_ones_copy_them() {
    let (mut document, at) = table(3, 2);
    let (anchor, cursor) = run(
        &mut document,
        TableOp::Style {
            at,
            to: at,
            fill: Some("#ff0000".into()),
            align: Some("center".into()),
            vertical: Some("bottom".into()),
            padding: Some("4pt".into()),
        },
    );
    assert_eq!(anchor, cursor);
    let state = table_at(document.text(), cursor).unwrap();
    assert_eq!((state.row, state.column), (0, 0));
    assert_eq!(state.fill.as_deref(), Some("#ff0000"));
    assert_eq!(state.align.as_deref(), Some("center"));
    assert_eq!(state.vertical.as_deref(), Some("bottom"));
    assert_eq!(state.padding.as_deref(), Some("4pt"));
    run(
        &mut document,
        TableOp::InsertColumn {
            at: cursor,
            right: true,
        },
    );
    assert_eq!(document.text().matches("fill: rgb(\"#ff0000\")").count(), 2);
}

fn line(width: f64) -> Option<Line> {
    Some(Line {
        width,
        color: "#000000".into(),
        style: "solid".into(),
    })
}

#[test]
fn borders_are_set_on_both_sides_of_a_line() {
    let (mut document, at) = table(2, 2);
    run(
        &mut document,
        TableOp::Borders {
            at,
            to: at,
            edges: [(Edge::Right, None), (Edge::Bottom, line(2.0))].into(),
        },
    );
    let text = document.text();
    assert!(
        text.contains("stroke: (right: none, bottom: 2pt + rgb(\"#000000\"))"),
        "{text}"
    );
    assert!(text.contains("stroke: (left: none)"), "{text}");
    assert!(
        text.contains("stroke: (top: 2pt + rgb(\"#000000\"))"),
        "{text}"
    );
}

#[test]
fn alternate_body_rows_stay_shaded_as_rows_are_added() {
    let (mut document, at) = table(3, 2);
    let (_, at) = run(
        &mut document,
        TableOp::Band {
            at,
            color: Some("#f5f5f5".into()),
        },
    );
    assert!(
        document
            .text()
            .contains("y >= 1 and y < 3 and calc.odd(y - 1)")
    );
    let (_, at) = run(&mut document, TableOp::InsertRow { at, below: true });
    assert!(
        document.text().contains("y >= 2 and y < 4"),
        "{}",
        document.text()
    );
    let state = table_at(document.text(), at).unwrap();
    assert_eq!(state.band.as_deref(), Some("#f5f5f5"));
    run(&mut document, TableOp::Band { at, color: None });
    assert!(
        document
            .text()
            .contains("fill: (_, y) => if y == 0 { rgb(\"#eeeeee\") }")
    );
}

#[test]
fn text_of_several_cells_is_formatted_as_one_step() {
    let (mut document, mut at) = table(2, 2);
    let first = at;
    for word in ["a", "b"] {
        type_at(&mut document, at, word);
        at += 1;
        (_, at) = run(
            &mut document,
            TableOp::Move {
                at,
                to: CellMove::Next,
            },
        );
    }
    let before = document.text().to_owned();
    let second = before.find("[b]").unwrap() + 1;
    let bold = TableOp::Format {
        at: second,
        to: first,
        format: FormatOp::Toggle {
            style: "bold".into(),
        },
    };
    run(&mut document, bold);
    assert!(
        document.text().contains("[*a*], [*b*]"),
        "{}",
        document.text()
    );
    document.undo();
    assert_eq!(document.text(), before);
}

#[test]
fn cells_are_copied_with_their_looks_and_pasted_growing_the_table() {
    let (mut document, at) = table(2, 2);
    type_at(&mut document, at, "Head");
    let at = at + 4;
    let clip = table_copy(document.text(), at, at).unwrap();
    assert_eq!((clip.rows, clip.columns), (1, 1));
    assert_eq!(clip.cells[0].blocks[0].runs[0].text, "Head");
    assert_eq!(clip.cells[0].fill.as_deref(), Some("#eeeeee"));

    let whole = table_copy(
        document.text(),
        at,
        document.text().rfind("[]").unwrap() + 1,
    )
    .unwrap();
    let last = document.text().rfind("[]").unwrap() + 1;
    let (from, to) = run(
        &mut document,
        TableOp::Paste {
            at: last,
            to: last,
            clip: whole,
        },
    );
    assert_ne!(from, to);
    let state = table_at(document.text(), to).unwrap();
    assert_eq!((state.rows, state.columns), (3, 3));
    assert_eq!(document.text().matches("[Head]").count(), 2);
}

#[test]
fn a_block_of_cells_pasted_into_text_makes_a_table() {
    let cell = |row, column, text: &str| ClipCell {
        row,
        column,
        rows: 1,
        columns: 1,
        blocks: vec![Block {
            runs: vec![Run {
                text: text.into(),
                bold: row == 0,
                ..Run::default()
            }],
            ..Block::default()
        }],
        fill: (row == 0).then(|| "#ff0000".into()),
        ..ClipCell::default()
    };
    let clip = TableClip {
        rows: 2,
        columns: 2,
        widths: vec![1.0, 3.0],
        cells: vec![
            cell(0, 0, "a"),
            cell(0, 1, "#b"),
            cell(1, 0, "c"),
            cell(1, 1, "d"),
        ],
    };
    let mut document = Document::new("Text\n".into());
    run(&mut document, TableOp::Paste { at: 4, to: 4, clip });
    let text = document.text();
    assert!(text.contains("columns: (0.5fr, 1.5fr)"), "{text}");
    assert!(
        text.contains("table.cell(fill: rgb(\"#ff0000\"))[*a*]"),
        "{text}"
    );
    assert!(text.contains("[*\\#b*]"), "{text}");
    assert!(text.contains("[c], [d],"), "{text}");
}
