//! The DirectX version in the registry. Since DirectX 9.0c every Windows
//! names this one, whatever newer interfaces it has. Setup programs compare it.
use crate::clr_registry::{create, text};
use crate::rootfs::path_exists;
use alloc::format;
use alloc::string::String;
use anyos_std::fs;

const REG_BINARY: u32 = 3;

fn key(drive: &str, view: char) -> String {
    format!("{drive}/Windows/WXERegistry/80000002{view}/KSOFTWARE/KMicrosoft/KDirectX")
}

pub(crate) fn present(drive: &str) -> bool {
    ['6', '3'].iter().all(|view| path_exists(&format!("{}/VVersion", key(drive, *view))))
}

/// Existing entries stay as they are. The version is written last, so an
/// interrupted run is completed by the next one.
pub(crate) fn seed(drive: &str) -> bool {
    let mut ok = true;
    for view in ['6', '3'] {
        let key = key(drive, view);
        if path_exists(&format!("{key}/VVersion")) {
            continue;
        }
        let mut installed = REG_BINARY.to_le_bytes().to_vec();
        installed.extend_from_slice(&[0, 0, 0, 9, 0, 0, 0, 0]);
        ok &= create(drive, &key)
            && fs::write_bytes(&format!("{key}/VInstalledVersion"), &installed).is_ok()
            && fs::write_bytes(&format!("{key}/VVersion"), &text("4.09.00.0904")).is_ok();
    }
    ok
}
