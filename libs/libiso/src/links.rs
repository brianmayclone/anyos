//! Links between the files of an image. Most programs only see what a folder
//! says about a file, so a link to a file is replaced by the file itself.
use crate::{Item, Kind};
use alloc::{collections::BTreeMap, vec::Vec};

/// Links that lead to links, and folders on the way that are links.
const MOST_STEPS: usize = 64;

pub(super) fn follow(items: &mut [Item]) {
    if !items.iter().any(|item| matches!(item.kind, Kind::Link(_))) {
        return;
    }
    let mut found = Vec::new();
    {
        let names: BTreeMap<(usize, &str), usize> =
            items.iter().enumerate().map(|(at, item)| ((item.parent, item.name.as_str()), at)).collect();
        for (at, item) in items.iter().enumerate() {
            if let Kind::Link(target) = &item.kind {
                if let Some(file) = resolve(items, &names, item.parent, target) {
                    found.push((at, file));
                }
            }
        }
    }
    for (at, file) in found {
        items[at].kind = items[file].kind.clone();
        items[at].modified = items[file].modified;
    }
}

/// The file that a link in `folder` leads to.
fn resolve(items: &[Item], names: &BTreeMap<(usize, &str), usize>, mut folder: usize, target: &str) -> Option<usize> {
    // An absolute path belongs to the computer, not to the image.
    if target.starts_with('/') {
        return None;
    }
    let mut rest: Vec<&str> = target.split('/').rev().collect();
    for _ in 0..MOST_STEPS {
        match rest.pop()? {
            "" | "." => {}
            // Not out of the image.
            ".." => folder = items.get(folder.checked_sub(1)?)?.parent,
            name => {
                let at = *names.get(&(folder, name))?;
                match &items[at].kind {
                    Kind::Folder => folder = at + 1,
                    Kind::File(_) => return rest.is_empty().then_some(at),
                    Kind::Link(next) if !next.starts_with('/') => rest.extend(next.split('/').rev()),
                    Kind::Link(_) => return None,
                }
            }
        }
    }
    None
}
