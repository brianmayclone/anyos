// SPDX-License-Identifier: MIT
//! The standard type library "stdole" and its registration. Nearly every
//! other library refers to it, so Windows always has it.
use crate::clr_registry::{create, text};
use crate::rootfs::path_exists;
use alloc::format;
use alloc::string::String;
use anyos_std::fs;

static STDOLE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/stdole2.tlb"));
const FILES: [&str; 2] = ["Windows/System32/stdole2.tlb", "Windows/SysWOW64/stdole2.tlb"];

fn version(drive: &str, view: char) -> String {
    format!("{drive}/Windows/WXERegistry/80000002{view}/KSOFTWARE/KCLASSES/KTYPELIB/K~007B00020430-0000-0000-C000-000000000046~007D/K2~002E0")
}

pub(crate) fn present(drive: &str) -> bool {
    ['6', '3'].iter().all(|view| path_exists(&format!("{}/V", version(drive, *view))))
        && FILES.iter().all(|file| path_exists(&format!("{drive}/{file}")))
}

/// Existing entries stay as they are. The name of the library is written
/// last, so an interrupted run is completed by the next one.
pub(crate) fn seed(drive: &str) -> bool {
    let mut ok = FILES.iter().all(|file| fs::write_bytes(&format!("{drive}/{file}"), STDOLE).is_ok());
    for view in ['6', '3'] {
        let key = version(drive, view);
        if path_exists(&format!("{key}/V")) {
            continue;
        }
        for (name, value) in [
            ("K0/KWIN32", r"C:\Windows\SysWOW64\stdole2.tlb"),
            ("K0/KWIN64", r"C:\Windows\System32\stdole2.tlb"),
            ("KFLAGS", "0"),
        ] {
            let part = format!("{key}/{name}");
            ok &= create(drive, &part) && fs::write_bytes(&format!("{part}/V"), &text(value)).is_ok();
        }
        ok &= fs::write_bytes(&format!("{key}/V"), &text("OLE Automation")).is_ok();
    }
    ok
}
