//! WiX v4 NetFx. Without the matching framework there is no NGen work
//! to enqueue. Never treat arbitrary deferred DLL actions as optional.
use super::{long, options::Options, sequence, strings, word, Streams};
use alloc::collections::{BTreeMap, BTreeSet};

pub(super) const TABLE: &str = "!Wix4NetFxNativeImage";
const COMMIT: &str = "RollbackDisabled <> 1";
const EXECUTE: &str = "RollbackDisabled = 1";
const ACTIONS: [(&str, usize, &str, i16, &str); 5] = [
    ("Wix4NetFxScheduleNativeImage_X64", 1, "SchedNetFx", -1, ""),
    (
        "Wix4NetFxExecuteNativeImageCommitUninstall_X64",
        3649,
        "ExecNetFx",
        1,
        COMMIT,
    ),
    (
        "Wix4NetFxExecuteNativeImageUninstall_X64",
        3137,
        "ExecNetFx",
        2,
        EXECUTE,
    ),
    (
        "Wix4NetFxExecuteNativeImageCommitInstall_X64",
        3649,
        "ExecNetFx",
        3,
        COMMIT,
    ),
    (
        "Wix4NetFxExecuteNativeImageInstall_X64",
        3137,
        "ExecNetFx",
        4,
        EXECUTE,
    ),
];

pub(super) fn action(name: &str) -> bool {
    ACTIONS.iter().any(|a| a.0 == name)
}

fn actions(db: &Streams, pool: &[&str]) -> Option<()> {
    let custom = db.get("!CustomAction")?;
    // This WiX schedule requires the ExtendedType column.
    if super::action_width(db, pool)? != 12 {
        return None;
    }
    let n = custom.len() / 12;
    if n > 4096 || n * 12 != custom.len() {
        return None;
    }
    let steps = sequence::ordered_steps(db, pool)?;
    // WiX places scheduling immediately before InstallFiles and the four
    // executors immediately after MsiPublishAssemblies. Absolute sequence
    // numbers are chosen by the author of the package.
    let anchor = |name| steps.iter().find(|step| step.name == name).map(|s| s.order);
    let files = anchor("InstallFiles")?;
    let publish = anchor("MsiPublishAssemblies")?;
    if files <= 1 || publish <= files {
        return None;
    }
    for (name, kind, target, delta, condition) in ACTIONS {
        let order = (if delta < 0 { files } else { publish }).checked_add(delta)?;
        let step = steps.iter().find(|step| step.name == name)?;
        if step.order != order || step.condition != condition {
            return None;
        }
        let mut found = false;
        for i in 0..n {
            let text = |c: usize| pool.get(word(custom, 2 * (c * n + i))?).copied();
            if text(0)? != name {
                continue;
            }
            if found
                || word(custom, 2 * (n + i))? ^ 0x8000 != kind
                || text(2)? != "Wix4NetFxCA_X64"
                || text(3)? != target
                || long(custom, 8 * n + 4 * i)? != 0
            {
                return None;
            }
            found = true;
        }
        if !found {
            return None;
        }
    }
    Some(())
}

// Return requested local jobs in x86, x64 order. Only accept the supported
// no-dependencies form with no application or base directory overrides.
pub(super) fn requests(db: &Streams, options: &Options) -> Option<[usize; 2]> {
    let pool = strings(db)?;
    actions(db, &pool)?;
    let selection = sequence::with_options(db, options)?;
    let local = sequence::local_components(db, &pool, &selection)?;
    let components: BTreeMap<_, _> = selection.components.into_iter().collect();
    let table = db.get("!File")?;
    // This WiX schema uses a four-byte Sequence column.
    let n = table.len() / 20;
    if n > 16384 || n * 20 != table.len() {
        return None;
    }
    let mut files = BTreeMap::new();
    for i in 0..n {
        let file = *pool.get(word(table, 2 * i)?)?;
        let component = *pool.get(word(table, 2 * (n + i))?)?;
        if file.is_empty() || files.insert(file, component).is_some() {
            return None;
        }
    }
    let data = db.get(TABLE)?;
    let n = data.len() / 14;
    if !(1..=4096).contains(&n) || n * 14 != data.len() {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut jobs = [0, 0];
    for i in 0..n {
        let id = *pool.get(word(data, 2 * i)?)?;
        let file = *pool.get(word(data, 2 * (n + i))?)?;
        let priority = word(data, 2 * (2 * n + i))? ^ 0x8000;
        let flags = long(data, 6 * n + 4 * i)? ^ 0x80000000;
        if !sequence::identifier(id)
            || !seen.insert(id)
            || priority > 3
            || !matches!(flags, 10 | 18 | 26)
            || word(data, 10 * n + 2 * i)? != 0
            || word(data, 12 * n + 2 * i)? != 0
        {
            return None;
        }
        let component = *files.get(file)?;
        let condition = *components.get(component)?;
        if (*local.get(component)?)? && condition? {
            jobs[0] += usize::from(flags & 8 != 0);
            jobs[1] += usize::from(flags & 16 != 0);
        }
    }
    Some(jobs)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_action_bindings_required() {
        let mut pool = alloc::vec!["", "Wix4NetFxCA_X64"];
        let mut custom = alloc::vec![0u8; 60];
        let mut seq = alloc::vec![0u8; 42];
        let put = |bytes: &mut [u8], i: usize, v: usize| {
            bytes[i * 2..i * 2 + 2].copy_from_slice(&(v as u16).to_le_bytes());
        };
        for (i, (name, kind, target, order, cond)) in ACTIONS.into_iter().enumerate() {
            let id = pool.len();
            pool.extend([name, target, cond]);
            put(&mut custom, i, id);
            put(&mut custom, i + 5, kind ^ 0x8000);
            put(&mut custom, i + 10, 1);
            put(&mut custom, i + 15, id + 1);
            put(&mut seq, i, id);
            let order = if order < 0 {
                4000 + order
            } else {
                6250 + order
            };
            put(&mut seq, i + 7, id + 2);
            put(&mut seq, i + 14, order as usize ^ 0x8000);
        }
        put(&mut seq, 5, pool.len());
        put(&mut seq, 6, pool.len() + 1);
        pool.extend(["InstallFiles", "MsiPublishAssemblies"]);
        put(&mut seq, 19, 4000 ^ 0x8000);
        put(&mut seq, 20, 6250 ^ 0x8000);
        let db = Streams::from([
            ("!CustomAction".into(), custom),
            ("!InstallExecuteSequence".into(), seq),
        ]);
        assert_eq!(actions(&db, &pool), Some(()));
        let mut shifted = db.clone();
        let sequence = shifted.get_mut("!InstallExecuteSequence").unwrap();
        for (i, order) in [3899, 3951, 3952, 3953, 3954, 3900, 3950]
            .into_iter()
            .enumerate()
        {
            put(sequence, i + 14, order ^ 0x8000);
        }
        assert_eq!(actions(&shifted, &pool), Some(()));
        for (table, offset) in [
            ("!CustomAction", 10),
            ("!CustomAction", 20),
            ("!CustomAction", 32),
            ("!CustomAction", 59),
            ("!InstallExecuteSequence", 16),
            ("!InstallExecuteSequence", 28),
            ("!InstallExecuteSequence", 38),
        ] {
            let mut altered = db.clone();
            altered.get_mut(table).unwrap()[offset] ^= 1;
            assert_eq!(actions(&altered, &pool), None);
        }
    }

    #[test]
    #[ignore = "set WXE_TEST_LOCALIZATION_MSI to the German WiX 4 integration package"]
    fn localized_sequence_requires_empty_service_tables() {
        let bytes = std::fs::read(std::env::var("WXE_TEST_LOCALIZATION_MSI").unwrap()).unwrap();
        let mut db = super::super::compound::decode(&bytes).unwrap();
        let mut options = Options::parse("ADDLOCAL=ALL C2RINT=1").unwrap();
        options.search =
            Some(super::super::appsearch::query(&db, &options, |_, _, _| Ok(None)).unwrap());
        options.registry = true;
        options.immediate = true;
        options.deferred = true;
        assert_eq!(requests(&db, &options), Some([15, 15]));
        options.empty_native_schedule = true;
        let package = super::super::plan(&db, &options).unwrap();
        assert_eq!((package.files.len(), package.registry.len()), (19, 17));
        db.insert("!ServiceInstall".into(), alloc::vec![1]);
        assert!(super::super::plan(&db, &options).is_none());
    }

    #[test]
    #[ignore = "set WXE_TEST_INTEGRATION_MSI to the main Office integration package"]
    fn integration_package_plan() {
        let bytes = std::fs::read(std::env::var("WXE_TEST_INTEGRATION_MSI").unwrap()).unwrap();
        let db = super::super::compound::decode(&bytes).unwrap();
        // Two merge module aliases share the first sequence number.
        let early = super::super::schedule::early_for(&db, |_| Some(true)).unwrap();
        assert_eq!(early.len(), 3);
        assert!(early[2].starts_with("CheckOnTablet."));
        for (installed, files, values) in [(false, 71, 370), (true, 199, 12763)] {
            let mut options = Options::parse("C2RINT=1").unwrap();
            let search = super::super::appsearch::query(&db, &options, |_, key, _| {
                let found = installed && key.contains("ClickToRunStore");
                let path = "C:\\Office\0".encode_utf16().flat_map(u16::to_le_bytes);
                Ok(found.then(|| (1, path.collect())))
            });
            options.search = Some(search.unwrap());
            options.immediate = true;
            options.registry = true;
            options.deferred = true;
            assert_eq!(requests(&db, &options), Some([47, 47]));
            options.empty_native_schedule = true;
            let package = super::super::plan(&db, &options).unwrap();
            assert_eq!((package.files.len(), package.registry.len()), (files, values));
        }
    }

    #[test]
    #[ignore = "requires WiX 4 NetFx integration fixture"]
    fn native_image_selection() {
        let bytes = std::fs::read(std::env::var("WXE_TEST_NETFX_MSI").unwrap()).unwrap();
        let mut db = super::super::compound::decode(&bytes).unwrap();
        let opts = Options::parse("ADDLOCAL=VSTO,VSTOCLR35 ADVERTISE=VSTOCLR40").unwrap();
        assert_eq!(requests(&db, &opts), Some([47, 47]));
        let mut planned = opts;
        planned.empty_native_schedule = true;
        let d = sequence::with_options(&db, &planned).unwrap().deferred;
        assert_eq!(
            (d.execute, d.rollback, d.commit, d.inactive, d.unresolved),
            (1, 1, 0, 1, 4)
        );
        planned.search =
            Some(super::super::appsearch::query(&db, &planned, |_, _, _| Ok(None)).unwrap());
        let d = sequence::with_options(&db, &planned).unwrap().deferred;
        assert_eq!(
            (d.execute, d.rollback, d.commit, d.inactive, d.unresolved),
            (1, 1, 0, 5, 0)
        );
        planned.immediate = true;
        planned.deferred = true;
        let strict = sequence::cost(&db, &planned, true).unwrap();
        assert_eq!(strict.script.len(), 2);
        assert!(strict
            .aliases
            .values()
            .any(|id| *id == "ProgramFiles64Folder"));
        assert!(sequence::steps(
            &db,
            &super::super::strings(&db).unwrap(),
            &strict.assignments
        )
        .is_some());
        let opts = planned;
        let table = db.get_mut(TABLE).unwrap();
        table[2..4].copy_from_slice(&0u16.to_le_bytes());
        assert_eq!(requests(&db, &opts), None);
    }
}
