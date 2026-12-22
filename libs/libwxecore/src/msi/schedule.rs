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

type Actions<'a> = BTreeMap<&'a str, (usize, usize, usize)>;

fn index<'a>(db: &Streams, pool: &[&'a str], table: &[u8]) -> Option<Actions<'a>> {
    let width = super::action_width(db, pool)?;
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
        if !identifier(name) || actions.insert(name, (kind, extra, r)).is_some() {
            return None;
        }
    }
    Some(actions)
}

fn validate_dll(db: &Streams, pool: &[&str], table: &[u8], count: usize, row: usize) -> Option<()> {
    let source = *pool.get(word(table, 2 * (2 * count + row))?)?;
    let target = *pool.get(word(table, 2 * (3 * count + row))?)?;
    let binary = db.get("!Binary")?;
    if source.is_empty()
        || source.encode_utf16().count() >= 128
        || target.is_empty()
        || target.len() >= 256
        || !target.bytes().all(|b| b.is_ascii_graphic())
        || binary.len() % 4 != 0
        || binary.len() / 4 > 4096
    {
        return None;
    }
    let mut matches = 0;
    for i in 0..binary.len() / 4 {
        if *pool.get(word(binary, i * 2)?)? == source {
            matches += 1;
        }
    }
    if matches != 1 {
        return None;
    }
    Some(())
}

// A terminal callback belongs to one outcome, never to the ordinary
// prefix or deferred script. The PE host selects that outcome on exit.
pub(super) fn terminal(db: &Streams) -> Option<[Option<&str>; 4]> {
    let pool = strings(db)?;
    let steps = ordered_steps(db, &pool)?;
    terminals(db, &pool, &steps)
}

pub(super) fn terminals<'a>(
    db: &Streams,
    pool: &[&'a str],
    steps: &[super::sequence::Step<'a>],
) -> Option<[Option<&'a str>; 4]> {
    let mut result = [None; 4];
    if !steps.iter().any(|s| s.order <= 0) {
        return Some(result);
    }
    let table = db.get("!CustomAction")?;
    let actions = index(db, pool, table)?;
    for step in steps.iter().filter(|s| s.order <= 0) {
        if !(-4..=-1).contains(&step.order) || !step.condition.is_empty() {
            return None;
        }
        // MsiDoActionW dispatches these built-ins before consulting CustomAction.
        if matches!(
            step.name,
            "ResolveSource"
                | "CostInitialize"
                | "FileCost"
                | "CostFinalize"
                | "AppSearch"
                | "LaunchConditions"
                | "FindRelatedProducts"
                | "MigrateFeatureStates"
                | "IsolateComponents"
                | "ValidateProductID"
        ) {
            return None;
        }
        let slot = &mut result[(-step.order - 1) as usize];
        if slot.replace(step.name).is_some() {
            return None;
        }
        let &(1, 0, row) = actions.get(step.name)? else {
            return None;
        };
        validate_dll(db, pool, table, actions.len(), row)?;
    }
    Some(result)
}

#[cfg(test)]
pub(super) fn early(db: &Streams) -> Option<Vec<&str>> {
    early_for(db, |_| None)
}

pub(super) fn early_for(
    db: &Streams,
    fresh: impl FnOnce(&str) -> Option<bool>,
) -> Option<Vec<&str>> {
    let Some(table) = db.get("!CustomAction") else {
        return Some(Vec::new());
    };
    let pool = strings(db)?;
    let actions = index(db, &pool, table)?;
    let ordered = ordered_steps(db, &pool)?;
    let end = ordered
        .iter()
        .position(|s| s.name == "CostFinalize" && s.order > 0)?;
    let Some(last) = ordered[..end]
        .iter()
        .rposition(|s| s.order > 0 && matches!(actions.get(s.name), Some((1 | 193 | 257, 0, _))))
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
    let mut is_new = Some(fresh);
    for step in &ordered[..=last] {
        if step.order <= 0 {
            continue;
        }
        // Only resolve installation state against the local product cache.
        // Never infer it from a caller-supplied property.
        match step.condition.trim() {
            "0" => continue,
            "" | "1" => (),
            condition if condition.eq_ignore_ascii_case("Not Installed") => {
                if let Some(check) = is_new.take() {
                    let table = db.get("!Property")?;
                    let rows = table.len() / 4;
                    if table.len() != 4 * rows {
                        return None;
                    }
                    let mut code = None;
                    for row in 0..rows {
                        if *pool.get(word(table, 2 * row)?)? == "ProductCode" {
                            let value = *pool.get(word(table, 2 * (rows + row))?)?;
                            if !super::product_code(value) || code.replace(value).is_some() {
                                return None;
                            }
                        }
                    }
                    if !check(code?)? {
                        return None;
                    }
                }
            }
            _ => return None,
        }
        let empty = |key: &str| db.get(key).is_none_or(|t| t.is_empty());
        match (step.name, actions.get(step.name)) {
            ("FindRelatedProducts", None) if empty("!Upgrade") => (),
            ("LaunchConditions", None) if empty("!LaunchCondition") => (),
            ("AppSearch", None) => plan.push(step.name),
            // MsiInstallProduct starts a fresh execute-only session. Each
            // FirstSequence action occurs once in this ordered sequence.
            (_, Some((51, 0, _))) => plan.push(step.name),
            (_, Some(&(1 | 193 | 257, 0, row))) => {
                // Check the whole prefix before starting an asynchronous
                // server. The PE host resolves the actual export at load time.
                validate_dll(db, &pool, table, actions.len(), row)?;
                plan.push(step.name);
            }
            _ => return None,
        }
    }
    (plan.len() <= 128).then_some(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terminal_callbacks_are_distinct_unconditional_dll_actions() {
        let mut db = Streams::new();
        let mut pool = vec![0; 4];
        let mut data = Vec::new();
        for s in [
            "Success",
            "Cancel",
            "Fatal",
            "Suspend",
            "CostFinalize",
            "Bridge",
            "CleanUp",
            "AppSearch",
        ] {
            pool.extend_from_slice(&(s.len() as u16).to_le_bytes());
            pool.extend_from_slice(&1u16.to_le_bytes());
            data.extend_from_slice(s.as_bytes());
        }
        let words = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
        db.insert("!_StringPool".into(), pool);
        db.insert("!_StringData".into(), data);
        db.insert("!Binary".into(), words(&[6, 0]));
        db.insert(
            "!CustomAction".into(),
            words(&[
                1, 2, 3, 4, 0x8001, 0x8001, 0x8001, 0x8001, 6, 6, 6, 6, 7, 7, 7, 7, 0, 0, 0, 0, 0,
                0, 0, 0,
            ]),
        );
        db.insert(
            "!InstallExecuteSequence".into(),
            words(&[
                3, 1, 2, 4, 5, 0, 0, 0, 0, 0, 0x7ffd, 0x7fff, 0x7ffe, 0x7ffc, 0x8001,
            ]),
        );
        assert_eq!(
            terminal(&db).unwrap(),
            [
                Some("Success"),
                Some("Cancel"),
                Some("Fatal"),
                Some("Suspend")
            ]
        );
        assert!(early(&db).unwrap().is_empty());
        let mut shadow = db.clone();
        for table in ["!InstallExecuteSequence", "!CustomAction"] {
            shadow.get_mut(table).unwrap()[..2].copy_from_slice(&8u16.to_le_bytes());
        }
        assert!(terminal(&shadow).is_none());
        for (table, offset, value) in [
            ("!InstallExecuteSequence", 10, 0x7fff), // duplicate outcome
            ("!InstallExecuteSequence", 10, 0x7ffb), // -5
            ("!InstallExecuteSequence", 10, 0x8000), // zero
            ("!InstallExecuteSequence", 5, 1),       // condition
            ("!CustomAction", 4, 0x80c1),            // asynchronous
            ("!CustomAction", 4, 0x8101),            // FirstSequence
            ("!CustomAction", 4, 0x8033),            // property
            ("!CustomAction", 16, 1),                // extended type
            ("!CustomAction", 12, 0),                // missing export
            ("!Binary", 0, 1),                       // missing source
        ] {
            let mut bad = db.clone();
            bad.get_mut(table).unwrap()[2 * offset..2 * offset + 2]
                .copy_from_slice(&(value as u16).to_le_bytes());
            assert!(terminal(&bad).is_none(), "{table} {offset} {value}");
        }
    }

    #[test]
    #[ignore = "WXE_STREAM_MSI must be the trial MSI requiring InstallShield actions"]
    fn trial_cleanup_is_separate_from_startup() {
        use std::io::{Read, Seek, SeekFrom};
        let mut file = std::fs::File::open(std::env::var("WXE_STREAM_MSI").unwrap()).unwrap();
        let db = super::super::compound::decode_metadata(
            file.metadata().unwrap().len() as usize,
            |offset, buf| {
                file.seek(SeekFrom::Start(offset as u64)).ok()?;
                file.read_exact(buf).ok()
            },
        )
        .unwrap();
        assert_eq!(
            terminal(&db).unwrap(),
            [
                Some("ISCleanUpSuccess"),
                Some("ISCleanUpUserTerminate"),
                Some("ISCleanUpFatalExit"),
                Some("ISCleanUpSuspend"),
            ]
        );
        let prefix = early_for(&db, |_| Some(true)).unwrap();
        assert!(prefix.contains(&"ISMsiServerStartup"));
        assert!(!prefix.iter().any(|a| a.starts_with("ISCleanUp")));
    }

    #[test]
    fn preflight_rejects_an_unsupported_predecessor() {
        let mut db = Streams::new();
        let mut pool = vec![0; 4];
        let mut data = Vec::new();
        let code = "{11111111-2222-3333-4444-555555555555}";
        for s in [
            "First",
            "Second",
            "CostFinalize",
            "UnknownCondition",
            "ProductCode",
            code,
            "NOT Installed",
        ] {
            pool.extend_from_slice(&(s.len() as u16).to_le_bytes());
            pool.extend_from_slice(&1u16.to_le_bytes());
            data.extend_from_slice(s.as_bytes());
        }
        let words = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
        db.insert("!_StringPool".into(), pool);
        db.insert("!_StringData".into(), data);
        db.insert("!Binary".into(), words(&[1, 0]));
        db.insert(
            "!CustomAction".into(),
            words(&[1, 2, 0x8033, 0x8001, 0, 1, 0, 2, 0, 0, 0, 0]),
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
        db.insert("!Property".into(), words(&[5, 6]));
        db.insert(
            "!CustomAction".into(),
            words(&[1, 2, 0x80c1, 0x8101, 1, 1, 1, 2, 0, 0, 0, 0]),
        );
        db.insert(
            "!InstallExecuteSequence".into(),
            words(&[2, 1, 3, 7, 0, 0, 0x8002, 0x8001, 0x8003]),
        );
        // A later condition must be settled before dispatching the server.
        assert!(early_for(&db, |_| None).is_none());
        assert!(early_for(&db, |_| Some(false)).is_none());
        assert_eq!(
            early_for(&db, |id| Some(id == code)).unwrap(),
            ["First", "Second"]
        );
        db.get_mut("!CustomAction").unwrap()[10] = 2;
        assert!(early_for(&db, |_| Some(true)).is_none());
        db.get_mut("!CustomAction").unwrap()[10] = 1;
        // Async without Continue requires waiting for a return code.
        db.get_mut("!CustomAction").unwrap()[4] = 0x81;
        assert!(early_for(&db, |_| Some(true)).is_none());
    }
}
