//! Immediate InstallScript actions around the deferred installation script.
//! The live PE client, never the planner, actually invokes the package DLLs.
use super::{action_width, long, sequence::ordered_steps, word, Streams};
use alloc::{vec, vec::Vec};

const BRIDGE: &str = "ISScriptBridge.dll";
const HOOKS: [(&str, usize, &str, &str); 4] = [
    ("OnGeneratingMSIScript", 1, BRIDGE, "GeneratingMSIScript"),
    ("OnGeneratedMSIScript", 1, BRIDGE, "GeneratedMSIScript"),
    ("ISRebootPatchHandler", 1, BRIDGE, "CheckRebootAndPatch"),
    (
        "ISSetupFilesCleanup",
        257,
        "ISSetupFilesHelper",
        "SFCleanupEx",
    ),
];

pub(super) fn hook(name: &str) -> bool {
    HOOKS.iter().any(|h| h.0 == name)
}

// Only empty standard actions may intervene after the last live property
// assignment. Do not silently skip a second property or directory change.
pub(super) fn gap(db: &Streams, pool: &[&str], cost: &str) -> Option<()> {
    let steps = ordered_steps(db, pool)?;
    let start = steps.iter().position(|s| s.name == cost)?;
    let end = steps.iter().position(|s| s.name == HOOKS[0].0)?;
    if db.get("!Upgrade").is_some_and(|t| !t.is_empty())
        || db.get("!ODBCDriver").is_some_and(|t| !t.is_empty())
    {
        return None;
    }
    for step in steps.get(start + 1..end)? {
        if !step.condition.is_empty()
            || !matches!(
                step.name,
                "SetODBCFolders"
                    | "MigrateFeatureStates"
                    | "InstallValidate"
                    | "RemoveExistingProducts"
            )
        {
            return None;
        }
    }
    Some(())
}

pub(super) fn callbacks<'a>(db: &Streams, pool: &[&'a str]) -> Option<[Vec<&'a str>; 2]> {
    let empty = [Vec::new(), Vec::new()];
    if !db.contains_key("!InstallExecuteSequence") {
        return Some(empty);
    }
    let steps = ordered_steps(db, pool)?;
    if !steps.iter().any(|s| HOOKS.iter().any(|h| s.name == h.0)) {
        return Some(empty);
    }
    if !steps.iter().any(|s| HOOKS[..3].iter().any(|h| s.name == h.0)) {
        // Setups without InstallScript only remove their extracted helpers.
        // installshield::validate has checked the entry point and its order.
        let step = steps.last().filter(|s| s.name == HOOKS[3].0 && s.condition.is_empty())?;
        return Some([Vec::new(), vec![step.name]]);
    }
    // A separate execution boundary could run the deferred script before
    // GeneratedMSIScript. This host supports one execution at InstallFinalize.
    if steps
        .iter()
        .any(|s| matches!(s.name, "InstallExecute" | "InstallExecuteAgain"))
    {
        return None;
    }
    let position = |name| {
        let i = steps.iter().position(|s| s.name == name)?;
        let step = &steps[i];
        (step.order > 0
            && step.condition.is_empty()
            && steps.iter().filter(|s| s.order == step.order).count() == 1)
            .then_some(i)
    };
    // InstallValidate is a planner boundary, not a live MsiDoActionW builtin.
    let validate = position("InstallValidate")?;
    let init = position("InstallInitialize")?;
    let files = position("InstallFiles")?;
    let end = position("InstallFinalize")?;
    let before = position(HOOKS[0].0)?;
    let generated = position(HOOKS[1].0)?;
    let reboot = position(HOOKS[2].0)?;
    let cleanup = position(HOOKS[3].0)?;
    if !(position("CostFinalize")? < validate
        && validate < before
        && before + 1 == init
        && init < files
        && files < generated
        && generated + 1 == end
        && end + 1 == reboot
        && reboot + 1 == cleanup
        && cleanup + 1 == steps.len())
    {
        return None;
    }

    let table = db.get("!CustomAction")?;
    let width = action_width(db, pool)?;
    let n = table.len() / width;
    let binary = db.get("!Binary")?;
    let b = binary.len() / 4;
    if n > 4096 || n * width != table.len() || b > 4096 || b * 4 != binary.len() {
        return None;
    }
    let mut seen = [false; 4];
    for r in 0..n {
        let name = *pool.get(word(table, 2 * r)?)?;
        let Some(i) = HOOKS.iter().position(|h| name == h.0) else {
            let kind = word(table, 2 * (n + r))? ^ 0x8000;
            if steps[init..generated].iter().any(|s| s.name == name)
                && !super::deferred::supported(kind)
            {
                return None;
            }
            if steps[validate..before].iter().any(|s| s.name == name) {
                return None;
            }
            continue;
        };
        let (_, kind, source, entry) = HOOKS[i];
        if seen[i]
            || word(table, 2 * (n + r))? ^ 0x8000 != kind
            || *pool.get(word(table, 2 * (2 * n + r))?)? != source
            || *pool.get(word(table, 2 * (3 * n + r))?)? != entry
            || (width == 12 && long(table, 8 * n + 4 * r)? != 0)
        {
            return None;
        }
        seen[i] = true;
    }
    if seen != [true; 4] {
        return None;
    }
    for source in [BRIDGE, HOOKS[3].2] {
        let mut found = false;
        for i in 0..b {
            if *pool.get(word(binary, i * 2)?)? == source {
                if found || word(binary, 2 * (b + i))? != 1 {
                    return None;
                }
                found = true;
            }
        }
        if !found {
            return None;
        }
    }
    Some([
        vec![steps[before].name, steps[generated].name],
        vec![steps[reboot].name, steps[cleanup].name],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn words(v: &[u16]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_le_bytes()).collect()
    }

    #[test]
    fn exact_boundaries_and_actions() {
        let pool = [
            "",
            "CostFinalize",
            "InstallValidate",
            "OnGeneratingMSIScript",
            "InstallInitialize",
            "InstallFiles",
            "OnGeneratedMSIScript",
            "InstallFinalize",
            "ISRebootPatchHandler",
            "ISSetupFilesCleanup",
            "ISScriptBridge.dll",
            "ISSetupFilesHelper",
            "GeneratingMSIScript",
            "GeneratedMSIScript",
            "CheckRebootAndPatch",
            "SFCleanupEx",
            "Other",
        ];
        let mut db = Streams::new();
        assert_eq!(callbacks(&db, &pool), Some([vec![], vec![]]));
        db.insert("!InstallExecuteSequence".into(), words(&[1, 0, 0x8001]));
        assert_eq!(callbacks(&db, &pool), Some([vec![], vec![]]));
        db.insert(
            "!InstallExecuteSequence".into(),
            words(&[
                1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x8001, 0x8002, 0x8003,
                0x8004, 0x8005, 0x8006, 0x8007, 0x8008, 0x8009,
            ]),
        );
        db.insert(
            "!CustomAction".into(),
            words(&[
                3, 6, 8, 9, 0x8001, 0x8001, 0x8001, 0x8101, 10, 10, 10, 11, 12, 13, 14, 15, 0, 0,
                0, 0, 0, 0, 0, 0,
            ]),
        );
        db.insert("!Binary".into(), words(&[10, 11, 1, 1]));
        assert_eq!(
            callbacks(&db, &pool),
            Some([vec![pool[3], pool[6]], vec![pool[8], pool[9]]])
        );
        for (table, at, value) in [
            ("!InstallExecuteSequence", 2, 16),      // partial set
            ("!InstallExecuteSequence", 11, 16),     // conditional callback
            ("!InstallExecuteSequence", 23, 0x8007), // tied with finalize
            ("!InstallExecuteSequence", 25, 0x800a), // reversed post callbacks
            ("!CustomAction", 0, 6),                 // duplicate declaration
            ("!CustomAction", 7, 0x8001),            // lost FirstSequence
            ("!CustomAction", 8, 11),                // wrong source
            ("!CustomAction", 12, 13),               // wrong export
            ("!CustomAction", 16, 1),                // extended type
            ("!Binary", 1, 10),                      // duplicate source
            ("!Binary", 2, 0),                       // absent object
        ] {
            let mut bad = db.clone();
            bad.get_mut(table).unwrap()[2 * at..2 * at + 2]
                .copy_from_slice(&(value as u16).to_le_bytes());
            assert!(callbacks(&bad, &pool).is_none(), "{table} {at}");
        }
    }

    #[test]
    #[ignore = "WXE_STREAM_MSI must be the trial MSI requiring InstallShield actions"]
    fn trial_script_callbacks() {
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
        let pool = super::super::strings(&db).unwrap();
        assert_eq!(gap(&db, &pool, "SetARPINSTALLLOCATION"), Some(()));
        assert_eq!(gap(&db, &pool, "CostFinalize"), None);
        assert_eq!(
            callbacks(&db, &pool),
            Some([
                vec!["OnGeneratingMSIScript", "OnGeneratedMSIScript"],
                vec!["ISRebootPatchHandler", "ISSetupFilesCleanup"],
            ])
        );
    }
}
