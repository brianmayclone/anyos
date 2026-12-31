//! The Media table maps ranges of file sequence numbers to their source.
use super::{long, word, Streams};
use alloc::{collections::BTreeMap, string::String, vec::Vec};

pub(super) struct Medium<'a> {
    pub last: usize,
    /// Empty for uncompressed files, with a leading # for a package stream.
    pub cabinet: &'a str,
}

pub(super) fn table<'a>(db: &Streams, pool: &[&'a str]) -> Option<Vec<Medium<'a>>> {
    // A package can consist of registry rows and folders alone.
    let Some(data) = db.get("!Media").filter(|t| !t.is_empty()) else {
        return Some(Vec::new());
    };
    // LastSequence has two or four bytes, like the Sequence column of File.
    let width = width(db, pool, "Media", [12, 14], |n, w| 2 * n + (w - 10) * n)?;
    let wide = width == 14;
    let n = data.len() / width;
    if n == 0 || n > 512 {
        return None;
    }
    let mut rows = Vec::with_capacity(n);
    for r in 0..n {
        rows.push(((word(data, 2 * r)? ^ 0x8000) as i16, r));
    }
    rows.sort_unstable();
    let mut result: Vec<Medium> = Vec::with_capacity(n);
    for (i, &(id, r)) in rows.iter().enumerate() {
        let last = number(data, 2 * n, r, wide)?;
        let cabinet = *pool.get(word(data, (width - 6) * n + 2 * r)?)?;
        if id <= 0
            || (i > 0 && rows[i - 1].0 == id)
            || result.last().is_some_and(|m| m.last > last)
        {
            return None;
        }
        result.push(Medium { last, cabinet });
    }
    Some(result)
}

/// The number of File rows and the sequence number of each.
pub(super) fn sequences(db: &Streams, pool: &[&str]) -> Option<Vec<usize>> {
    let Some(data) = db.get("!File").filter(|t| !t.is_empty()) else {
        return Some(Vec::new());
    };
    let width = width(db, pool, "File", [18, 20], |n, _| 16 * n)?;
    let n = data.len() / width;
    (0..n).map(|r| number(data, 16 * n, r, width == 20)).collect()
}

fn number(data: &[u8], base: usize, row: usize, wide: bool) -> Option<usize> {
    let value = if wide {
        long(data, base + 4 * row)? ^ 0x80000000
    } else {
        word(data, base + 2 * row)? ^ 0x8000
    };
    (value <= i32::MAX as usize).then_some(value)
}

// The catalog knows the width. Without one, every number in the last
// column has to carry the bias of its own width.
fn width(
    db: &Streams,
    pool: &[&str],
    name: &str,
    widths: [usize; 2],
    base: impl Fn(usize, usize) -> usize,
) -> Option<usize> {
    let data = db.get(&alloc::format!("!{name}"))?;
    if db.contains_key("!_Columns") {
        return super::table_width(db, pool, name)
            .filter(|w| widths.contains(w) && data.len() % w == 0);
    }
    widths.into_iter().enumerate().find_map(|(i, w)| {
        let n = data.len() / w;
        let size = 2 + 2 * i;
        (n * w == data.len()
            && (0..n).all(|r| data.get(base(n, w) + size * (r + 1) - 1).is_some_and(|b| b & 0x80 != 0)))
        .then_some(w)
    })
}

pub(super) fn external(media: &[Medium]) -> bool {
    media.iter().any(|m| !m.cabinet.starts_with('#'))
}

/// The media hold every file of a chosen part and none without a row of its
/// own. Only a file of a part that stays out may be missing.
pub(super) fn complete<T>(listed: &[(&str, bool)], data: &BTreeMap<String, T>) -> Option<()> {
    let rows: BTreeMap<_, _> = listed.iter().copied().collect();
    let there = |id: &&str| data.contains_key(*id);
    (rows.len() == listed.len()
        && data.keys().all(|id| rows.contains_key(id.as_str()))
        && rows.iter().all(|(id, chosen)| !chosen || there(id))).then_some(())
}

#[cfg(test)]
mod complete_tests {
    use super::*;

    #[test]
    fn only_files_of_parts_that_stay_out_can_be_missing() {
        let holds = |ids: &[&str]| ids.iter().map(|id| (String::from(*id), ())).collect::<BTreeMap<_, _>>();
        let listed = [("a", true), ("b", false)];
        assert!(complete(&listed, &holds(&["a"])).is_some());
        assert!(complete(&listed, &holds(&["a", "b"])).is_some());
        assert!(complete(&listed, &holds(&["b"])).is_none(), "a chosen file is missing");
        assert!(complete(&listed, &holds(&["a", "c"])).is_none(), "nobody lists c");
        assert!(complete(&[("a", true), ("a", false)], &holds(&["a"])).is_none(), "listed twice");
    }
}
