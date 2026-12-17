//! System event helpers — process name unpacking and lookup.

use alloc::string::String;

/// System thread names that should NOT appear in the dock.
pub const SYSTEM_NAMES: &[&str] = &[
    "compositor",
    "dock",
    "Desktop",
    "cpu_monitor",
    "init",
    "netmon",
    "btmon",
    "audiomon",
    "inputmon",
    "compositor/gpu",
];

/// Processes that should never be shown in the dock, even if they open a window.
pub fn should_hide_from_dock(name: &str) -> bool {
    SYSTEM_NAMES.iter().any(|&s| s == name)
        || matches!(name, "notifyd" | "crashdialog" | "CrashDialog")
}

/// Unpack a process name from EVT_PROCESS_SPAWNED words[2..5] (3 u32 LE packed).
pub fn unpack_event_name(w2: u32, w3: u32, w4: u32) -> String {
    let mut buf = [0u8; 12];
    for i in 0..4 {
        buf[i] = ((w2 >> (i * 8)) & 0xFF) as u8;
    }
    for i in 0..4 {
        buf[4 + i] = ((w3 >> (i * 8)) & 0xFF) as u8;
    }
    for i in 0..4 {
        buf[8 + i] = ((w4 >> (i * 8)) & 0xFF) as u8;
    }
    let len = buf.iter().position(|&b| b == 0).unwrap_or(12);
    String::from(core::str::from_utf8(&buf[..len]).unwrap_or(""))
}

/// A browser can create hundreds of threads before mapping a window.
/// sysinfo returns the total record count even when the buffer was too small.
pub fn window_owner(tid: u32) -> Option<(String, Option<crate::identity::LinuxLaunch>)> {
    use crate::identity::{owner, RECORD_SIZE};
    let mut records = alloc::vec![0; RECORD_SIZE * 64];
    for _ in 0..3 {
        let count = anyos_std::sys::sysinfo(1, &mut records);
        if count == u32::MAX {
            return None;
        }
        let bytes = (count as usize).min(4096) * RECORD_SIZE;
        if bytes <= records.len() {
            return owner(&records[..bytes], tid);
        }
        records.resize((bytes + 64 * RECORD_SIZE).min(4096 * RECORD_SIZE), 0);
    }
    None
}

/// Use the same recursive bundle index as Finder. Never turn a Linux
/// process name or a desktop entry into an executable path.
pub fn linux_bundle(launch: &crate::identity::LinuxLaunch) -> Option<String> {
    let mut best = None;
    let mut highest = 0;
    for path in anyos_std::icons::collect_app_bundles() {
        let info_path = alloc::format!("{path}/Info.conf");
        let mut st = [0; 7];
        if anyos_std::fs::lstat(&info_path, &mut st) != 0
            || st[0] != 0
            || st[2] & 1 != 0
            || !(1..=16_384).contains(&st[1])
        {
            continue;
        }
        let Ok(info) = anyos_std::fs::read_to_string(&info_path) else {
            continue;
        };
        let rank = launch.score(&path, &info);
        if rank > highest {
            highest = rank;
            best = Some(path);
        } else if rank == highest {
            best = None;
        }
    }
    best
}
