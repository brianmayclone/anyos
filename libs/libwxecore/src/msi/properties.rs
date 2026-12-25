//! Properties with a value that the package itself fixes. Formatted fields may
//! name them. A property that an action, a search or the caller can change is
//! left out: a removal could not work out its value again.
use super::{action_width, options::Options, word, Streams};
use alloc::{collections::{BTreeMap, BTreeSet}, string::String};

pub(super) fn fixed<'a>(
    db: &Streams,
    pool: &[&'a str],
    options: &Options,
) -> Option<BTreeMap<&'a str, String>> {
    let text = |table: &[u8], at: usize| pool.get(word(table, at)?).copied();
    let mut changing = BTreeSet::new();
    if let Some(table) = db.get("!CustomAction").filter(|t| !t.is_empty()) {
        // Action, Type, Source and Target. Type 51 sets the property "Source".
        let n = table.len() / action_width(db, pool)?;
        for r in 0..n {
            if word(table, 2 * (n + r))? & 0x3f == 51 {
                changing.insert(text(table, 2 * (2 * n + r))?);
            }
        }
    }
    if let Some(table) = db.get("!AppSearch") {
        for r in 0..table.len() / 4 {
            changing.insert(text(table, 2 * r)?);
        }
    }
    let table = db.get("!Property")?;
    let n = table.len() / 4;
    let mut result = BTreeMap::new();
    for r in 0..n {
        let (name, value) = (text(table, 2 * r)?, text(table, 2 * (n + r))?);
        if !changing.contains(name) && options.get(name).is_none_or(|v| v == value) {
            result.insert(name, value.into());
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn only_constant_properties_are_fixed() {
        let pool = ["", "Set", "Constant", "1.0", "Assigned", "Found", "Given", "Sign", "CustomAction", "Action", "Type", "Source", "Target"];
        let table = |v: &[u16]| v.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
        let mut columns = Vec::new();
        for part in [[8; 4], [0x8001, 0x8002, 0x8003, 0x8004], [9, 10, 11, 12], [0x8800, 0x8002, 0x8800, 0x8800]] {
            columns.extend(table(&part));
        }
        let db = Streams::from([
            ("!_Columns".into(), columns),
            ("!Property".into(), table(&[2, 4, 5, 6, 3, 3, 3, 3])),
            ("!CustomAction".into(), table(&[1, 0x8000 + 51, 4, 3])),
            ("!AppSearch".into(), table(&[5, 7])),
        ]);
        let mut options = Options::default();
        options.values.insert("Given".into(), "2.0".into());
        let found = fixed(&db, &pool, &options).unwrap();
        assert_eq!(found, BTreeMap::from([("Constant", String::from("1.0"))]));
        options.values.insert("Given".into(), "1.0".into());
        assert_eq!(fixed(&db, &pool, &options).unwrap().len(), 2);
    }
}
