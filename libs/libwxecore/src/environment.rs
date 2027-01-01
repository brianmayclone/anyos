//! The environment variables that the registry keeps for the machine and the
//! user. The launcher hands them to the first Windows process, as Explorer
//! does; the children of that process inherit them.
use crate::registry_store as store;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// The same directories that the kernel uses without a registry.
const PATH: &str = r"%SystemRoot%\System32;%SystemRoot%;C:\Program Files\Sysinternals;C:\Program Files\Microsoft\Edit";
/// The kernel takes up to 8 KiB for all variables together.
const MAX_VALUE: usize = 4095;
const MAX_NAME: usize = 56;

const MACHINE_KEY: &str = "800000026/KSYSTEM/KCurrentControlSet/KControl/KSession~0020Manager/KEnvironment";

fn user() -> String {
    let uid = anyos_std::process::getuid() as u32;
    format!("80000001-{uid:08X}/KEnvironment")
}

/// What Windows keeps for the machine: name, whether references in the value
/// are expanded, and the value.
const MACHINE: [(&str, bool, &str); 8] = [
    ("Path", true, PATH),
    ("windir", true, "%SystemRoot%"),
    ("ComSpec", true, r"%SystemRoot%\system32\cmd.exe"),
    ("OS", false, "Windows_NT"),
    ("PATHEXT", false, ".COM;.EXE;.BAT;.CMD;.VBS;.VBE;.JS;.JSE;.WSF;.WSH;.MSC"),
    ("PROCESSOR_ARCHITECTURE", false, "AMD64"),
    ("TEMP", true, r"%SystemRoot%\TEMP"),
    ("TMP", true, r"%SystemRoot%\TEMP"),
];
const USER: [(&str, bool, &str); 2] = [
    ("TEMP", true, r"%USERPROFILE%\AppData\Local\Temp"),
    ("TMP", true, r"%USERPROFILE%\AppData\Local\Temp"),
];

/// The kernel gives every process its own version of these, for example the
/// processor of a 32-bit program. Only a changed value replaces that.
fn given_by_kernel(name: &str, value: &str) -> bool {
    MACHINE[1..].iter().chain(&USER).any(|(n, _, v)| n.eq_ignore_ascii_case(name) && *v == value)
}

fn seed_key(drive: &str, key: &str, values: &[(&str, bool, &str)]) -> bool {
    let missing = |name: &str| !store::exists(drive, &format!("{key}/V{name}"));
    if !values.iter().any(|v| missing(v.0)) {
        return true;
    }
    store::create(drive, key) && values.iter().filter(|v| missing(v.0)).all(|(name, expandable, value)| {
        let mut record = (1 + *expandable as u32).to_le_bytes().to_vec();
        record.extend(value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        store::write(drive, &format!("{key}/V{name}"), &record)
    })
}

pub(crate) fn present(drive: &str) -> bool {
    MACHINE.iter().all(|v| store::exists(drive, &format!("{MACHINE_KEY}/V{}", v.0)))
}

pub(crate) fn seed(drive: &str) -> bool {
    seed_key(drive, MACHINE_KEY, &MACHINE)
}

/// The name of a value without its mark, see component() in registry.c.
fn name(file: &str) -> Option<String> {
    let mut parts = file.strip_prefix('V')?.split('~');
    let mut out = String::from(parts.next()?);
    for part in parts {
        let (code, rest) = part.split_at_checked(4)?;
        out.push(char::from_u32(u32::from_str_radix(code, 16).ok()?)?);
        out.push_str(rest);
    }
    (!out.is_empty() && out.len() <= MAX_NAME && !out.contains(['=', '\0'])).then_some(out)
}

/// The type and the text of a string value.
fn text(record: &[u8]) -> Option<(bool, String)> {
    let kind = u32::from_le_bytes(record.get(..4)?.try_into().ok()?);
    if !matches!(kind, 1 | 2) || record.len() > 2 * MAX_VALUE + 6 {
        return None;
    }
    let units = record[4..].chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]]));
    let units: Vec<u16> = units.take_while(|&c| c != 0).collect();
    Some((kind == 2, String::from_utf16(&units).ok()?))
}

/// Replace references to variables that are known, and leave others alone.
fn expand(value: &str, known: &[(String, String)]) -> String {
    let mut out = String::new();
    let mut rest = value;
    while let Some((before, after)) = rest.split_once('%') {
        out.push_str(before);
        let own = format!(r"C:\{}", crate::profile::folder().replace('/', r"\"));
        let (roaming, local) = (format!(r"{own}\AppData\Roaming"), format!(r"{own}\AppData\Local"));
        let found = after.split_once('%').and_then(|(name, tail)| {
            let fixed = [("SystemRoot", r"C:\Windows"), ("windir", r"C:\Windows"), ("SystemDrive", "C:"),
                ("ProgramData", r"C:\ProgramData"), ("USERPROFILE", own.as_str()),
                ("APPDATA", roaming.as_str()),
                ("LOCALAPPDATA", local.as_str())];
            let value = known.iter().map(|(n, v)| (n.as_str(), v.as_str())).chain(fixed)
                .find(|(n, _)| n.eq_ignore_ascii_case(name))?.1;
            Some((value, tail))
        });
        let Some((value, tail)) = found else {
            out.push('%');
            rest = after;
            continue;
        };
        out.push_str(value);
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// Variables of the user replace those of the machine, but both search paths
/// count, the one of the machine first.
fn merge(all: &mut Vec<(String, String)>, mut values: Vec<(String, bool, String)>) {
    // Plain values first, because the others can refer to them.
    values.sort_by_key(|v| v.1);
    for (name, expandable, value) in values {
        let value = if expandable { expand(&value, all) } else { value };
        if value.is_empty() || value.len() > MAX_VALUE {
            continue;
        }
        match all.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(&name)) {
            Some((_, old)) if name.eq_ignore_ascii_case("Path") && old.len() + value.len() < MAX_VALUE => {
                *old = format!("{};{value}", old.trim_end_matches(';'));
            }
            Some((_, old)) => *old = value,
            None => all.push((name, value)),
        }
    }
}

fn read(drive: &str, key: &str) -> Vec<(String, bool, String)> {
    store::values(drive, key)
        .iter()
        .filter_map(|entry| {
            let name = name(entry)?;
            let (expandable, value) = text(&store::read(drive, &format!("{key}/{entry}"))?)?;
            (!given_by_kernel(&name, &value)).then_some((name, expandable, value))
        })
        .collect()
}

/// The default must agree with child_nt_build in the kernel.
pub(crate) const DEFAULT_BUILD: &str = "19045";

pub(crate) fn select_build(build: &str) -> bool {
    const KEY: &str = "WXE_COMPAT_BUILD";
    // A caller may lack SETENV but already have the requested build.
    // Ask the kernel for changes: approved commands may set variables even
    // without CAP_SYSTEM. Never claim a change that the kernel denied.
    let effective = match anyos_std::env::value(KEY).as_deref() {
        Some("17763") => "17763",
        Some("19041") => "19041",
        _ => DEFAULT_BUILD,
    };
    effective == build || anyos_std::env::set(KEY, build) == 0
}

/// Hand the variables over, see `default_environment_entries` in the kernel.
/// What the command line sets has priority.
pub(crate) fn publish(drive: &str) {
    seed_key(drive, &user(), &USER);
    // Every account of Windows has this key. Setups for one user open it to
    // register their classes, and give up without it.
    store::create(drive, &format!("80000001-{:08X}/KSOFTWARE/KClasses", anyos_std::process::getuid() as u32));
    let mut all = Vec::new();
    merge(&mut all, read(drive, MACHINE_KEY));
    merge(&mut all, read(drive, &user()));
    let mut set = alloc::vec![0; 8192];
    // Without LISTENV we cannot tell which entries came from the caller.
    // Leave inherited WXE_ENV_* entries for the loader in that case.
    // LISTENV reports the required length, even when it could not copy
    // every entry. A partial list also cannot establish precedence.
    let len = anyos_std::env::list(&mut set) as usize;
    if len > set.len() {
        return;
    }
    let given = |name: &str| {
        set[..len].split(|&b| b == 0).filter_map(|e| core::str::from_utf8(e).ok()).any(|e| {
            e.strip_prefix("WXE_ENV_").and_then(|e| e.split_once('=')).is_some_and(|(n, _)| n.eq_ignore_ascii_case(name))
        })
    };
    for (name, value) in all.iter().filter(|(name, _)| !given(name)) {
        anyos_std::env::set(&format!("WXE_ENV_{name}"), value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_values_become_variables() {
        assert_eq!(name("VPath").as_deref(), Some("Path"));
        assert_eq!(name("VA~0020B").as_deref(), Some("A B"));
        for bad in ["KPath", "V", "VA~00", "VA~003DB"] {
            assert_eq!(name(bad), None, "{bad}");
        }
        let mut record = 2u32.to_le_bytes().to_vec();
        record.extend("%x%".encode_utf16().chain([0, 7]).flat_map(u16::to_le_bytes));
        assert_eq!(text(&record), Some((true, "%x%".into())));
        assert_eq!(text(&[4, 0, 0, 0, 1, 0, 0, 0]), None);

        assert!(given_by_kernel("temp", r"%SystemRoot%\TEMP") && !given_by_kernel("TEMP", r"D:\t"));
        assert!(!given_by_kernel("Path", PATH));
        let row = |n: &str, e, v: &str| (String::from(n), e, String::from(v));
        let mut all = Vec::new();
        merge(&mut all, vec![row("Path", true, r"%SystemRoot%;%ROOT%\bin;%none%;"), row("Root", false, r"D:\r")]);
        merge(&mut all, vec![row("PATH", false, r"C:\u"), row("root", false, "x")]);
        assert_eq!(all, [
            (String::from("Root"), String::from("x")),
            (String::from("Path"), String::from(r"C:\Windows;D:\r\bin;%none%;C:\u")),
        ]);
    }
}
