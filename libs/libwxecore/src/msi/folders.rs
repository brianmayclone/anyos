//! Type 51 folder references are WXE logical properties. They never refer
//! to the host environment, raw package paths or caller-provided paths.
use alloc::collections::BTreeMap;

pub(super) type Aliases<'a> = BTreeMap<&'a str, &'static str>;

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
];

#[cfg(test)]
mod tests {
    use super::*;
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
