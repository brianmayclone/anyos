// SPDX-License-Identifier: MIT
//! Name selection for a batch of attachments in one folder or ZIP.

use alloc::{format, string::String, vec::Vec};

/// A failed lookup must not be mistaken for an available name.
pub(super) fn unique_name(
    used: &mut Vec<String>,
    name: &str,
    mut occupied: impl FnMut(&str) -> Option<bool>,
) -> Option<String> {
    let mut candidate = String::from(name);
    let mut n = 2;
    while used.iter().any(|u| u.eq_ignore_ascii_case(&candidate)) || occupied(&candidate)? {
        candidate = match name.rfind('.') {
            Some(dot) if dot > 0 => format!("{} ({}){}", &name[..dot], n, &name[dot..]),
            _ => format!("{} ({})", name, n),
        };
        n += 1;
    }
    used.push(candidate.clone());
    Some(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_existing_files_and_names_reserved_by_this_batch() {
        let mut used = vec![String::from("Notes.txt")];
        let name = unique_name(&mut used, "notes.txt", |n| Some(n == "notes (2).txt"));
        assert_eq!(name.as_deref(), Some("notes (3).txt"));
        let next = unique_name(&mut used, "notes.txt", |n| Some(n == "notes (2).txt"));
        assert_eq!(next.as_deref(), Some("notes (4).txt"));
    }

    #[test]
    fn skip_failed_lookup_and_keep_zip_numbering() {
        let mut used = Vec::new();
        assert_eq!(unique_name(&mut used, "file", |_| None), None);
        assert!(used.is_empty());
        for expected in ["file", "file (2)"] {
            assert_eq!(unique_name(&mut used, "file", |_| Some(false)).as_deref(), Some(expected));
        }
    }
}
