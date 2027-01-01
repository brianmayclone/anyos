// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Names of parts and the paths between them.

use alloc::{format, string::String, vec::Vec};

/// The folder of a part with its final slash, or nothing.
pub fn folder(part: &str) -> &str {
    &part[..part.rfind('/').map_or(0, |at| at + 1)]
}

/// Where the relationships of a part are. The package itself is "".
pub fn relationships(part: &str) -> String {
    let folder = folder(part);
    format!("{folder}_rels/{}.rels", &part[folder.len()..])
}

/// The part that `target` means when `part` names it.
pub fn resolve(part: &str, target: &str) -> String {
    let (base, path) = match target.strip_prefix('/') {
        Some(path) => ("", path),
        None => (folder(part), target),
    };
    let mut steps: Vec<&str> = Vec::new();
    for step in base.split('/').chain(path.split('/')) {
        match step {
            "" | "." => {}
            ".." => drop(steps.pop()),
            _ => steps.push(step),
        }
    }
    steps.join("/")
}

/// The path from `part` to `target`, the other way round than [`resolve`].
pub fn relative(part: &str, target: &str) -> String {
    let (mut from, mut to) = (folder(part), target);
    while let Some(at) = from.find('/') {
        if to.get(..=at) != Some(&from[..=at]) {
            break;
        }
        (from, to) = (&from[at + 1..], &to[at + 1..]);
    }
    let mut path = "../".repeat(from.matches('/').count());
    path.push_str(to);
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_lead_there_and_back() {
        assert_eq!(relationships(""), "_rels/.rels");
        assert_eq!(relationships("word/document.xml"), "word/_rels/document.xml.rels");
        assert_eq!(resolve("word/document.xml", "/docProps/app.xml"), "docProps/app.xml");
        assert_eq!(resolve("a.xml", "../../../b.xml"), "b.xml");
        for (part, target, path) in [
            ("word/document.xml", "word/media/a.png", "media/a.png"),
            ("xl/worksheets/sheet1.xml", "xl/drawings/d.xml", "../drawings/d.xml"),
            ("", "word/document.xml", "word/document.xml"),
            ("word/a.xml", "wordart/b.xml", "../wordart/b.xml"),
        ] {
            assert_eq!(relative(part, target), path);
            assert_eq!(resolve(part, path), target);
        }
    }
}
