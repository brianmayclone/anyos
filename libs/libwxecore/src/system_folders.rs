//! The program folders in the registry. Setup programs read them there, in
//! the view of 32-bit or of 64-bit programs that fits what they install.
use crate::clr_registry::text;
use crate::registry_store as store;
use alloc::format;
use alloc::string::String;

const NATIVE: &str = r"C:\Program Files";
const X86: &str = r"C:\Program Files (x86)";

fn key(view: char) -> String {
    format!("80000002{view}/KSOFTWARE/KMicrosoft/KWindows/KCurrentVersion")
}

/// The names without an architecture mean the folders of the view.
fn values(view: char) -> [(&'static str, String); 6] {
    let own = if view == '3' { X86 } else { NATIVE };
    [
        ("ProgramFilesDir", own.into()),
        ("CommonFilesDir", format!(r"{own}\Common Files")),
        ("ProgramFilesDir~0020(x86)", X86.into()),
        ("CommonFilesDir~0020(x86)", format!(r"{X86}\Common Files")),
        ("ProgramW6432Dir", NATIVE.into()),
        ("CommonW6432Dir", format!(r"{NATIVE}\Common Files")),
    ]
}

pub(crate) fn present(drive: &str) -> bool {
    ['6', '3'].iter().all(|view| {
        values(*view).iter().all(|(name, _)| store::exists(drive, &format!("{}/V{name}", key(*view))))
    })
}

/// Existing entries stay as they are.
pub(crate) fn seed(drive: &str) -> bool {
    let mut ok = true;
    for view in ['6', '3'] {
        let key = key(view);
        ok &= store::create(drive, &key);
        for (name, value) in values(view) {
            let path = format!("{key}/V{name}");
            ok &= store::exists(drive, &path) || store::write(drive, &path, &text(&value));
        }
    }
    ok
}
