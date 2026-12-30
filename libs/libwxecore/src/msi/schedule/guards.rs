//! Inspect private deferred conditions after the immediate action replies.
use super::*;

pub(in super::super) fn inspect(
    db: &Streams,
    pool: &[&str],
    replies: &[&str],
    mut report: impl FnMut(i16, usize, &str, bool),
) {
    let Some(table) = db.get("!CustomAction") else {
        return;
    };
    let Some(actions) = index(db, pool, table) else {
        return;
    };
    let Some(steps) = ordered_steps(db, pool) else {
        return;
    };
    let guards = steps
        .chunk_by(|a, b| a.order == b.order)
        .flat_map(|group| group.iter().enumerate())
        .filter(|(_, step)| {
            let key = step.condition;
            step.order > 0
                && matches!(actions.get(step.name), Some((3137, 0, _)))
                && identifier(key)
                && key.as_bytes()[0].is_ascii_alphabetic()
                && key.bytes().any(|b| b.is_ascii_lowercase())
        });
    for (i, step) in guards.take(32) {
        let pair = step.name == step.condition
            && !replies.is_empty()
            && eligible(db, pool, table, &actions, &steps, step, replies) == Some(true);
        report(step.order, i + 1, step.condition, pair);
    }
}

pub(super) fn sources(
    db: &Streams,
    pool: &[&str],
    actions: &Actions,
    key: &str,
) -> Option<(bool, bool, bool)> {
    let contains = |table: &str| {
        let Some(data) = db.get(table) else {
            return Some(false);
        };
        if data.len() % 4 != 0 {
            return None;
        }
        for row in 0..data.len() / 4 {
            if *pool.get(word(data, 2 * row)?)? == key {
                return Some(true);
            }
        }
        Some(false)
    };
    let table = db.get("!CustomAction")?;
    let mut assignment = false;
    for &(kind, extra, row) in actions.values() {
        if kind == 51
            && extra == 0
            && *pool.get(word(table, 2 * (2 * actions.len() + row))?)? == key
        {
            assignment = true;
        }
    }
    Some((contains("!Property")?, contains("!AppSearch")?, assignment))
}

// Only use an observation from a synchronous preparation of the same
// Binary. A Continue reply proves completion, not the DLL return value.
fn eligible(
    db: &Streams,
    pool: &[&str],
    table: &[u8],
    actions: &Actions,
    steps: &[super::super::sequence::Step],
    step: &super::super::sequence::Step,
    replies: &[&str],
) -> Option<bool> {
    let key = step.name;
    let start = steps.partition_point(|s| s.order < step.order);
    let mut peers = steps[start..]
        .iter()
        .take_while(|s| s.order == step.order)
        .filter(|s| s.name != key);
    let peer = peers.next()?;
    if peers.next().is_some()
        || !matches!(actions.get(peer.name), Some((3137, 0, _)))
        || !super::super::sequence::removal_guard(peer.condition)
        || actions
            .values()
            .any(|(kind, _, _)| matches!(kind, 193 | 35))
        || sources(db, pool, actions, key)? != (false, false, false)
        || super::super::folders::canonical(key).is_some()
        || super::super::properties::installer(key)
        || matches!(key, "WindowsVolume" | "VersionNT" | "VersionNT64")
    {
        return Some(false);
    }
    let dirs = db.get("!Directory")?;
    if dirs.len() % 6 != 0 {
        return None;
    }
    for i in 0..dirs.len() / 6 {
        if *pool.get(word(dirs, 2 * i)?)? == key {
            return Some(false);
        }
    }
    let binary = |row| {
        pool.get(word(table, 2 * (2 * actions.len() + row))?)
            .copied()
    };
    let source = binary(actions.get(key)?.2)?;
    for earlier in &steps[..start] {
        if let Some(&(1 | 65, 0, row)) = actions.get(earlier.name) {
            if earlier.order > 0
                && !continue_group::reserved(earlier.name)
                && earlier.condition.is_empty()
                && replies.contains(&earlier.name)
                && !source.is_empty()
                && binary(row)? == source
            {
                return Some(true);
            }
        }
    }
    Some(false)
}
