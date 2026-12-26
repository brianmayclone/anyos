//! Registry entries that Windows itself provides for the .NET runtime: the
//! directory of all versions, and the COM classes served by mscoree.dll. An
//! installed runtime only adds the versions it implements below these keys.
use crate::registry_store as store;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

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

fn root(view: char) -> String {
    format!("80000002{view}/KSOFTWARE/KMicrosoft/K~002ENETFramework")
}

fn key(view: char, class: &str) -> String {
    format!("80000002{view}/KSOFTWARE/KClasses/KCLSID/K~007B{class}~007D/KInprocServer32")
}

pub(crate) fn present(drive: &str) -> bool {
    VIEWS.iter().all(|(view, _, _)| store::exists(drive, &format!("{}/VInstallRoot", root(*view))) && CLASSES.iter().all(|class| store::exists(drive, &format!("{}/V", key(*view, class)))))
}

/// Existing entries stay as they are. The default value is written last, so
/// an interrupted run is completed by the next one.
pub(crate) fn seed(drive: &str) -> bool {
    let mut ok = true;
    for (view, library, runtimes) in VIEWS {
        let framework = root(view);
        if !store::exists(drive, &format!("{framework}/VInstallRoot")) {
            ok &= store::create(drive, &framework)
                && store::write(drive, &format!("{framework}/VInstallRoot"), &text(runtimes));
        }
        for class in CLASSES {
            let key = key(view, class);
            if store::exists(drive, &format!("{key}/V")) {
                continue;
            }
            ok &= store::create(drive, &key)
                && store::write(drive, &format!("{key}/VThreadingModel"), &text("Both"))
                && store::write(drive, &format!("{key}/V"), &text(library));
        }
    }
    ok
}
