//! Service and permission rows are owned by components. Only an unambiguous,
//! inactive owner can make a row irrelevant to a fresh file transaction.
//! Active service changes and ACLs still require their own transaction backend.
use super::{word, Streams};
use alloc::collections::BTreeMap;

pub(super) fn inactive(
    db: &Streams,
    pool: &[&str],
    states: &BTreeMap<&str, Option<bool>>,
) -> Option<()> {
    for (name, width, offset) in [
        ("!ServiceInstall", 32, 28),
        ("!ServiceControl", 12, 10),
        ("!Wix4SecureObject", 18, 16),
    ] {
        let Some(rows) = db.get(name) else { continue };
        let n = rows.len() / width;
        if rows.len() != n * width || n > 4096 {
            return None;
        }
        for r in 0..n {
            let id = *pool.get(word(rows, offset * n + 2 * r)?)?;
            if states.get(id) != Some(&Some(false)) {
                return None;
            }
        }
    }
    let Some(rows) = db.get("!LockPermissions") else {
        return Some(());
    };
    let n = rows.len() / 12;
    if rows.len() != n * 12 || n > 4096 {
        return None;
    }
    let folders = db.get("!CreateFolder")?;
    let count = folders.len() / 4;
    if folders.len() != count * 4 || count > 4096 {
        return None;
    }
    let mut inactive = BTreeMap::new();
    for i in 0..count {
        let dir = *pool.get(word(folders, 2 * i)?)?;
        let owner = *pool.get(word(folders, 2 * (count + i))?)?;
        *inactive.entry(dir).or_insert(true) &= states.get(owner) == Some(&Some(false));
    }
    for i in 0..n {
        let dir = *pool.get(word(rows, 2 * i)?)?;
        if *pool.get(word(rows, 2 * (n + i))?)? != "CreateFolder"
            || inactive.get(dir) != Some(&true)
        {
            return None;
        }
    }
    Some(())
}

// A WiX scheduler with no participating components generates an empty
// execution script. Do not infer this from an action name alone.
pub(super) fn empty_scheduler(
    db: &Streams,
    name: &str,
    kind: usize,
    source: &str,
    target: &str,
) -> bool {
    kind == 1
        && source == "Wix4UtilCA_X64"
        && db.get("!Wix4SecureObject").is_some_and(|t| !t.is_empty())
        && matches!(
            (name, target),
            ("Wix4SchedSecureObjects_X64", "SchedSecureObjects")
                | (
                    "Wix4SchedSecureObjectsRollback_X64",
                    "SchedSecureObjectsRollback"
                )
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_inactive_owner_for_each_resource() {
        let pool = ["", "Owner", "Folder", "CreateFolder", "Other"];
        let mut db = Streams::new();
        let mut states = BTreeMap::from([("Owner", Some(false))]);
        for (k, width, offset) in [
            ("!ServiceInstall", 32, 28),
            ("!ServiceControl", 12, 10),
            ("!Wix4SecureObject", 18, 16),
        ] {
            let mut rows = alloc::vec![0;2*width];
            rows[2 * offset] = 1;
            rows[2 * offset + 2] = 4;
            db.insert(k.into(), rows);
            for enabled in [Some(true), None, Some(false)] {
                states.insert("Other", enabled);
                assert_eq!(
                    inactive(&db, &pool, &states).is_some(),
                    enabled == Some(false)
                );
            }
        }
        let mut lock = alloc::vec![0;12];
        lock[0] = 2;
        lock[2] = 3;
        db.insert("!LockPermissions".into(), lock);
        db.insert("!CreateFolder".into(), alloc::vec![2, 0, 2, 0, 1, 0, 4, 0]);
        assert!(inactive(&db, &pool, &states).is_some());
        db.remove("!Wix4SecureObject");
        db.remove("!ServiceInstall");
        db.remove("!ServiceControl");
        states.insert("Other", Some(true));
        assert!(inactive(&db, &pool, &states).is_none());
    }
}
