//! Type 51 folder references are WXE logical properties. They never refer
//! to the host environment, raw package paths or caller-provided paths.
use alloc::{boxed::Box, collections::BTreeMap, format, string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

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
        // One of a merge module has its place from an action of the module.
        if canonical(id) == Some(id) {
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
    // SAFETY: `use_profile` stores a table that is never released or changed.
    let own = unsafe { OWN.load(Ordering::Acquire).as_ref() }.map_or(&[][..], |table| &table[..]);
    let former = FORMER.load(Ordering::Acquire);
    let menu = if former || !super::store::personal() { None } else {
        // SAFETY: as above.
        unsafe { MENU.load(Ordering::Acquire).as_ref() }
    };
    let own = if former { SHARED_PROFILE } else { own };
    menu.into_iter().flatten().chain(own).chain(STANDARD).find(|(key, _)| *key == s).map(|p| p.1)
}

type Table = Vec<(&'static str, &'static str)>;
static OWN: AtomicPtr<Table> = AtomicPtr::new(core::ptr::null_mut());
/// The menu and the desktop of this account, for products that only it has.
static MENU: AtomicPtr<Table> = AtomicPtr::new(core::ptr::null_mut());
static FORMER: AtomicBool = AtomicBool::new(false);

/// In the receipt of a product: installed with the folders of `STANDARD`.
const PLACES: &str = "Places=2";
/// The same, by an ordinary user. If it is for this user only, the icons of its
/// shortcuts are in the profile, as nobody else may change `Windows/Installer`.
const OWN_ICONS: &str = "Places=3";
/// Whether the product in work has its icons there
static ICONS: AtomicBool = AtomicBool::new(false);

/// For products from the time when all accounts shared one profile. Removal and
/// repair have to look for them where they are.
const SHARED_PROFILE: &[(&str, &str)] = &[
    ("StartMenuFolder", r"C:\Users\Default\AppData\Roaming\Microsoft\Windows\Start Menu\"),
    ("ProgramMenuFolder", r"C:\Users\Default\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\"),
    (
        "AdminToolsFolder",
        r"C:\Users\Default\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Administrative Tools\",
    ),
    ("DesktopFolder", r"C:\Users\Default\Desktop\"),
    ("AppDataFolder", r"C:\Users\Default\AppData\Roaming\"),
    ("TempFolder", r"C:\Users\Default\AppData\Local\Temp\"),
];

fn own_menu(folder: &str) -> Table {
    let own = |path: &str| path.strip_prefix(r"C:\Users\Default").map(|rest| format!(r"C:\{folder}{rest}"));
    let menu = SHARED_PROFILE.iter().filter(|(key, _)| key.ends_with("MenuFolder") || *key == "AdminToolsFolder");
    // Desktop shortcuts wait here for anyOS, see DESKTOP in profile.rs.
    let desktop = format!(r"C:\{folder}\AppData\Roaming\Microsoft\Windows\Desktop\");
    menu.filter_map(|&(key, path)| Some((key, own(path)?))).chain([("DesktopFolder", desktop)])
        .map(|(key, path)| (key, &*Box::leak(path.into_boxed_str()))).collect()
}

/// Chooses the folders for the product with this receipt, None for a new one.
pub(super) fn choose(receipt: Option<&str>) {
    let own = receipt.map_or_else(|| !super::sequence::privileged(), |r| r.split(';').any(|field| field == OWN_ICONS));
    ICONS.store(own, Ordering::Release);
    FORMER.store(receipt.is_some_and(is_former), Ordering::Release);
}

/// Works with the folders of another product, then with the former ones again.
pub(super) fn with_product<T>(place: &str, receipt: &str, work: impl FnOnce() -> T) -> T {
    let before = (super::store::current(), FORMER.load(Ordering::Acquire));
    super::store::choose(place);
    choose(Some(receipt));
    let result = work();
    super::store::choose(before.0);
    FORMER.store(before.1, Ordering::Release);
    result
}

fn is_former(receipt: &str) -> bool {
    !receipt.split(';').any(is_receipt)
}

pub(super) fn is_receipt(field: &str) -> bool {
    matches!(field, PLACES | OWN_ICONS)
}

/// The folder below C: for the icons of shortcuts
pub(super) fn icons(all_users: bool) -> String {
    let own = !all_users && receipt() == Some(OWN_ICONS);
    match resolve("AppDataFolder").and_then(|path| path.strip_prefix(r"C:\")).filter(|_| own) {
        Some(path) => format!("{}Microsoft/Installer", path.replace('\\', "/")),
        None => "Windows/Installer".into(),
    }
}

/// What the receipt of the product in work has to say about its folders.
pub(super) fn receipt() -> Option<&'static str> {
    (!OWN.load(Ordering::Acquire).is_null() && !FORMER.load(Ordering::Acquire)).then(|| if ICONS.load(Ordering::Acquire) { OWN_ICONS } else { PLACES })
}

fn in_profile(folder: &str) -> Table {
    let own = |path: &str| path.strip_prefix(r"C:\Users\Default").map(|rest| format!(r"C:\{folder}{rest}"));
    STANDARD.iter().filter_map(|&(key, path)| Some((key, &*Box::leak(own(path)?.into_boxed_str())))).collect()
}

/// The worker serves one user. `folder` is the profile below C:, `Users/NAME`.
pub fn use_profile(folder: &str) {
    super::store::use_profile(folder);
    let folder = folder.replace('/', r"\");
    MENU.store(Box::leak(Box::new(own_menu(&folder))), Ordering::Release);
    OWN.store(Box::leak(Box::new(in_profile(&folder))), Ordering::Release);
}

// Same virtual shell folders as WXE folder_path and msi_session.h. Every account
// uses the same installed products, so their shortcuts are for everybody.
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
    ("LocalAppDataFolder", r"C:\Users\Default\AppData\Local\"),
    ("CommonAppDataFolder", r"C:\ProgramData\"),
    (
        "StartMenuFolder",
        r"C:\ProgramData\Microsoft\Windows\Start Menu\",
    ),
    (
        "ProgramMenuFolder",
        r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\",
    ),
    (
        "AdminToolsFolder",
        r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Administrative Tools\",
    ),
    ("DesktopFolder", r"C:\Users\Public\Desktop\"),
    ("FontsFolder", r"C:\Windows\Fonts\"),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_belong_to_the_user_and_shortcuts_to_everybody() {
        let own = in_profile(r"Users\anna");
        let get = |key: &str| own.iter().find(|p| p.0 == key).map(|p| p.1);
        assert_eq!(get("AppDataFolder"), Some(r"C:\Users\anna\AppData\Roaming\"));
        assert_eq!(get("TempFolder"), Some(r"C:\Users\anna\AppData\Local\Temp\"));
        for shared in ["DesktopFolder", "ProgramMenuFolder", "ProgramFilesFolder"] {
            assert_eq!(get(shared), None);
            assert!(!resolve(shared).unwrap().contains("Default"));
        }
        let menu = own_menu(r"Users\anna");
        let get = |key: &str| menu.iter().find(|p| p.0 == key).map(|p| p.1);
        assert_eq!(get("ProgramMenuFolder"), Some(r"C:\Users\anna\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\"));
        assert_eq!(get("DesktopFolder"), Some(r"C:\Users\anna\AppData\Roaming\Microsoft\Windows\Desktop\"));
        assert!(is_former("") && is_former("Main;;SourceDir=C:\\x") && !is_former("Main;;Places=2;SourceDir=C:\\x"));
        assert!(!is_former("Main;;Places=3") && is_former("Main;;Places=4"));
        // Without a profile and for everybody they are in the common folder.
        assert!(icons(false) == "Windows/Installer" && icons(true) == "Windows/Installer");
    }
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
