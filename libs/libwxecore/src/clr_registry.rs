//! Registry entries that Windows itself provides for the .NET runtime: the
//! directory of all versions, and the COM classes served by mscoree.dll. An
//! installed runtime only adds the versions it implements below these keys.
use crate::rootfs::{ensure_dir, path_exists};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::fs;

const CLASSES: [&str; 9] = [
    "047A9A40-657E-11D3-8D5B-00104B35E7EF",
    "1EC2DE53-75CC-11D2-9775-00A0C9B4D50C",
    "3F281000-E95A-11D2-886B-00C04F869F04",
    "6619A740-8154-43BE-A186-0319578E02DB",
    "A8F03BE3-EDB7-4972-821F-AF6F8EA34884",
    "B81FF171-20F3-11D2-8DCC-00A0C9B00525",
    "CB2F6723-AB3A-11D2-9C40-00C04FA30A3E",
    "D2EAA715-DAC7-4771-AF5C-931611A1853C",
    "E5CB7A31-7512-11D2-89CE-0080C792E5D8",
];
/// Registry view, the library as programs of that width name it, and the
/// directory of their runtimes.
const VIEWS: [(char, &str, &str); 2] = [
    ('6', r"C:\Windows\System32\mscoree.dll", r"C:\Windows\Microsoft.NET\Framework64\"),
    ('3', r"C:\Windows\SysWOW64\mscoree.dll", r"C:\Windows\Microsoft.NET\Framework\"),
];

pub(crate) fn text(value: &str) -> Vec<u8> {
    let mut record = 1u32.to_le_bytes().to_vec();
    for unit in value.encode_utf16().chain(core::iter::once(0)) {
        record.extend_from_slice(&unit.to_le_bytes());
    }
    record
}

fn root(drive: &str, view: char) -> String {
    format!("{drive}/Windows/WXERegistry/80000002{view}/KSOFTWARE/KMicrosoft/K~002ENETFramework")
}

fn key(drive: &str, view: char, class: &str) -> String {
    format!("{drive}/Windows/WXERegistry/80000002{view}/KSOFTWARE/KClasses/KCLSID/K~007B{class}~007D/KInprocServer32")
}

pub(crate) fn present(drive: &str) -> bool {
    VIEWS.iter().all(|(view, _, _)| path_exists(&format!("{}/VInstallRoot", root(drive, *view))) && CLASSES.iter().all(|class| path_exists(&format!("{}/V", key(drive, *view, class)))))
}

/// Create a key with everything above it.
pub(crate) fn create(drive: &str, key: &str) -> bool {
    key.match_indices('/').filter(|(at, _)| *at > drive.len()).all(|(end, _)| ensure_dir(&key[..end])) && ensure_dir(key)
}

/// Existing entries stay as they are. The default value is written last, so
/// an interrupted run is completed by the next one.
pub(crate) fn seed(drive: &str) -> bool {
    let mut ok = true;
    for (view, library, runtimes) in VIEWS {
        let framework = root(drive, view);
        if !path_exists(&format!("{framework}/VInstallRoot")) {
            ok &= create(drive, &framework)
                && fs::write_bytes(&format!("{framework}/VInstallRoot"), &text(runtimes)).is_ok();
        }
        for class in CLASSES {
            let key = key(drive, view, class);
            if path_exists(&format!("{key}/V")) {
                continue;
            }
            ok &= create(drive, &key)
                && fs::write_bytes(&format!("{key}/VThreadingModel"), &text("Both")).is_ok()
                && fs::write_bytes(&format!("{key}/V"), &text(library)).is_ok();
        }
    }
    ok
}
