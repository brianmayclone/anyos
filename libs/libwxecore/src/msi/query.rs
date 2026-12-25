//! Answers about one installed product, from its receipt and the tables of
//! its cached package. The files in the package are neither needed nor read.
use super::{transaction::Input, Content, Streams};
use alloc::vec::Vec;

const FAILED: u32 = 1603;

/// The tables of a package whose code is `code`.
pub(super) fn tables(source: Input<'_>, code: &str) -> Result<Streams, u32> {
    let db = super::compound::decode_metadata(source.len(), |at, out| source.read_at(at, out)).ok_or(FAILED)?;
    let pool = super::strings(&db).ok_or(FAILED)?;
    let same = property(&db, &pool, "ProductCode").is_some_and(|own| own.eq_ignore_ascii_case(code));
    drop(pool);
    same.then_some(db).ok_or(FAILED)
}

fn property<'a>(db: &Streams, pool: &[&'a str], key: &str) -> Option<&'a str> {
    let table = db.get("!Property")?;
    let half = table.len() / 2;
    let row = (0..table.len() / 4).find(|r| pool.get(super::word(table, 2 * r).unwrap_or(0)) == Some(&key))?;
    pool.get(super::word(table, half + 2 * row)?).copied()
}

/// The state of `feature` as a Windows status: 0 installed, 1 advertised,
/// 1611 absent and 1606 unknown. `None` if the receipt does not name the
/// installed features, then only the complete plan can tell.
pub(super) fn feature(db: &Streams, selection: &str, feature: &str) -> Option<u32> {
    let mut fields = selection.split(';');
    let local = fields.next().unwrap_or("");
    let advertised = fields.next().unwrap_or("");
    let has = |list: &str| list.split(',').any(|id| id == feature);
    if has(advertised) {
        return Some(1);
    }
    let pool = super::strings(db)?;
    let table = db.get("!Feature")?;
    let rows = table.len() / 16;
    let known: Vec<&str> = (0..rows).map(|r| pool.get(super::word(table, 2 * r)?).copied()).collect::<Option<_>>()?;
    if !known.contains(&feature) {
        return Some(1606);
    }
    if local.is_empty() {
        // Receipts do not name an only feature. Level 1 always installs it.
        let level = super::word(table, 2 * (5 * rows))? ^ 0x8000;
        let conditions = db.get("!Condition").is_some_and(|t| !t.is_empty());
        return (rows == 1 && level == 1 && !conditions).then_some(0);
    }
    Some(if has(local) { 0 } else { 1611 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{string::String, vec};

    /// One pool entry per name, then the rows of the Feature table.
    fn package(features: &[&str], level: u16) -> Streams {
        let mut db = Streams::new();
        let (mut pool, mut data) = (vec![0xe9, 0xfd, 0, 0], Vec::new());
        for id in features {
            pool.extend_from_slice(&(id.len() as u16).to_le_bytes());
            pool.extend_from_slice(&[1, 0]);
            data.extend_from_slice(id.as_bytes());
        }
        let mut table = Vec::new();
        for column in 0..8 {
            for row in 0..features.len() as u16 {
                let value = match column { 0 => row + 1, 5 => level | 0x8000, _ => 0 };
                table.extend_from_slice(&value.to_le_bytes());
            }
        }
        db.insert(String::from("!_StringPool"), pool);
        db.insert(String::from("!_StringData"), data);
        db.insert(String::from("!Feature"), table);
        db
    }

    #[test]
    fn features_follow_the_receipt() {
        let db = package(&["Main", "Help", "Later"], 1);
        for (id, status) in [("Main", 0), ("Help", 1611), ("Later", 1), ("Other", 1606)] {
            assert_eq!(feature(&db, "Main;Later;INSTALLDIR=x", id), Some(status), "{id}");
        }
        // Several features, but the receipt names none
        assert_eq!(feature(&db, "", "Main"), None);
    }

    #[test]
    fn an_only_feature_is_installed_unless_its_level_depends() {
        assert_eq!(feature(&package(&["Main"], 1), ";;ALLUSERS=1", "Main"), Some(0));
        assert_eq!(feature(&package(&["Main"], 1), ";Main", "Main"), Some(1));
        assert_eq!(feature(&package(&["Main"], 3), "", "Main"), None);
        let mut db = package(&["Main"], 1);
        db.insert(String::from("!Condition"), vec![0; 6]);
        assert_eq!(feature(&db, "", "Main"), None);
    }
}
