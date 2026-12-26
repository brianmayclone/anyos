// SPDX-License-Identifier: MIT
//! The standard type library "stdole" and its registration. Nearly every
//! other library refers to it, so Windows always has it.
use crate::clr_registry::text;
use crate::registry_store as store;
use crate::rootfs::path_exists;
use alloc::format;
use alloc::string::String;
use anyos_std::fs;

static STDOLE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/stdole2.tlb"));
const FILES: [&str; 2] = ["Windows/System32/stdole2.tlb", "Windows/SysWOW64/stdole2.tlb"];

fn version(view: char) -> String {
    format!("80000002{view}/KSOFTWARE/KClasses/KTypeLib/K~007B00020430-0000-0000-C000-000000000046~007D/K2~002E0")
}

pub(crate) fn present(drive: &str) -> bool {
    ['6', '3'].iter().all(|view| store::exists(drive, &format!("{}/V", version(*view))))
        && FILES.iter().all(|file| path_exists(&format!("{drive}/{file}")))
}

/// Existing entries stay as they are. The name of the library is written
/// last, so an interrupted run is completed by the next one.
pub(crate) fn seed(drive: &str) -> bool {
    let mut ok = FILES.iter().all(|file| fs::write_bytes(&format!("{drive}/{file}"), STDOLE).is_ok());
    for view in ['6', '3'] {
        let key = version(view);
        if store::exists(drive, &format!("{key}/V")) {
            continue;
        }
        for (name, value) in [
            ("K0/Kwin32", r"C:\Windows\SysWOW64\stdole2.tlb"),
            ("K0/Kwin64", r"C:\Windows\System32\stdole2.tlb"),
            ("KFLAGS", "0"),
        ] {
            let part = format!("{key}/{name}");
            ok &= store::create(drive, &part) && store::write(drive, &format!("{part}/V"), &text(value));
        }
        ok &= store::write(drive, &format!("{key}/V"), &text("OLE Automation"));
    }
    ok
}
