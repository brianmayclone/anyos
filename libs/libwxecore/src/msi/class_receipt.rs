//! Older products wrote both widths of a user's COM classes to the native
//! view. Keep their original receipt and address those values there for the
//! entire transaction, including verification and rollback.
use super::{
    registry::{view, Value},
    WIN64,
};
use alloc::{collections::BTreeMap, string::String, vec::Vec};

// Not an MSI identifier. Follows the local and advertised feature lists.
pub(super) const MARK: &str = "!ClassViews=2";

/// Called after rebuilding the full selection from the package. Only products
/// that write a redirected 32-bit key need a marker. A new product and an
/// identical repeat must produce byte-for-byte identical selections.
pub(super) fn select(
    selection: &mut String,
    values: &mut Vec<Value>,
    stored: Option<&str>,
) -> bool {
    let redirected = |v: &Value| v.root == 1 && view(1, &v.key, WIN64) == 17;
    if values.iter().any(redirected) {
        if stored == Some(selection.as_str()) {
            return native_view(values);
        }
        if !selection.contains(';') {
            selection.push(';');
        }
        selection.push(';');
        selection.push_str(MARK);
    }
    stored.is_none_or(|old| old == selection.as_str())
}

// The old Registry planner coalesced identical rows for the same destination.
// Do not replay a second removal or guess between conflicting old values.
fn native_view(values: &mut Vec<Value>) -> bool {
    let mut seen = BTreeMap::new();
    let mut keep = Vec::with_capacity(values.len());
    for (i, v) in values.iter().enumerate() {
        if matches!(v.root, 1 | 17) && view(1, &v.key, WIN64) == 17 {
            let key = (
                v.key.to_ascii_uppercase(),
                v.name.to_ascii_uppercase(),
                v.kind == 0,
            );
            if let Some(previous) = seen.insert(key, i) {
                if values[previous].kind != v.kind || values[previous].data != v.data {
                    return false;
                }
                keep.push(false);
                continue;
            }
        }
        keep.push(true);
    }
    let mut keep = keep.into_iter();
    values.retain_mut(|v| {
        if v.root == 1 {
            v.root = view(1, &v.key, WIN64);
        }
        keep.next().unwrap()
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn row(root: u32, key: &str, byte: u8) -> Value {
        Value {
            root,
            key: key.into(),
            name: "Server".into(),
            kind: 1,
            data: vec![byte],
        }
    }

    const CLASS: &str = r"Software\Classes\CLSID\Demo\InprocServer32";

    #[test]
    fn old_and_new_selections_replay_in_their_original_views() {
        for base in [
            "",
            "Main",
            "Main;Extra",
            ";;Places=2;ALLUSERS=;Registry.Demo=1234",
        ] {
            let rows = || {
                vec![
                    row(1, CLASS, 1),
                    row(1, r"Software\Classes\Demo\CLSID", 2),
                    row(2, CLASS, 3),
                    row(18, CLASS, 4),
                ]
            };
            let mut fresh = String::from(base);
            let mut values = rows();
            assert!(select(&mut fresh, &mut values, None));
            assert_eq!(values[0].root, 1);
            assert!(fresh.ends_with(";!ClassViews=2"));
            if !base.contains(';') {
                assert_eq!(fresh, alloc::format!("{base};;!ClassViews=2"));
            }
            for (stored, root) in [(base, 17), (fresh.as_str(), 1)] {
                let mut selection = String::from(base);
                let mut values = rows();
                assert!(select(&mut selection, &mut values, Some(stored)));
                assert_eq!(selection, stored);
                assert_eq!(
                    values.iter().map(|v| v.root).collect::<Vec<_>>(),
                    [root, 1, 2, 18]
                );
            }
        }
    }

    #[test]
    fn unchanged_products_and_incompatible_selections() {
        let mut old = String::from("Main;;Places=2");
        assert!(select(&mut old, &mut vec![row(17, CLASS, 1)], None));
        assert_eq!(old, "Main;;Places=2");
        for bad in [
            "Other;;Places=2",
            "Main;;Places=2;!ClassViews=3",
            "Main;;Places=2;!ClassViews=2;!ClassViews=2",
        ] {
            assert!(!select(
                &mut old.clone(),
                &mut vec![row(1, CLASS, 1)],
                Some(bad)
            ));
        }
        let mut both = vec![row(1, CLASS, 1), row(17, &CLASS.to_ascii_lowercase(), 2)];
        assert!(!select(&mut String::new(), &mut both, Some("")));
        both[1].data = vec![1];
        assert!(select(&mut String::new(), &mut both, Some("")));
        assert_eq!(both.len(), 1);
        assert_eq!(both[0].root, 17);
    }
}
