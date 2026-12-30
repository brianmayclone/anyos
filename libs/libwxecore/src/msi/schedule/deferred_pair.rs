//! Ordering exception for two deferred Continue DLLs. Costing has already
//! evaluated the removal guard. Keep every row for transaction validation.
use super::super::{lifecycle, native_image, sequence::Step};
use super::{continue_group::reserved, order_rows, validate_dll, Actions, Streams};
use alloc::{collections::BTreeSet, vec::Vec};

pub(super) fn compare<'s, 'a>(
    db: &Streams,
    pool: &[&'a str],
    table: &[u8],
    actions: &Actions,
    steps: &'s [Step<'a>],
    inactive: &BTreeSet<&str>,
) -> Option<Vec<&'s Step<'a>>> {
    let mut rows = order_rows(db, pool, table, actions, steps)?;
    if inactive.is_empty() {
        return Some(rows);
    }
    let boundary = |id| {
        steps
            .iter()
            .find(|s| {
                s.order > 0
                    && s.name == id
                    && s.condition.is_empty()
                    && !actions.contains_key(s.name)
            })
            .map(|s| s.order)
    };
    let (Some(start), Some(end)) = (boundary("InstallInitialize"), boundary("InstallFinalize"))
    else {
        return Some(rows);
    };
    let mut omit = BTreeSet::new();
    for group in steps.chunk_by(|a, b| a.order == b.order) {
        let [a, b] = group else {
            continue;
        };
        if a.order <= start
            || a.order >= end
            || !group.iter().all(|s| {
                !reserved(s.name)
                    && !lifecycle::hook(s.name)
                    && !native_image::action(s.name)
                    && matches!(actions.get(s.name), Some((3137, 0, _)))
            })
        {
            continue;
        }
        let skip = match (inactive.contains(a.name), inactive.contains(b.name)) {
            (true, false) => a,
            (false, true) => b,
            _ => continue,
        };
        for s in group {
            validate_dll(db, pool, table, actions.len(), actions.get(s.name)?.2)?;
        }
        omit.insert(skip.name);
    }
    rows.retain(|s| !omit.contains(s.name));
    Some(rows)
}
