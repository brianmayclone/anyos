//! Brings the boot loader of the running system up to date.
//!
//! An update is carried out by the updater of the release before, which knows
//! nothing of the boot volume but the kernel. So it only stores the new loader
//! in the system, and the new system puts it in place when it starts.
use super::replacement::{matches, stat};
use super::manifest::FileEntry;
use alloc::vec;
use anyos_std::fs::{self, File, Write};
use libtls::crypto::sha256::Sha256;

pub const STORED: &str = "/System/Boot/bootx64.efi";
const ACTIVE: &str = "/boot/EFI/BOOT/BOOTX64.EFI";
const STAGED: &str = "/boot/EFI/BOOT/bootx64.new";
const BACKUP: &str = "/boot/EFI/BOOT/bootx64.bak";
/// Many times the size of ours
const LIMIT: u32 = 4 * 1024 * 1024;

type Result<T> = core::result::Result<T, &'static str>;
const FAILED: &str = "storage";

/// An EFI program for x86-64. The firmware would not start anything else.
fn is_program(data: &[u8]) -> bool {
    let word = |at: usize| data.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let Some(at) = data.get(60..64).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize) else {
        return false;
    };
    data.starts_with(b"MZ")
        && at < data.len()
        && data[at..].starts_with(b"PE\0\0")
        && word(at + 4) == Some(0x8664)
        && word(at + 24 + 68) == Some(10)
}

fn remove(path: &str) -> Result<()> {
    if stat(path)?.is_some() && fs::unlink(path) != 0 {
        return Err(FAILED);
    }
    Ok(())
}

/// Whether the loader was exchanged. At every moment, the boot volume has a
/// complete one under the name that the firmware starts.
pub fn refresh() -> Result<bool> {
    // No boot volume of ours, or a system that was installed without the file
    if !stat(ACTIVE)?.is_some_and(|s| s[0] == 0 && s[1] > 0) {
        return Ok(false);
    }
    let Some(size) = stat(STORED)?.filter(|s| s[0] == 0).map(|s| s[1]) else { return Ok(false) };
    if size > LIMIT {
        return Err("unsupported");
    }
    let data = fs::read_to_vec(STORED).map_err(|_| FAILED)?;
    if data.len() != size as usize || !is_program(&data) {
        return Err("unsupported");
    }
    let mut hash = Sha256::new();
    hash.update(&data);
    let file = FileEntry { path: STORED, size, offset: 0, hash: hash.finalize() };
    let mut buf = vec![0; 64 * 1024];
    // What a power failure left behind
    remove(STAGED)?;
    if matches(ACTIVE, &file, &mut buf)? {
        return Ok(false);
    }
    let free = fs::statfs("/boot").ok_or(FAILED)?.free_bytes;
    if free < u64::from(size) + 8192 {
        remove(BACKUP)?;
    }
    let mut out = File::create(STAGED).map_err(|_| FAILED)?;
    out.write_all(&data).map_err(|_| FAILED)?;
    if !fs::fsync(out.fd() as i32) {
        return Err(FAILED);
    }
    drop(out);
    if !matches(STAGED, &file, &mut buf)? {
        remove(STAGED)?;
        return Err(FAILED);
    }
    remove(BACKUP)?;
    // One sector changes: the former loader becomes the backup.
    if fs::rename(STAGED, ACTIVE) != 0 {
        return Err(FAILED);
    }
    fs::sync();
    Ok(true)
}
