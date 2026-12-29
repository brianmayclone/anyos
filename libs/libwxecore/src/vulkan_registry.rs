//! Where the Vulkan loader finds its drivers. As on Windows, each value names the
//! description of one driver, and 0 means that it is in use. The descriptions and
//! drivers are in providers.rs. A driver that is missing or has no card is passed over.
use crate::registry_store as store;
use alloc::format;
use alloc::string::String;

const REG_DWORD: u32 = 4;
/// View and value. The names are written as in component() in registry.c.
const DRIVERS: [(char, &str); 3] = [
    ('6', "C~003A~005CWindows~005CSystem32~005Cwxe-vulkan-card~002Ejson"),
    ('6', "C~003A~005CWindows~005CSystem32~005Cwxe-vulkan~002Ejson"),
    ('3', "C~003A~005CWindows~005CSysWOW64~005Cwxe-vulkan~002Ejson"),
];

fn key(view: char) -> String {
    format!("80000002{view}/KSOFTWARE/KKhronos/KVulkan/KDrivers")
}

pub(crate) fn present(drive: &str) -> bool {
    DRIVERS.iter().all(|(view, name)| store::exists(drive, &format!("{}/V{name}", key(*view))))
}

/// Existing entries stay as they are.
pub(crate) fn seed(drive: &str) -> bool {
    DRIVERS.iter().all(|(view, name)| {
        let key = key(*view);
        let value = format!("{key}/V{name}");
        let mut in_use = REG_DWORD.to_le_bytes().to_vec();
        in_use.extend_from_slice(&0u32.to_le_bytes());
        store::exists(drive, &value) || (store::create(drive, &key) && store::write(drive, &value, &in_use))
    })
}
