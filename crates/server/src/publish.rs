//! Publishing over HTTP: a template arrives as a ZIP of its folder, such as a
//! report file that Studio saved.

use std::path::Path;

pub use typesmith_engine::unpack;
use typesmith_engine::{CONNECTIONS, data_setup};

use crate::render::ENTRY;

/// What a report file carries for the computer it is designed on. A server
/// takes neither: its connections are its own, and data comes with each request.
pub fn strip(folder: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(folder.join(ENTRY)).unwrap_or_default();
    let sample = data_setup(&text).map(|setup| setup.file);
    for name in [Some(CONNECTIONS.to_owned()), sample].into_iter().flatten() {
        // Only a plain file of the template: the document could name anything.
        let plain = Path::new(&name)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
        if !plain {
            continue;
        }
        match std::fs::remove_file(folder.join(&name)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Cannot remove {name}: {e}")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use typesmith_engine::zip;

    #[test]
    fn a_report_file_leaves_its_connections_and_sample_behind() {
        let folder = tempfile::tempdir().unwrap();
        let text = typesmith_engine::gst_invoice("bill.data.json").unwrap();
        for (name, content) in [
            (ENTRY, text.as_str()),
            (CONNECTIONS, "secret = \"x\""),
            ("bill.data.json", "{}"),
            ("logo.svg", "<svg/>"),
        ] {
            std::fs::write(folder.path().join(name), content).unwrap();
        }
        strip(folder.path()).unwrap();
        let left = |name: &str| folder.path().join(name).exists();
        assert!(left(ENTRY) && left("logo.svg"));
        assert!(!left(CONNECTIONS) && !left("bill.data.json"));
    }

    #[test]
    fn files_stay_inside_and_within_the_limit() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("in");
        let pack = |name: &str| zip(&[(name.to_owned(), vec![0; 100])]).unwrap();
        unpack(&pack("queries/a.sql"), &target, 100).unwrap();
        assert!(target.join("queries/a.sql").is_file());
        assert!(unpack(&pack("a"), &target, 99).is_err());
        for name in ["../out", "/etc/out", "a/../../out", "a\\..\\out"] {
            assert!(unpack(&pack(name), &target, 1000).is_err(), "{name}");
        }
        assert!(!folder.path().join("out").exists());
    }
}
