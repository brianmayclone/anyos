//! Immediate actions in the executable MSI sequence. Planning is read-only. Only a new
//! MsiInstallProduct request may ask its PE caller to execute this list.
use super::{
    long,
    sequence::{identifier, ordered_steps},
    strings, word, Streams,
};
use alloc::{collections::BTreeMap, vec::Vec};

// Type 35 (SetTargetPath) is a directory change, not a string assignment.
// Allow a package-local Directory key to reference a known virtual shell
// folder. Absolute paths, environment expansions and modified standard
// directories are deliberately outside the transaction planner.
pub(super) fn directory_target(
    db: &Streams,
    pool: &[&str],
    key: &str,
    value: &str,
) -> Option<&'static str> {
    if !identifier(key) || key == "TARGETDIR" || super::folders::canonical(key).is_some() {
        return None;
    }
    let table = db.get("!Directory")?;
    let rows = table.len() / 6;
    if rows > 1024 || table.len() != 6 * rows {
        return None;
    }
    let mut found = false;
    for i in 0..rows {
        if *pool.get(word(table, 2 * i)?)? == key {
            if found || word(table, 2 * (rows + i))? == 0 {
                return None;
            }
            found = true;
        }
    }
    let target = value.strip_prefix('[')?.strip_suffix(']')?;
    if !found
        || !matches!(
            target,
            "AppDataFolder" | "CommonFilesFolder" | "ProgramFilesFolder"
        )
    {
        return None;
    }
    super::folders::canonical(target)
}

pub(super) fn early(db: &Streams) -> Option<Vec<&str>> {
    let Some(table) = db.get("!CustomAction") else {
        return Some(Vec::new());
    };
    let pool = strings(db)?;
    let width = super::action_width(db, &pool)?;
    let count = table.len() / width;
    if count > 4096 || table.len() != count * width {
        return None;
    }
    let mut actions = BTreeMap::new();
    for r in 0..count {
        let name = *pool.get(word(table, 2 * r)?)?;
        let kind = word(table, 2 * (count + r))? ^ 0x8000;
        let extra = if width == 12 {
            long(table, 8 * count + 4 * r)?
        } else {
            0
        };
        if !identifier(name) || actions.insert(name, (kind, extra)).is_some() {
            return None;
        }
    }
    let ordered = ordered_steps(db, &pool)?;
    let end = ordered
        .iter()
        .position(|s| s.name == "CostFinalize" && s.order > 0)?;
    let Some(last) = ordered[..end]
        .iter()
        .rposition(|s| s.order > 0 && actions.get(s.name) == Some(&(1, 0)))
    else {
        return Some(Vec::new());
    };
    // No action may be dispatched while its order relative to costing
    // or another prefix action is ambiguous, including at the boundary.
    if ordered
        .windows(2)
        .take(last + 1)
        .any(|pair| pair[0].order > 0 && pair[0].order == pair[1].order)
    {
        return None;
    }
    let mut plan = Vec::new();
    for step in &ordered[..=last] {
        if step.order <= 0 {
            continue;
        }
        // This prefix supports unconditional actions only. Never assume
        // that an unevaluated condition means the action should run.
        match step.condition.trim() {
            "0" => continue,
            "" | "1" => (),
            _ => return None,
        }
        let empty = |key: &str| db.get(key).is_none_or(|t| t.is_empty());
        match (step.name, actions.get(step.name)) {
            ("FindRelatedProducts", None) if empty("!Upgrade") => (),
            ("LaunchConditions", None) if empty("!LaunchCondition") => (),
            ("AppSearch", None) => plan.push(step.name),
            (_, Some((1 | 51, 0))) => plan.push(step.name),
            _ => return None,
        }
    }
    (plan.len() <= 128).then_some(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preflight_rejects_an_unsupported_predecessor() {
        let mut db = Streams::new();
        let mut pool = vec![0; 4];
        let mut data = Vec::new();
        for s in ["First", "Second", "CostFinalize", "UnknownCondition"] {
            pool.extend_from_slice(&(s.len() as u16).to_le_bytes());
            pool.extend_from_slice(&1u16.to_le_bytes());
            data.extend_from_slice(s.as_bytes());
        }
        let words = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
        db.insert("!_StringPool".into(), pool);
        db.insert("!_StringData".into(), data);
        db.insert(
            "!CustomAction".into(),
            words(&[1, 2, 0x8033, 0x8001, 0, 0, 0, 0, 0, 0, 0, 0]),
        );
        db.insert(
            "!InstallExecuteSequence".into(),
            words(&[2, 1, 3, 0, 0, 0, 0x8002, 0x8001, 0x8003]),
        );
        assert_eq!(early(&db).unwrap(), ["First", "Second"]);
        for order in [0x8001, 0x8003] {
            db.insert(
                "!InstallExecuteSequence".into(),
                words(&[2, 1, 3, 0, 0, 0, order, 0x8001, 0x8003]),
            );
            assert!(early(&db).is_none());
        }
        db.insert(
            "!InstallExecuteSequence".into(),
            words(&[2, 1, 3, 0, 4, 0, 0x8002, 0x8001, 0x8003]),
        );
        assert!(early(&db).is_none());
    }
}
