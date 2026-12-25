//! Publishing over HTTP: a template arrives as a ZIP of its folder.

use std::io::{Cursor, Read};
use std::path::Path;

/// The most files one template may have.
const MAX_FILES: usize = 2000;

/// Writes the files of `packed` into `folder`, and nowhere else.
pub fn unpack(packed: &[u8], folder: &Path, max_bytes: usize) -> Result<(), String> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(packed)).map_err(|_| "The template is not a ZIP file.")?;
    if archive.len() > MAX_FILES {
        return Err("The template has too many files.".into());
    }
    let mut left = max_bytes as u64;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_owned();
        let inside = entry
            .enclosed_name()
            .filter(|_| !entry.is_symlink() && !name.contains('\\') && !name.starts_with('/'))
            .ok_or(format!("{name} is not a file inside the template."))?;
        let target = folder.join(inside);
        let parent = target.parent().unwrap_or(folder);
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot write {name}: {e}"))?;
        // Read with a limit: what an archive says about sizes is not trusted.
        let mut bytes = Vec::new();
        entry
            .by_ref()
            .take(left + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("Cannot read {name}: {e}"))?;
        left = left
            .checked_sub(bytes.len() as u64)
            .ok_or("The template is over the size limit.")?;
        std::fs::write(&target, bytes).map_err(|e| format!("Cannot write {name}: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use typesmith_engine::zip;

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
