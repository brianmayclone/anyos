//! Metadata consumed by the live InstallShield custom actions. The worker
//! must never silently treat an unsupported extension as a passive table.
use super::{
    action_width, long, safe_leaf,
    sequence::{identifier, ordered_steps},
    word, Streams,
};
use alloc::collections::{BTreeMap, BTreeSet};

type Schema = &'static [(&'static str, usize)];
const TABLES: &[(&str, Schema)] = &[
    (
        "!ISSetupFile",
        &[
            ("ISSetupFile", 0x3d48),
            ("FileName", 0x1dff),
            ("Stream", 0x1900),
        ],
    ),
    (
        "!ISComponentExtended",
        &[
            ("Component_", 0x2d48),
            ("OS", 0x1104),
            ("Language", 0x1d00),
            ("FilterProperty", 0x1d48),
        ],
    ),
    (
        "!ISFeatureExtended",
        &[
            ("Feature_", 0x2d26),
            ("Installing", 0x1dff),
            ("Installed", 0x1d32),
            ("Uninstalling", 0x1dff),
            ("Uninstalled", 0x1dff),
            ("FTPLocation", 0x1d00),
            ("HTTPLocation", 0x1d00),
            ("Miscellaneous", 0x1d00),
        ],
    ),
    (
        "!ISSetupType",
        &[
            ("ISSetupType", 0x2d26),
            ("Description", 0x1fff),
            ("Display_Name", 0x1fff),
            ("Display", 0x0502),
        ],
    ),
    (
        "!ISSetupTypeFeatures",
        &[("ISSetupType_", 0x2d26), ("Feature_", 0x2d26)],
    ),
];

pub(super) fn table(key: &str) -> bool {
    TABLES.iter().any(|&(name, _)| name == key)
}

struct Rows<'a> {
    data: &'a [u8],
    n: usize,
}
impl<'a> Rows<'a> {
    fn new(db: &'a Streams, name: &str, width: usize) -> Option<Self> {
        let data = db.get(name).map_or(&[][..], |v| v.as_slice());
        let n = data.len() / width;
        (n * width == data.len() && n <= 65535).then_some(Self { data, n })
    }
    fn raw(&self, r: usize, c: usize) -> Option<usize> {
        word(self.data, 2 * (c * self.n + r))
    }
    fn text<'s>(&self, pool: &[&'s str], r: usize, c: usize) -> Option<&'s str> {
        pool.get(self.raw(r, c)?).copied()
    }
    fn keys<'s>(&self, pool: &[&'s str]) -> Option<BTreeSet<&'s str>> {
        let mut keys = BTreeSet::new();
        for r in 0..self.n {
            let id = self.text(pool, r, 0)?;
            (identifier(id) && keys.insert(id)).then_some(())?;
        }
        Some(keys)
    }
}

fn schema(columns: &Rows, pool: &[&str], name: &str, fields: Schema) -> Option<()> {
    let mut seen = 0;
    for r in 0..columns.n {
        if columns.text(pool, r, 0)? != &name[1..] {
            continue;
        }
        let i = (columns.raw(r, 1)? ^ 0x8000).checked_sub(1)?;
        let &(field, kind) = fields.get(i)?;
        if seen & (1 << i) != 0
            || columns.text(pool, r, 2)? != field
            || columns.raw(r, 3)? ^ 0x8000 != kind
        {
            return None;
        }
        seen |= 1 << i;
    }
    (seen == (1 << fields.len()) - 1).then_some(())
}

#[derive(Default)]
struct Actions {
    files: bool,
    bridge: bool,
    installing: bool,
    installed: bool,
}
impl Actions {
    fn check(&self, db: &Streams, pool: &[&str]) -> Option<()> {
        let steps = ordered_steps(db, pool)?;
        let order = |name: &str| {
            let step = steps.iter().find(|s| s.name == name)?;
            (step.condition.is_empty()
                && step.order > 0
                && steps.iter().filter(|s| s.order == step.order).count() == 1)
                .then_some(step.order)
        };
        let width = action_width(db, pool)?;
        let ca = Rows::new(db, "!CustomAction", width)?;
        let mut actions = BTreeMap::new();
        for r in 0..ca.n {
            let id = ca.text(pool, r, 0)?;
            actions.insert(id, r).is_none().then_some(())?;
        }
        let binaries = Rows::new(db, "!Binary", 4)?;
        let mut sources = BTreeSet::new();
        for r in 0..binaries.n {
            let source = binaries.text(pool, r, 0)?;
            if !sources.insert(source) || binaries.raw(r, 1)? != 1 {
                return None;
            }
        }
        let dll = |id: &str, kind: usize, source: &str, target: &str| {
            let r = *actions.get(id)?;
            if ca.raw(r, 1)? ^ 0x8000 != kind
                || ca.text(pool, r, 2)? != source
                || ca.text(pool, r, 3)? != target
                || !sources.contains(source)
                || (width == 12 && long(ca.data, 8 * ca.n + 4 * r)? != 0)
            {
                return None;
            }
            order(id)
        };
        let cost = order("CostInitialize")?;
        let mut start = 0;
        if self.bridge {
            let server = dll(
                "ISMsiServerStartup",
                193,
                "ISScriptBridge.dll",
                "MsiServerStartup",
            )?;
            start = dll("ISStartup", 1, "ISScriptBridge.dll", "StartUp")?;
            (server < start && start < cost).then_some(())?;
        }
        if self.files {
            let extract = dll(
                "ISSetupFilesExtract",
                257,
                "ISSetupFilesHelper",
                "SFStartupEx",
            )?;
            let cleanup = dll(
                "ISSetupFilesCleanup",
                257,
                "ISSetupFilesHelper",
                "SFCleanupEx",
            )?;
            (start < extract && extract < cost && order("InstallFinalize")? < cleanup)
                .then_some(())?;
        }
        if self.installing {
            let hook = dll(
                "OnFeaturesInstalling",
                3073,
                "ISScriptBridge.dll",
                "FeaturesInstalling",
            )?;
            (order("InstallInitialize")? < hook && hook < order("InstallFiles")?).then_some(())?;
        }
        if self.installed {
            let hook = dll(
                "OnFeaturesInstalled",
                3073,
                "ISScriptBridge.dll",
                "FeaturesInstalled",
            )?;
            (order("InstallFiles")? < hook && hook < order("InstallFinalize")?).then_some(())?;
        }
        Some(())
    }
}

fn scripted(db: &Streams, pool: &[&str]) -> Option<bool> {
    let binaries = Rows::new(db, "!Binary", 4)?;
    for r in 0..binaries.n {
        if binaries.text(pool, r, 0)? == "ISScriptBridge.dll" {
            return Some(true);
        }
    }
    Some(false)
}

pub(super) fn validate(db: &Streams, pool: &[&str]) -> Option<()> {
    let mut actions = Actions::default();
    let mut types = BTreeSet::new();
    for &(key, fields) in TABLES {
        if !db.get(key).is_some_and(|v| !v.is_empty()) {
            continue;
        }
        schema(&Rows::new(db, "!_Columns", 8)?, pool, key, fields)?;
        // OS occupies two physical words. All other columns occupy one.
        let rows = Rows::new(
            db,
            key,
            2 * (fields.len() + usize::from(key == "!ISComponentExtended")),
        )?;
        if rows.n > 4096 {
            return None;
        }
        // Component filters only take effect through the script engine.
        if key != "!ISSetupFile" && (key != "!ISComponentExtended" || scripted(db, pool)?) {
            actions.bridge = true;
        }
        if !matches!(key, "!ISSetupTypeFeatures" | "!ISSetupType") {
            rows.keys(pool)?;
        }
        match key {
            "!ISSetupFile" => {
                actions.files = true;
                let mut names = BTreeSet::new();
                for r in 0..rows.n {
                    let id = rows.text(pool, r, 0)?;
                    let name = rows.text(pool, r, 1)?;
                    let stream = alloc::format!("ISSetupFile.{id}");
                    if id.len() > 72
                        || !safe_leaf(name)
                        || !names.insert(name.to_ascii_lowercase())
                        || rows.raw(r, 2)? != 1
                        || db.get(&stream)?.is_empty()
                    {
                        return None;
                    }
                }
            }
            "!ISComponentExtended" => {
                let components = Rows::new(db, "!Component", 12)?.keys(pool)?;
                let mut filters = BTreeSet::new();
                for r in 0..rows.n {
                    let filter = rows.text(pool, r, 4)?;
                    // The authoring tool leaves rows of deleted components.
                    if (actions.bridge && !components.contains(rows.text(pool, r, 0)?))
                        || long(rows.data, 2 * rows.n + 4 * r)? != 0
                        || rows.raw(r, 3)? != 0
                        || filter.len() > 72
                        || !identifier(filter)
                        || (!filters.insert(filter) && actions.bridge)
                    {
                        return None;
                    }
                }
            }
            "!ISFeatureExtended" => {
                let features = Rows::new(db, "!Feature", 16)?.keys(pool)?;
                for r in 0..rows.n {
                    if !features.contains(rows.text(pool, r, 0)?) {
                        return None;
                    }
                    for c in 1..8 {
                        if rows.raw(r, c)? == 0 {
                            continue;
                        }
                        let handler = rows.text(pool, r, c)?;
                        if !identifier(handler) || (c == 2 && handler.len() > 50) {
                            return None;
                        }
                        match c {
                            1 => actions.installing = true,
                            2 => actions.installed = true,
                            _ => return None,
                        }
                    }
                }
            }
            "!ISSetupType" => {
                types = rows.keys(pool)?;
                if types.iter().any(|id| id.len() > 38) {
                    return None;
                }
                for r in 0..rows.n {
                    for c in 1..=2 {
                        let value = rows.text(pool, r, c)?;
                        if value.is_empty() || value.encode_utf16().count() > 255 {
                            return None;
                        }
                    }
                    if rows.raw(r, 3)? < 0x8000 {
                        return None;
                    }
                }
            }
            "!ISSetupTypeFeatures" => {
                let features = Rows::new(db, "!Feature", 16)?.keys(pool)?;
                let mut links = BTreeSet::new();
                for r in 0..rows.n {
                    let setup = rows.text(pool, r, 0)?;
                    let feature = rows.text(pool, r, 1)?;
                    if !types.contains(setup)
                        || !features.contains(feature)
                        || !links.insert((setup, feature))
                    {
                        return None;
                    }
                }
            }
            _ => return None,
        }
    }
    if actions.bridge || actions.files {
        actions.check(db, pool)?;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;
    fn words(values: &[u16]) -> Vec<u8> {
        values.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    #[test]
    fn setup_file_requires_exact_schema_stream_and_paired_actions() {
        let mut db = Streams::new();
        assert!(validate(&db, &[""]).is_some());
        assert!(!table("!ISUnknown"));
        let mut pool = alloc::vec![
            "",
            "ISSetupFile",
            "FileName",
            "Stream",
            "CustomAction",
            "Action",
            "Type",
            "Source",
            "Target",
            "Setup1",
            "extra.dll",
            "ISSetupFilesHelper",
            "ISSetupFilesExtract",
            "ISSetupFilesCleanup",
            "SFStartupEx",
            "SFCleanupEx",
            "CostInitialize",
            "InstallFinalize"
        ];
        db.insert(
            "!_Columns".into(),
            words(&[
                1, 1, 1, 4, 4, 4, 4, 0x8001, 0x8002, 0x8003, 0x8001, 0x8002, 0x8003, 0x8004, 1, 2,
                3, 5, 6, 7, 8, 0xbd48, 0x9dff, 0x9900, 0xad48, 0x8502, 0x9d48, 0x9dff,
            ]),
        );
        db.insert("!ISSetupFile".into(), words(&[9, 10, 1]));
        db.insert(
            "!CustomAction".into(),
            words(&[12, 13, 0x8101, 0x8101, 11, 11, 14, 15]),
        );
        db.insert("!Binary".into(), words(&[11, 1]));
        db.insert(
            "!InstallExecuteSequence".into(),
            words(&[12, 16, 17, 13, 0, 0, 0, 0, 0x8001, 0x8002, 0x8003, 0x8004]),
        );
        assert!(validate(&db, &pool).is_none());
        db.insert("ISSetupFile.Setup1".into(), alloc::vec![1]);
        assert!(validate(&db, &pool).is_some());
        pool[10] = "../extra.dll";
        assert!(validate(&db, &pool).is_none());
        pool[10] = "extra.dll";
        for (key, offset) in [
            ("!_Columns", 42),
            ("!InstallExecuteSequence", 22),
            ("!CustomAction", 4),
            ("!ISSetupFile", 4),
        ] {
            db.get_mut(key).unwrap()[offset] ^= 5;
            assert!(validate(&db, &pool).is_none(), "{key}");
            db.get_mut(key).unwrap()[offset] ^= 5;
        }
    }

    #[test]
    fn feature_hooks_must_bracket_install_files() {
        let mut db = Streams::new();
        let pool = [
            "",
            "ISMsiServerStartup",
            "ISStartup",
            "CostInitialize",
            "InstallInitialize",
            "OnFeaturesInstalling",
            "InstallFiles",
            "OnFeaturesInstalled",
            "InstallFinalize",
            "ISScriptBridge.dll",
            "MsiServerStartup",
            "StartUp",
            "FeaturesInstalling",
            "FeaturesInstalled",
        ];
        db.insert("!Binary".into(), words(&[9, 1]));
        // Without _Columns the test harness uses the five-column action format.
        db.insert(
            "!CustomAction".into(),
            words(&[
                1, 2, 5, 7, 0x80c1, 0x8001, 0x8c01, 0x8c01, 9, 9, 9, 9, 10, 11, 12, 13, 0, 0, 0, 0,
                0, 0, 0, 0,
            ]),
        );
        let hooks = Actions {
            bridge: true,
            files: false,
            installing: true,
            installed: true,
        };
        for (before, after, ok) in [
            (5, 7, true),
            (7, 5, false),
            (5, 6, false),
            (3, 7, false),
            (5, 9, false),
        ] {
            db.insert(
                "!InstallExecuteSequence".into(),
                words(&[
                    1,
                    2,
                    3,
                    4,
                    5,
                    6,
                    7,
                    8,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0x8001,
                    0x8002,
                    0x8003,
                    0x8004,
                    0x8000 + before,
                    0x8006,
                    0x8000 + after,
                    0x8008,
                ]),
            );
            assert_eq!(hooks.check(&db, &pool).is_some(), ok);
        }
    }

    #[test]
    #[ignore = "set WXE_IS_MSI to an InstallShield package containing all five extension tables"]
    fn streamed_installshield_metadata() {
        use std::io::{Read, Seek, SeekFrom};
        let mut file = std::fs::File::open(std::env::var("WXE_IS_MSI").unwrap()).unwrap();
        let mut db = super::super::compound::decode_metadata(
            file.metadata().unwrap().len() as usize,
            |at, out| {
                file.seek(SeekFrom::Start(at as u64)).ok()?;
                file.read_exact(out).ok()
            },
        )
        .unwrap();
        let valid = |db: &Streams| validate(db, &super::super::strings(db).unwrap()).is_some();
        assert!(valid(&db));
        for (key, width, col) in [
            ("!ISComponentExtended", 10, 1),
            ("!ISFeatureExtended", 16, 6),
            ("!ISSetupTypeFeatures", 4, 0),
            ("!ISSetupType", 8, 3),
            ("!ISSetupFile", 6, 2),
        ] {
            let offset = db[key].len() / width * 2 * col;
            let original = word(&db[key], offset).unwrap() as u16;
            db.get_mut(key).unwrap()[offset..offset + 2]
                .copy_from_slice(&(if original == 0 { 1u16 } else { 0 }).to_le_bytes());
            assert!(!valid(&db), "{key}");
            db.get_mut(key).unwrap()[offset..offset + 2].copy_from_slice(&original.to_le_bytes());
        }
    }
}
