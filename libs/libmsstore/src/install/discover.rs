//! Read a snapshot of WXE applications for the Store install worker.
//! Shortcuts and registry keys are independent observations. A matching
//! caption never establishes ownership or permission to run a command.
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::fs;

use libshelllink as shell_link;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Entry {
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub bundle: String,
    pub target: String,
    pub uninstall: String,
    pub quiet: String,
    pub key: String,
}

pub(super) const DRIVE: &str = "/System/var/wxe/drive_c";
const MENU: &str = "AppData/Roaming/Microsoft/Windows/Start Menu/";
const LIMIT: usize = 4096;
const REG_ERROR: &str = "Cannot read Windows application registry";
const TOO_MANY: &str = "Too many Windows applications";

#[cfg(not(feature = "host"))]
pub(super) fn scan() -> Result<Vec<Entry>, &'static str> {
    use anyos_std::{process, user_dirs};
    let mut entries = Vec::new();
    let account = user_dirs::account();
    let user = account.as_ref().map(|a| a.name());
    bundles("/Applications", DRIVE, user, 0, &mut entries)?;
    if let Some(a) = account.as_ref() {
        let own = format!("{}/Applications", a.home());
        if directory(&own) {
            bundles(&own, DRIVE, user, 0, &mut entries)?;
        }
    }
    registry(
        process::getuid(),
        |op, path, cursor, buffer| {
            process::wxe_registry(&process::WxeRegistryCall::new(op, path, cursor, 0, buffer))
        },
        &mut entries,
    )?;
    Ok(entries)
}

#[cfg(feature = "host")]
pub(super) fn scan() -> Result<Vec<Entry>, &'static str> {
    Err("Windows application discovery requires anyOS")
}

pub(super) fn directory(path: &str) -> bool {
    let mut s = [0; 7];
    path.len() < 256 && fs::lstat(path, &mut s) == 0 && s[0] == 1 && s[2] & 1 == 0
}

pub(super) fn size(path: &str) -> Option<usize> {
    let mut s = [0; 7];
    (path.len() < 256 && fs::lstat(path, &mut s) == 0 && s[0] == 0 && s[2] & 1 == 0 && s[1] > 0)
        .then_some(s[1] as usize)
}

pub(super) fn read(path: &str, max: usize) -> Option<Vec<u8>> {
    let len = size(path).filter(|n| *n <= max)?;
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return None;
    }
    let mut bytes = vec![0; len + 1];
    let mut used = 0;
    while used <= len {
        let n = fs::read(fd, &mut bytes[used..]) as usize;
        if n == 0 {
            break;
        }
        if n > len - used {
            used = len + 1;
            break;
        }
        used += n;
    }
    fs::close(fd);
    bytes.truncate(len);
    (used == len).then_some(bytes)
}

fn clean(path: &str) -> bool {
    !path.contains([':', '"'])
        && !path.chars().any(char::is_control)
        && path
            .split(['/', '\\'])
            .all(|part| !matches!(part, "" | "." | ".."))
}

fn menu(link: &str, user: Option<&str>) -> bool {
    if !clean(link) || link.contains('\\') || !link.to_ascii_lowercase().ends_with(".lnk") {
        return false;
    }
    let below = link
        .strip_prefix("ProgramData/Microsoft/Windows/Start Menu/")
        .or_else(|| {
            let (owner, rest) = link.strip_prefix("Users/")?.split_once('/')?;
            if owner != "Default" && Some(owner) != user {
                return None;
            }
            rest.strip_prefix(MENU)
        });
    below.is_some_and(|p| {
        !p.contains('/')
            || p.strip_prefix("Programs/").is_some_and(|rest| {
                !rest
                    .split('/')
                    .next()
                    .unwrap_or("")
                    .eq_ignore_ascii_case("startup")
            })
    })
}

// WXE maps profile folders through the shared account directory rules.
fn executable(drive: &str, rest: &str) -> String {
    let path = format!("/{}", rest.replace('\\', "/"));
    #[cfg(not(feature = "host"))]
    {
        use anyos_std::user_dirs::{
            account,
            windows::{real, Place},
        };
        match account().and_then(|a| real(&path, &a)) {
            Some(Place::Real(p)) => return p,
            Some(Place::Drive(p)) => return format!("{drive}{p}"),
            None => {}
        }
    }
    format!("{drive}{path}")
}

fn bundle(path: &str, drive: &str, user: Option<&str>) -> Option<Entry> {
    let info = String::from_utf8(read(&format!("{path}/Info.conf"), 32768)?).ok()?;
    let field = |key| info.lines().find_map(|line| line.strip_prefix(key));
    let name = field("name=")?;
    let link = field("wxe_link=")?;
    if name.len() > 256
        || name.trim().is_empty()
        || field("exec=")? != "Launch"
        || !field("id=")?.starts_with("org.wxe.")
        || !menu(link, user)
    {
        return None;
    }
    size(&format!("{path}/Launch"))?;
    let target = shell_link::decode(&read(&format!("{drive}/{link}"), 65536)?)?.target;
    let rest = target
        .strip_prefix("C:\\")
        .or_else(|| target.strip_prefix("c:\\"))?;
    if !clean(rest) || !rest.to_ascii_lowercase().ends_with(".exe") {
        return None;
    }
    size(&executable(drive, rest))?;
    // The version in a generated bundle describes the launcher.
    Some(Entry {
        name: name.into(),
        bundle: path.into(),
        target,
        ..Entry::default()
    })
}

fn bundles(
    dir: &str,
    drive: &str,
    user: Option<&str>,
    depth: usize,
    out: &mut Vec<Entry>,
) -> Result<(), &'static str> {
    let entries = fs::read_dir(dir).map_err(|_| "Cannot read application directory")?;
    for entry in entries {
        if entry.file_type != 1 || entry.name.starts_with('.') || entry.name.contains('/') {
            continue;
        }
        let path = format!("{dir}/{}", entry.name);
        if !directory(&path) {
            continue;
        }
        if path.ends_with(".app") {
            if let Some(found) = bundle(&path, drive, user) {
                if out.len() >= LIMIT {
                    return Err(TOO_MANY);
                }
                out.push(found);
            }
        } else if depth < 8 {
            bundles(&path, drive, user, depth + 1, out)?;
        }
    }
    Ok(())
}

// WxeRegistryCall GET and KEYS. The cursor is the encoded key name returned
// by WXE, including its K prefix. Never expand REG_EXPAND_SZ in the Store.
const GET: u32 = 2;
const KEYS: u32 = 7;

fn string_value(record: &[u8]) -> Option<String> {
    let kind = u32::from_le_bytes(record.get(..4)?.try_into().ok()?);
    if !matches!(kind, 1 | 2) || record.len() % 2 != 0 {
        return None;
    }
    let mut units: Vec<_> = record[4..]
        .chunks_exact(2)
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
        .collect();
    while units.last() == Some(&0) {
        units.pop();
    }
    if units.contains(&0) {
        return None;
    }
    String::from_utf16(&units).ok()
}

fn registry(
    uid: u16,
    mut call: impl FnMut(u32, &str, &[u8], &mut [u8]) -> Result<u32, u32>,
    out: &mut Vec<Entry>,
) -> Result<(), &'static str> {
    let mut page = vec![0; 8192];
    let mut record = vec![0; 65540];
    let mut remaining = LIMIT;
    let mut budget = 4usize << 20; // Bound all returned registry strings together.
    for hive in [
        format!("80000001-{uid:08X}"),
        "800000026".into(),
        "800000023".into(),
    ] {
        let root = format!(r"{hive}\KSoftware\KMicrosoft\KWindows\KCurrentVersion\KUninstall");
        let mut after = String::new();
        loop {
            let count = match call(KEYS, &root, after.as_bytes(), &mut page) {
                Ok(n) => n,
                Err(2 | 3) if after.is_empty() => break,
                _ => return Err(REG_ERROR),
            };
            let mut at = 8;
            for _ in 0..count {
                if remaining == 0 {
                    return Err(TOO_MANY);
                }
                remaining -= 1;
                let head = page.get(at..at + 20).ok_or(REG_ERROR)?;
                let n = u32::from_le_bytes(head[16..].try_into().unwrap()) as usize;
                at += 20;
                let part = core::str::from_utf8(page.get(at..at + n).ok_or(REG_ERROR)?)
                    .map_err(|_| REG_ERROR)?;
                if !part.starts_with('K') || part.contains(['\\', '/']) || part == after {
                    return Err(REG_ERROR);
                }
                after = part.into();
                at = (at + n).next_multiple_of(4);
                let key = format!(r"{root}\{part}");
                let mut value =
                    |name: &str| match call(GET, &format!(r"{key}\V{name}"), &[], &mut record) {
                        Ok(n) => {
                            let raw = record.get(..n as usize).ok_or(REG_ERROR)?;
                            let text = string_value(raw).unwrap_or_default();
                            budget = budget.checked_sub(text.len()).ok_or(TOO_MANY)?;
                            Ok(text)
                        }
                        Err(2 | 3) => Ok(String::new()),
                        Err(_) => Err(REG_ERROR),
                    };
                let name = value("DisplayName")?;
                if name.len() > 256 || name.trim().is_empty() {
                    continue;
                }
                out.push(Entry {
                    name,
                    publisher: value("Publisher")?,
                    // Evidence only. Never run or parse an icon command line.
                    target: value("DisplayIcon")?,
                    version: value("DisplayVersion")?,
                    uninstall: value("UninstallString")?,
                    quiet: value("QuietUninstallString")?,
                    key,
                    ..Entry::default()
                });
            }
            if page[4] == 0 {
                break;
            }
            if count == 0 {
                return Err(REG_ERROR);
            }
        }
    }
    Ok(())
}

#[cfg(all(test, feature = "host"))]
#[path = "discover/tests.rs"]
mod tests;
