//! Checks the pictures of the documentation: each link has a file, each file has a link,
//! and the release package gets them.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Give the image links of a Markdown text: `![text](link)` and `<img src="link">`.
fn image_links(text: &str) -> Vec<&str> {
    let markdown = text.split("![").skip(1).filter_map(|rest| {
        let (_, rest) = rest.split_once("](")?;
        rest.split([')', ' ']).next()
    });
    let html = text.split("<img ").skip(1).filter_map(|rest| {
        let (_, rest) = rest.split_once("src=\"")?;
        rest.split('"').next()
    });
    markdown.chain(html).collect()
}

/// Remove the `..` parts of a path.
fn clean(path: &Path) -> PathBuf {
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => drop(clean.pop()),
            part => clean.push(part),
        }
    }
    clean
}

/// Give the files of a folder, with the path from the root of the repository.
fn files(folder: &str) -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let entries = fs::read_dir(root.join(folder)).unwrap();
    entries
        .map(|entry| Path::new(folder).join(entry.unwrap().file_name()))
        .filter(|path| root.join(path).is_file())
        .collect()
}

#[test]
fn image_links_finds_both_forms() {
    let text =
        "a ![one](a/b.png) | ![two](c.png \"title\") [no](d.md)\n<img alt=\"x\" src=\"e.svg\">";
    assert_eq!(image_links(text), ["a/b.png", "c.png", "e.svg"]);
    assert_eq!(
        clean(Path::new("docs/../assets/x.png")),
        Path::new("assets/x.png")
    );
}

#[test]
fn each_image_link_has_a_file_and_each_image_has_a_link() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut documents = files("docs");
    documents.retain(|path| path.extension().is_some_and(|extension| extension == "md"));
    documents.push("README.md".into());
    let mut used = BTreeSet::new();
    for document in documents {
        let text = fs::read_to_string(root.join(&document)).unwrap();
        for link in image_links(&text) {
            if link.starts_with("http") {
                continue;
            }
            let path = clean(&document.with_file_name("").join(link));
            assert!(
                root.join(&path).is_file(),
                "{}: no file {link}",
                document.display()
            );
            used.insert(path);
        }
    }
    let unused: Vec<_> = files("docs/images")
        .into_iter()
        .filter(|p| !used.contains(p))
        .collect();
    assert!(unused.is_empty(), "no document shows {unused:?}");
}

#[test]
fn the_package_has_the_pictures() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let script = fs::read_to_string(root.join("scripts/package.sh")).unwrap();
    assert!(script.contains("cp -R docs/images \"$stage/docs/images\""));
}
