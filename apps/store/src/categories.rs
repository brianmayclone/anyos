//! Map AXE application IDs to sidebar categories from generate_categories.py.
//! Lookups only supply display metadata, independent of installation and
//! compatibility. Unknown IDs can appear after a catalog refresh.

use core::cmp::Ordering;

const ANDROID: &str = include_str!("../android-categories.tsv");

/// Binary search the sorted ASCII table directly. Each iteration discards
/// the whole row containing the midpoint, even for an absent ID.
pub fn android(id: &str) -> Option<&'static str> {
    let mut rows = ANDROID;
    while !rows.is_empty() {
        let middle = rows.len() / 2;
        let start = rows[..middle].rfind('\n').map_or(0, |i| i + 1);
        let (row, next) = rows[start..].split_once('\n')?;
        let (key, category) = row.split_once('\t')?;
        match id.cmp(key) {
            Ordering::Equal => return Some(category),
            Ordering::Less => rows = &rows[..start],
            Ordering::Greater => rows = next,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_table_is_sorted_and_searchable() {
        assert!(ANDROID.is_ascii() && ANDROID.ends_with('\n'));
        let mut previous = "";
        for row in ANDROID.lines() {
            let (id, category) = row.split_once('\t').unwrap();
            assert!(id > previous);
            assert_eq!(android(id), Some(category));
            previous = id;
        }
        assert_eq!(android(""), None);
        assert_eq!(android("com.unciv.app"), Some("games"));
        assert_eq!(android("com.unciv.app.unknown"), None);
        assert_eq!(android("~"), None);
    }
}
