//! Service and permission rows are owned by components. Only an unambiguous,
//! inactive owner can make a row irrelevant to a fresh file transaction.
//! Demand-start service registration participates in the registry transaction.
//! A removal stops the services of the product. Starting or stopping a service
//! during installation and changing ACLs remain unsupported.
use super::{long, registry::Value, sequence::identifier, word, ComponentPaths, Streams, REG_KEY};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};

struct Service<'a> {
    owner: &'a str,
    name: &'a str,
    title: &'a str,
    description: &'a str,
    error: u32,
}

fn registrations<'a>(
    db: &Streams,
    pool: &[&'a str],
    active: impl Fn(&str) -> Option<bool>,
) -> Option<Vec<Service<'a>>> {
    let rows = db
        .get("!ServiceInstall")
        .map(Vec::as_slice)
        .unwrap_or_default();
    let n = rows.len() / 32;
    if n > 4096 || rows.len() != n * 32 {
        return None;
    }
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut result = Vec::new();
    for r in 0..n {
        // MSI stores whole columns consecutively. ServiceType, StartType
        // and ErrorControl are biased 32-bit integers, not string indices.
        let text = |offset: usize| pool.get(word(rows, offset * n + 2 * r)?).copied();
        let number = |offset: usize| Some((long(rows, offset * n + 4 * r)? ^ 0x80000000) as u32);
        let owner = text(28)?;
        if !active(owner)? {
            continue;
        }
        let id = text(0)?;
        let name = text(2)?;
        let title = text(4)?;
        let description = text(30)?;
        let error = number(14)?;
        if !identifier(id)
            || !ids.insert(id)
            || !identifier(name)
            || matches!(name, "." | "..")
            || !names.insert(name.to_ascii_uppercase())
            || number(6)? != 16 // SERVICE_WIN32_OWN_PROCESS
            || number(10)? != 3 // SERVICE_DEMAND_START
            || error > 3
            || !text(18)?.is_empty()
            || !text(20)?.is_empty()
            || !(text(22)?.is_empty() || text(22)?.eq_ignore_ascii_case("LocalSystem"))
            || !text(24)?.is_empty()
            || !text(26)?.is_empty()
            || [title, description].iter().any(|s| {
                s.contains(['[', ']', '\0']) || s.encode_utf16().count() > 255
            })
        {
            return None;
        }
        result.push(Service {
            owner,
            name,
            title,
            description,
            error,
        });
    }
    Some(result)
}

/// Extended settings of the services that an active component installs, as
/// values of their keys: the kind of service SID and the required privileges.
fn settings(
    db: &Streams,
    pool: &[&str],
    names: &BTreeMap<&str, &str>,
    active: impl Fn(&str) -> Option<bool>,
) -> Option<Vec<(String, &'static str, u32, Vec<u8>)>> {
    // Key, Name, Event, ConfigType with four bytes, Argument, Component_.
    let rows = db.get("!MsiServiceConfig").map(Vec::as_slice).unwrap_or_default();
    let n = rows.len() / 14;
    if n > 4096 || rows.len() != n * 14 {
        return None;
    }
    let mut result: Vec<(String, &'static str, u32, Vec<u8>)> = Vec::new();
    for r in 0..n {
        let text = |offset: usize| pool.get(word(rows, offset * n + 2 * r)?).copied();
        let owner = text(12)?;
        if !active(owner)? {
            continue;
        }
        let (name, event, argument) = (text(2)?, word(rows, 4 * n + 2 * r)? ^ 0x8000, text(10)?);
        // Only settings that take effect with the installation of the service.
        if names.get(name) != Some(&owner) || event != 1 {
            return None;
        }
        let (value, kind, data) = match long(rows, 6 * n + 4 * r)? ^ 0x80000000 {
            5 => {
                let sid: u32 = argument.parse().ok().filter(|v| matches!(v, 0 | 1 | 3))?;
                ("ServiceSidType", 4, sid.to_le_bytes().to_vec())
            }
            6 => {
                let mut list = Vec::new();
                for privilege in argument.split("[~]") {
                    if !privilege.starts_with("Se")
                        || privilege.len() > 64
                        || !privilege.bytes().all(|b| b.is_ascii_alphabetic())
                    {
                        return None;
                    }
                    list.extend(privilege.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
                }
                list.extend([0, 0]);
                ("RequiredPrivileges", 7, list)
            }
            _ => return None,
        };
        if result.iter().any(|s| s.0 == name && s.1 == value) {
            return None;
        }
        result.push((name.into(), value, kind, data));
    }
    Some(result)
}

/// Services that a removal of the package has to stop.
pub(super) fn stopped(db: &Streams, pool: &[&str], paths: &ComponentPaths) -> Option<Vec<String>> {
    let rows = db.get("!ServiceControl").map(Vec::as_slice).unwrap_or_default();
    let n = rows.len() / 12;
    let mut names: Vec<String> = Vec::new();
    for r in 0..n {
        let name = *pool.get(word(rows, 2 * (n + r))?)?;
        let owner = *pool.get(word(rows, 2 * (5 * n + r))?)?;
        if paths.get(owner)?.2
            && (word(rows, 2 * (2 * n + r))? ^ 0x8000) & 0x20 != 0
            && !names.iter().any(|known| known == name)
        {
            names.push(name.into());
        }
    }
    Some(names)
}

/// The caller checks InstallServices sequencing and machine scope. Only
/// register the installed key file of an active component. Never run it.
pub(super) fn services(
    db: &Streams,
    pool: &[&str],
    paths: &ComponentPaths,
    installed: &BTreeMap<&str, String>,
    install_services: bool,
    configure: bool,
) -> Option<Vec<Value>> {
    let mut values = Vec::new();
    let services = registrations(db, pool, |id| Some(paths.get(id)?.2))?;
    let names = services.iter().map(|s| (s.name, s.owner)).collect();
    let settings = settings(db, pool, &names, |id| Some(paths.get(id)?.2))?;
    if !settings.is_empty() && !configure {
        return None;
    }
    for s in services {
        let (_, file, _, flags) = paths.get(s.owner)?;
        if !install_services || flags & REG_KEY != 0 || file.is_empty() {
            return None;
        }
        let image = installed.get(file)?;
        if !image.starts_with("C:\\")
            || image.len() > 255
            || !image.to_ascii_lowercase().ends_with(".exe")
            || image.contains(['"', '%', '\0', '\r', '\n'])
            || image.split('\\').any(|p| matches!(p, "" | "." | ".."))
        {
            return None;
        }
        let key = format!(r"SYSTEM\CurrentControlSet\Services\{}", s.name);
        let mut write = |name: &str, kind, data| {
            values.push(Value {
                root: 18,
                key: key.clone(),
                name: name.into(),
                kind,
                data,
            });
        };
        let string = |s: &str| {
            s.encode_utf16()
                .chain(core::iter::once(0))
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>()
        };
        write("ImagePath", 2, string(&format!("\"{image}\"")));
        write(
            "DisplayName",
            1,
            string(if s.title.is_empty() { s.name } else { s.title }),
        );
        write("ObjectName", 1, string("LocalSystem"));
        if !s.description.is_empty() {
            write("Description", 1, string(s.description));
        }
        write("Start", 4, 3u32.to_le_bytes().to_vec());
        write("ErrorControl", 4, s.error.to_le_bytes().to_vec());
        for (_, value, kind, data) in settings.iter().filter(|v| v.0 == s.name) {
            write(value, *kind, data.clone());
        }
        // OpenServiceW checks Type. Publish it last, as in services.c.
        write("Type", 4, 16u32.to_le_bytes().to_vec());
    }
    Some(values)
}

pub(super) fn inactive(
    db: &Streams,
    pool: &[&str],
    states: &BTreeMap<&str, Option<bool>>,
) -> Option<()> {
    let services = registrations(db, pool, |id| *states.get(id)?)?;
    let names: BTreeMap<_, _> = services.iter().map(|s| (s.name, s.owner)).collect();
    settings(db, pool, &names, |id| *states.get(id)?)?;
    for (name, width, offset) in [("!ServiceControl", 12, 10), ("!Wix4SecureObject", 18, 16)] {
        let Some(rows) = db.get(name) else { continue };
        let n = rows.len() / width;
        if rows.len() != n * width || n > 4096 {
            return None;
        }
        for r in 0..n {
            let id = *pool.get(word(rows, offset * n + 2 * r)?)?;
            // Stop and delete the package's own service with its removal.
            let own = name == "!ServiceControl"
                && names.get(*pool.get(word(rows, 2 * n + 2 * r)?)?) == Some(&id)
                && (word(rows, 4 * n + 2 * r)? ^ 0x8000) & !0xa0 == 0;
            if !own && states.get(id) != Some(&Some(false)) {
                return None;
            }
        }
    }
    let Some(rows) = db.get("!LockPermissions") else {
        return Some(());
    };
    let n = rows.len() / 12;
    if rows.len() != n * 12 || n > 4096 {
        return None;
    }
    let folders = db.get("!CreateFolder")?;
    let count = folders.len() / 4;
    if folders.len() != count * 4 || count > 4096 {
        return None;
    }
    // The drive has no access control lists. As on every such volume, the
    // folder is created without the listed permissions; the worker says so.
    let mut created = BTreeSet::new();
    for i in 0..count {
        let dir = *pool.get(word(folders, 2 * i)?)?;
        states.get(*pool.get(word(folders, 2 * (count + i))?)?)?;
        created.insert(dir);
    }
    for i in 0..n {
        let dir = *pool.get(word(rows, 2 * i)?)?;
        if *pool.get(word(rows, 2 * (n + i))?)? != "CreateFolder"
            || !created.contains(dir)
        {
            return None;
        }
    }
    Some(())
}

// A WiX scheduler with no participating components generates an empty
// execution script. Do not infer this from an action name alone.
pub(super) fn empty_scheduler(
    db: &Streams,
    name: &str,
    kind: usize,
    source: &str,
    target: &str,
) -> bool {
    kind == 1
        && source == "Wix4UtilCA_X64"
        && db.get("!Wix4SecureObject").is_some_and(|t| !t.is_empty())
        && matches!(
            (name, target),
            ("Wix4SchedSecureObjects_X64", "SchedSecureObjects")
                | (
                    "Wix4SchedSecureObjectsRollback_X64",
                    "SchedSecureObjectsRollback"
                )
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service() -> Vec<u8> {
        let mut row = alloc::vec![0; 32];
        for (off, value) in [(0, 1u16), (2, 2), (4, 3), (28, 4), (30, 5)] {
            row[off..off + 2].copy_from_slice(&value.to_le_bytes());
        }
        for (off, value) in [(6, 16u32), (10, 3), (14, 0)] {
            row[off..off + 4].copy_from_slice(&(value ^ 0x80000000).to_le_bytes());
        }
        row
    }

    const POOL: [&str; 6] = ["", "Engine", "Helper", "Engine Helper", "Owner", "Support"];

    #[test]
    fn demand_service_registers_the_quoted_key_file_only_when_scheduled() {
        let db = Streams::from([("!ServiceInstall".into(), service())]);
        let mut paths = ComponentPaths::from([("Owner", (String::new(), "File", true, 0))]);
        let exe = r"C:\Program Files (x86)\Tools\example.exe";
        let files = BTreeMap::from([("File", exe.into())]);
        assert!(services(&db, &POOL, &paths, &files, false, false).is_none());
        assert!(services(&db, &POOL, &paths, &BTreeMap::new(), true, false).is_none());
        let values = services(&db, &POOL, &paths, &files, true, false).unwrap();
        assert_eq!(values.len(), 7);
        assert!(values
            .iter()
            .all(|v| v.root == 18 && v.key == r"SYSTEM\CurrentControlSet\Services\Helper"));
        assert_eq!(values[0].name, "ImagePath");
        assert_eq!(values[0].kind, 2);
        assert_eq!(
            values[0].data,
            format!("\"{exe}\"\0")
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>()
        );
        assert_eq!(values[4].data, 3u32.to_le_bytes());
        assert_eq!(values[5].data, 0u32.to_le_bytes());
        assert_eq!(values[6].name, "Type");
        assert_eq!(values[6].data, 16u32.to_le_bytes());
        paths.get_mut("Owner").unwrap().3 = REG_KEY;
        assert!(services(&db, &POOL, &paths, &files, true, false).is_none());
        paths.get_mut("Owner").unwrap().2 = false;
        assert!(services(&db, &POOL, &paths, &files, false, false)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn unsupported_service_rows_stop_active_components_before_publication() {
        let states = BTreeMap::from([("Owner", Some(true))]);
        let mut db = Streams::from([("!ServiceInstall".into(), service())]);
        assert!(inactive(&db, &POOL, &states).is_some());
        for off in [6, 10, 14, 18, 20, 22, 24, 26] {
            let mut row = service();
            row[off] = 5;
            db.insert("!ServiceInstall".into(), row);
            assert!(inactive(&db, &POOL, &states).is_none(), "offset {off}");
        }
        let mut malformed = service();
        malformed.pop();
        db.insert("!ServiceInstall".into(), malformed);
        assert!(inactive(&db, &POOL, &states).is_none());
        let row = service();
        let duplicate = [0, 2, 4, 6, 10, 14, 18, 20, 22, 24, 26, 28, 30, 32]
            .windows(2)
            .flat_map(|pair| row[pair[0]..pair[1]].repeat(2))
            .collect();
        db.insert("!ServiceInstall".into(), duplicate);
        assert!(inactive(&db, &POOL, &states).is_none());
    }

    #[test]
    fn require_inactive_owner_for_each_resource() {
        let pool = ["", "Owner", "Folder", "CreateFolder", "Other"];
        let mut db = Streams::new();
        let mut states = BTreeMap::from([("Owner", Some(false))]);
        for (k, width, offset) in [
            ("!ServiceInstall", 32, 28),
            ("!ServiceControl", 12, 10),
            ("!Wix4SecureObject", 18, 16),
        ] {
            let mut rows = alloc::vec![0;2*width];
            rows[2 * offset] = 1;
            rows[2 * offset + 2] = 4;
            db.insert(k.into(), rows);
            for enabled in [Some(true), None, Some(false)] {
                states.insert("Other", enabled);
                assert_eq!(
                    inactive(&db, &pool, &states).is_some(),
                    enabled == Some(false)
                );
            }
        }
        let mut lock = alloc::vec![0;12];
        lock[0] = 2;
        lock[2] = 3;
        db.insert("!LockPermissions".into(), lock);
        db.insert("!CreateFolder".into(), alloc::vec![2, 0, 2, 0, 1, 0, 4, 0]);
        assert!(inactive(&db, &pool, &states).is_some());
        db.remove("!Wix4SecureObject");
        db.remove("!ServiceInstall");
        db.remove("!ServiceControl");
        // The folder of an installed component, without its permissions
        states.insert("Other", Some(true));
        assert!(inactive(&db, &pool, &states).is_some());
        // A folder that the package does not create
        db.insert("!CreateFolder".into(), alloc::vec![1, 0, 4, 0]);
        assert!(inactive(&db, &pool, &states).is_none());
    }
}
