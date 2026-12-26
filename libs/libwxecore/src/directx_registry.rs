//! The DirectX version in the registry. Since DirectX 9.0c every Windows
//! names this one, whatever newer interfaces it has. Setup programs compare it.
use crate::clr_registry::text;
use crate::registry_store as store;
use alloc::format;
use alloc::string::String;

const REG_BINARY: u32 = 3;

fn key(view: char) -> String {
    format!("80000002{view}/KSOFTWARE/KMicrosoft/KDirectX")
}

pub(crate) fn present(drive: &str) -> bool {
    ['6', '3'].iter().all(|view| store::exists(drive, &format!("{}/VVersion", key(*view))))
}

/// Existing entries stay as they are. The version is written last, so an
/// interrupted run is completed by the next one.
pub(crate) fn seed(drive: &str) -> bool {
    let mut ok = true;
    for view in ['6', '3'] {
        let key = key(view);
        if store::exists(drive, &format!("{key}/VVersion")) {
            continue;
        }
        let mut installed = REG_BINARY.to_le_bytes().to_vec();
        installed.extend_from_slice(&[0, 0, 0, 9, 0, 0, 0, 0]);
        ok &= store::create(drive, &key)
            && store::write(drive, &format!("{key}/VInstalledVersion"), &installed)
            && store::write(drive, &format!("{key}/VVersion"), &text("4.09.00.0904"));
    }
    ok
}
