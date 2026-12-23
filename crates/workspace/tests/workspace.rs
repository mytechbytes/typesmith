use std::fs;

use typesmith_engine::Edit;
use typesmith_workspace::{Error, Workspace};

fn insert(workspace: &mut Workspace, id: u32, at: usize, text: &str) {
    let edit = Edit::Insert {
        at,
        text: text.into(),
    };
    workspace
        .tab_mut(id)
        .unwrap()
        .document
        .apply(&edit)
        .unwrap();
}

#[test]
fn untitled_documents_take_the_first_free_number() {
    let mut workspace = Workspace::new(None);
    let first = workspace.new_tab();
    let second = workspace.new_tab();
    assert_eq!(workspace.tab(second).unwrap().name(), "untitle-02.typ");
    workspace.close(first).unwrap();
    let third = workspace.new_tab();
    assert_eq!(workspace.tab(third).unwrap().name(), "untitle-01.typ");
}

#[test]
fn open_and_save_keeps_every_byte() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.typ");
    let original = "\u{feff}// note\r\nOne\r\n\r\nTwo\n";
    fs::write(&path, original).unwrap();
    let mut workspace = Workspace::new(None);
    let id = workspace.open(&path).unwrap();
    assert_eq!(workspace.open(&path).unwrap(), id);
    workspace.save(id, None, false).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), original);

    // A Source view edit on a later line leaves the earlier endings alone.
    let document = &mut workspace.tab_mut(id).unwrap().document;
    let lf = document
        .text()
        .replace("\r\n", "\n")
        .replace("Two", "Two!\nThree");
    document.set_normalized(&lf);
    workspace.save(id, None, false).unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "\u{feff}// note\r\nOne\r\n\r\nTwo!\r\nThree\n"
    );
}

#[test]
fn outside_changes_are_not_overwritten_silently() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.typ");
    fs::write(&path, "mine").unwrap();
    let mut workspace = Workspace::new(None);
    let id = workspace.open(&path).unwrap();
    insert(&mut workspace, id, 0, "x");
    fs::write(&path, "theirs").unwrap();
    assert!(matches!(
        workspace.save(id, None, false),
        Err(Error::ChangedOnDisk)
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), "theirs");
    workspace.save(id, None, true).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "xmine");
}

#[test]
fn save_as_refuses_a_file_open_in_another_tab() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.typ");
    fs::write(&path, "a").unwrap();
    let mut workspace = Workspace::new(None);
    workspace.open(&path).unwrap();
    let other = workspace.new_tab();
    assert!(matches!(
        workspace.save(other, Some(&path), false),
        Err(Error::OpenElsewhere)
    ));
}

#[test]
fn unsaved_work_survives_a_crash_until_it_is_saved_or_discarded() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path().join("data");
    let path = folder.path().join("a.typ");
    fs::write(&path, "saved").unwrap();

    let mut workspace = Workspace::new(Some(data.clone()));
    let file = workspace.open(&path).unwrap();
    let blank = workspace.new_tab();
    insert(&mut workspace, file, 0, "un");
    insert(&mut workspace, blank, 0, "draft");
    workspace.persist_recovery();
    drop(workspace);

    let mut restored = Workspace::new(Some(data.clone()));
    let texts: Vec<_> = restored
        .tabs()
        .iter()
        .map(|t| t.document.text().to_owned())
        .collect();
    assert_eq!(texts, ["unsaved", "draft"]);
    assert!(restored.tabs().iter().all(|t| t.document.is_dirty()));
    assert_eq!(restored.recent()[0], fs::canonicalize(&path).unwrap());

    let [first, second] = [restored.tabs()[0].id, restored.tabs()[1].id];
    restored.save(first, None, false).unwrap();
    restored.close(second).unwrap();
    assert!(Workspace::new(Some(data)).tabs().is_empty());
}
