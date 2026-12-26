//! Joining PDFs into one. Pages keep what they show and their links; the
//! outlines and accessibility tags of the separate files are not carried over.

use std::collections::HashSet;

use lopdf::{Dictionary, Document, Object, ObjectId, dictionary};

/// What a page may take from the tree above it.
const INHERITED: [&[u8]; 4] = [b"MediaBox", b"CropBox", b"Resources", b"Rotate"];

fn failed(error: impl std::fmt::Display) -> String {
    format!("A PDF could not be joined: {error}")
}

fn inherited(doc: &Document, page: ObjectId, key: &[u8]) -> Option<Object> {
    let mut at = page;
    // A tree deeper than this is not a tree.
    for _ in 0..64 {
        let node = doc.get_dictionary(at).ok()?;
        if let Ok(value) = node.get(key) {
            return Some(value.clone());
        }
        at = node.get(b"Parent").and_then(Object::as_reference).ok()?;
    }
    None
}

fn referred(object: &Object, out: &mut Vec<ObjectId>) {
    match object {
        Object::Reference(id) => out.push(*id),
        Object::Array(list) => list.iter().for_each(|item| referred(item, out)),
        Object::Dictionary(map) => map.iter().for_each(|(_, v)| referred(v, out)),
        Object::Stream(stream) => stream.dict.iter().for_each(|(_, v)| referred(v, out)),
        _ => {}
    }
}

/// The joined PDF, its pages in the order the files are given.
pub fn merge(pdfs: impl IntoIterator<Item = Result<Vec<u8>, String>>) -> Result<Vec<u8>, String> {
    let mut out = Document::with_version("1.7");
    let tree = (1, 0);
    out.max_id = 1;
    let mut kids = Vec::new();
    for bytes in pdfs {
        let mut doc = Document::load_mem(&bytes?).map_err(failed)?;
        doc.renumber_objects_with(out.max_id + 1);
        let pages: Vec<ObjectId> = doc.get_pages().into_values().collect();
        for &page in &pages {
            let taken: Vec<_> = INHERITED
                .iter()
                .filter_map(|key| Some((*key, inherited(&doc, page, key)?)))
                .collect();
            let dict = doc.get_dictionary_mut(page).map_err(failed)?;
            for (key, value) in taken {
                dict.set(key, value);
            }
            dict.set("Parent", tree);
            dict.remove(b"StructParents");
        }
        // Only what the pages use is kept.
        let mut wanted = pages.clone();
        let mut seen = HashSet::from([tree]);
        while let Some(id) = wanted.pop() {
            if !seen.insert(id) {
                continue;
            }
            if let Some(mut object) = doc.objects.remove(&id) {
                if let Object::Dictionary(dict) = &mut object {
                    dict.remove(b"StructParent");
                }
                referred(&object, &mut wanted);
                out.objects.insert(id, object);
            }
        }
        out.max_id = doc.max_id;
        kids.extend(pages.into_iter().map(Object::Reference));
    }
    if kids.is_empty() {
        return Err("There are no pages to join.".into());
    }
    let count = i64::try_from(kids.len()).map_err(failed)?;
    let pages: Dictionary = dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count };
    out.objects.insert(tree, pages.into());
    let catalog = out.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    out.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    out.save_to(&mut bytes).map_err(failed)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use typesmith_engine::Renderer;

    #[test]
    fn pages_come_in_order_with_what_they_show() {
        let pdf = |text: &str| Renderer::new().pdf(text).map_err(|_| "no".to_owned());
        let first = pdf("= One\n#pagebreak()\nsecond #link(\"https://example.com\")[page]");
        let joined = merge([first, pdf("Three")]).unwrap();
        let doc = Document::load_mem(&joined).unwrap();
        let pages = doc.get_pages();
        assert_eq!(pages.len(), 3);
        for id in pages.values() {
            let page = doc.get_dictionary(*id).unwrap();
            assert!(page.has(b"Resources") || inherited(&doc, *id, b"Resources").is_some());
            assert!(!doc.get_page_content(*id).is_empty());
        }
        let last = doc.extract_text(&[3]).unwrap();
        assert!(last.contains("Three"), "{last}");
        assert!(merge([]).is_err());
    }
}
