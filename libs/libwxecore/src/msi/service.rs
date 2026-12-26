//! Seed a complete demand-start service in the shared SCM view. This runs
//! offline during installation too. No PE is executed and existing service
//! configuration (including disabling it) belongs to the administrator.
use crate::registry_store as store;
use alloc::format;
use alloc::vec::Vec;

fn string(kind: u32, text: &str) -> Vec<u8> {
    let mut record = kind.to_le_bytes().to_vec();
    for unit in text.encode_utf16().chain(core::iter::once(0)) {
        record.extend_from_slice(&unit.to_le_bytes());
    }
    record
}

fn number(value: u32) -> Vec<u8> {
    let mut record = 4u32.to_le_bytes().to_vec();
    record.extend_from_slice(&value.to_le_bytes());
    record
}

pub(crate) const PATH: &str = "800000026/KSYSTEM/KCurrentControlSet/KServices";

const LAST: &str = "Kmsiserver/VStart";

pub(crate) fn present(drive: &str) -> bool {
    store::exists(drive, &format!("{PATH}/{LAST}"))
}

/// True if the machine hive has a service that starts with the system.
/// services.exe reads the complete configuration. This only avoids a PE
/// launch during boot on systems without such a service.
pub(crate) fn automatic(drive: &str) -> bool {
    let start = |key: &str| store::read(drive, &format!("{PATH}/{key}/VStart"));
    store::keys(drive, PATH).iter().any(|key| start(key).is_some_and(|record| record == number(2)))
}

/// The start type is written last, so an interrupted run is completed by the
/// next one.
pub(crate) fn seed(drive: &str) -> bool {
    // registry.c uses the HKLM 64-bit view for the service database, including
    // requests from PE32.
    let values = [
        ("VImagePath", string(2, r"C:\Windows\System32\wxeinst.exe")),
        ("VDisplayName", string(1, "Windows Installer")),
        ("VObjectName", string(1, "LocalSystem")),
        ("VErrorControl", number(1)),
        ("VType", number(16)),
        ("VStart", number(3)),
    ];
    let key = format!("{PATH}/Kmsiserver");
    present(drive)
        || store::create(drive, &key)
            && values.iter().all(|(name, record)| store::write(drive, &format!("{key}/{name}"), record))
}
