//! Type 51 folder references are WXE logical properties. They never refer
//! to the host environment, raw package paths or caller-provided paths.
use alloc::{collections::BTreeMap, string::String, vec::Vec};

pub(super) type Aliases<'a> = BTreeMap<&'a str, &'static str>;

/// Destinations selected by the caller, as slash-separated paths below C:.
/// Only existing Directory identifiers can have one.
pub(super) type Overrides<'a> = BTreeMap<&'a str, String>;

/// Accept an absolute guest directory on C:. Every component has to satisfy
/// the same rules as a target name in the package.
pub(super) fn guest_path(value: &str) -> Option<String> {
    let tail = value
        .strip_prefix("C:")
        .or_else(|| value.strip_prefix("c:"))?
        .strip_prefix('\\')?;
    let tail = tail.strip_suffix('\\').unwrap_or(tail);
    if tail.is_empty() {
        return Some(String::new());
    }
    (tail.len() < 200 && tail.split('\\').all(super::safe)).then(|| tail.replace('\\', "/"))
}

/// Accept the directory on C: that the package was opened from. It is only read
/// with the rights of the caller, so every valid Windows name is possible.
pub(super) fn source_path(value: &str) -> Option<String> {
    let tail = value.strip_prefix("C:").or_else(|| value.strip_prefix("c:"))?.strip_prefix('\\')?;
    let tail = tail.strip_suffix('\\').unwrap_or(tail);
    let valid = |name: &str| {
        !name.is_empty()
            && name.encode_utf16().count() <= 255
            && !name.ends_with(['.', ' '])
            && !name.chars().any(|c| c < ' ' || "<>:\"/|?*".contains(c))
    };
    (tail.is_empty() || tail.split('\\').all(valid)).then(|| tail.replace('\\', "/"))
}

/// Read the overrides from properties. A value with an unusable path makes
/// the whole selection invalid instead of falling back to the default.
pub(super) fn overrides<'a>(
    db: &super::Streams,
    pool: &[&'a str],
    values: &BTreeMap<String, String>,
) -> Option<Overrides<'a>> {
    let mut result = Overrides::new();
    let Some(table) = db.get("!Directory") else {
        return Some(result);
    };
    for row in 0..table.len() / 6 {
        let id = *pool.get(super::word(table, 2 * row)?)?;
        // Standard folders always follow the virtual shell namespace.
        if canonical(id).is_some() {
            continue;
        }
        if let Some(value) = values.get(id).filter(|v| !v.is_empty()) {
            result.insert(id, guest_path(value)?);
        }
    }
    Some(result)
}

/// The directories of the package that a search has found on this drive.
pub(super) fn found<'a, 'v>(
    db: &super::Streams,
    pool: &[&'a str],
    values: &'v BTreeMap<String, Option<String>>,
) -> Option<Vec<(&'a str, &'v str)>> {
    let mut result = Vec::new();
    let table = db.get("!Directory").map_or(&[][..], |t| &t[..]);
    for row in 0..table.len() / 6 {
        let id = *pool.get(super::word(table, 2 * row)?)?;
        let Some(Some(path)) = values.get(id) else { continue };
        if canonical(id).is_none() && guest_path(path).is_some_and(|p| !p.is_empty()) {
            result.push((id, path.as_str()));
        }
    }
    Some(result)
}

fn module_suffix(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'_'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

pub(super) fn reference(s: &str) -> Option<&'static str> {
    if s == "[%ALLUSERSPROFILE]" {
        return Some("CommonAppDataFolder");
    }
    if s == r"[%USERPROFILE]\AppData\Roaming" {
        return Some("AppDataFolder");
    }
    canonical(s.strip_prefix('[')?.strip_suffix(']')?)
}

pub(super) fn canonical(id: &str) -> Option<&'static str> {
    let mut fields = id.split('.');
    let name = fields.next()?;
    if !fields.all(module_suffix) {
        return None;
    }
    STANDARD.iter().find(|(key, _)| *key == name).map(|p| p.0)
}

pub(super) fn resolve(s: &str) -> Option<&'static str> {
    STANDARD.iter().find(|(key, _)| *key == s).map(|p| p.1)
}

// Same virtual shell folders as WXE folder_path and msi_session.h.
const STANDARD: &[(&str, &str)] = &[
    ("WindowsVolume", r"C:\"),
    ("WindowsFolder", r"C:\Windows\"),
    ("SystemFolder", r"C:\Windows\SysWOW64\"),
    ("System64Folder", r"C:\Windows\System32\"),
    ("System16Folder", r"C:\Windows\System\"),
    ("TempFolder", r"C:\Users\Default\AppData\Local\Temp\"),
    ("ProgramFilesFolder", r"C:\Program Files (x86)\"),
    ("ProgramFiles64Folder", r"C:\Program Files\"),
    ("CommonFilesFolder", r"C:\Program Files (x86)\Common Files\"),
    ("CommonFiles64Folder", r"C:\Program Files\Common Files\"),
    ("AppDataFolder", r"C:\Users\Default\AppData\Roaming\"),
    ("CommonAppDataFolder", r"C:\ProgramData\"),
    (
        "StartMenuFolder",
        r"C:\Users\Default\AppData\Roaming\Microsoft\Windows\Start Menu\",
    ),
    (
        "ProgramMenuFolder",
        r"C:\Users\Default\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\",
    ),
    (
        "AdminToolsFolder",
        r"C:\Users\Default\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Administrative Tools\",
    ),
    ("DesktopFolder", r"C:\Users\Default\Desktop\"),
    ("FontsFolder", r"C:\Windows\Fonts\"),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caller_destinations_stay_below_the_guest_drive() {
        assert_eq!(guest_path("C:\\").as_deref(), Some(""));
        assert_eq!(
            guest_path(r"c:\Program Files (x86)\Demo\").as_deref(),
            Some("Program Files (x86)/Demo")
        );
        for bad in [
            "", "C:", "C:demo", r"D:\Demo", r"\\host\share", r"C:\..\x", r"C:\a\\b",
            r"C:\a/b", r"C:\a:b", r"C:\NUL\x", r"C:\a \x", "/tmp",
        ] {
            assert_eq!(guest_path(bad), None, "{bad}");
        }
    }

    #[test]
    fn package_directories_can_have_any_valid_name() {
        let long = "Example.Package.With.A.Long.Name.For.A.Cache.Directory,version=18.13.12501.278";
        assert_eq!(
            source_path(&format!(r"C:\ProgramData\{long}\")),
            Some(format!("ProgramData/{long}"))
        );
        assert_eq!(source_path(r"c:\Überblick [1]\.cache").as_deref(), Some("Überblick [1]/.cache"));
        assert_eq!(source_path("C:\\").as_deref(), Some(""));
        for bad in [
            "", "C:", "C:demo", r"D:\Demo", r"\\host\share", r"C:\..\x", r"C:\.\x", r"C:\a\\b",
            r"C:\a/b", r"C:\a:b", r"C:\a \x", r"C:\a*", "C:\\a\0b", "/tmp",
        ] {
            assert_eq!(source_path(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_logical_references_are_folder_aliases() {
        assert_eq!(
            reference("[ProgramFilesFolder.AABBCCDD_1234_abcd_0123_0123456789AB]"),
            Some("ProgramFilesFolder")
        );
        assert_eq!(
            reference(r"[%USERPROFILE]\AppData\Roaming"),
            Some("AppDataFolder")
        );
        for bad in [
            r"C:\temp",
            "[ProgramFilesFolder.fake]",
            "[ProgramFilesFolder]..",
            "[%HOME]",
            "[X]",
            "[SystemFolder..]",
        ] {
            assert_eq!(reference(bad), None);
        }
    }
}
