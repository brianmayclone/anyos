//! Folders of drive C: to which every account may add something. It belongs to
//! whoever adds it. Others read it, but do not change, delete or rename it.
//! Approved installations own the folders, so they can also update and remove
//! what somebody else has installed.
use crate::rootfs::join;
use anyos_std::{fs, posix, println};

/// The account of approved installations, `windows_setup::UID` in the kernel
const INSTALLATIONS: u16 = 900;
const OPEN: u32 = 0xFFF;
const FOLDERS: [&str; 10] = [
    "",
    "Program Files",
    "Program Files (x86)",
    "ProgramData",
    "ProgramData/Microsoft",
    "ProgramData/Microsoft/Windows",
    "ProgramData/Microsoft/Windows/Start Menu",
    "ProgramData/Microsoft/Windows/Start Menu/Programs",
    "Users",
    // Setup programs unpack here what they start.
    "Windows/Temp",
];

/// Only the system may do this, at every start.
pub(crate) fn share(drive: &str) {
    let wanted = posix::encode(0o1777, true);
    let shared = FOLDERS.iter().fold(true, |ok, name| {
        let path = if name.is_empty() { drive.into() } else { join(drive, name) };
        let mut stat = [0u32; 7];
        if fs::lstat(&path, &mut stat) != 0 {
            return false;
        }
        let [kind, _, flags, _, _, mode, _] = stat;
        // Rights that somebody has set on purpose stay.
        if kind != 1 || flags & 1 != 0 || mode != OPEN {
            return ok && kind == 1;
        }
        ok & (fs::chown(&path, INSTALLATIONS, INSTALLATIONS) == 0 && fs::chmod(&path, wanted) == 0)
    });
    if !shared {
        println!("wxe: a shared folder of drive C: keeps its rights");
    }
}
