//! Parse Linux mount flags and quota options for memory file systems.
//! The caller attaches the resulting private volume to the namespace.

use super::*;

fn quantity(value: &str) -> Result<usize, i32> {
    let (amount, scale) = match value.as_bytes().last() {
        Some(b'k' | b'K') => (&value[..value.len() - 1], 1024),
        Some(b'm' | b'M') => (&value[..value.len() - 1], 1024 * 1024),
        _ => (value, 1),
    };
    if !amount.bytes().all(|c| c.is_ascii_digit()) { return Err(EINVAL); }
    amount.parse::<usize>().ok().and_then(|n| n.checked_mul(scale))
        .filter(|&n| n > 0).ok_or(EINVAL)
}

pub(super) fn options(data: u64, flags: u64, devtmpfs: bool, char_devices: bool) -> Result<Arc<tmpfs::Volume>, i32> {
    const MS_STRICTATIME: u64 = 1 << 24;
    if flags & !(MS_NOSUID | MS_NODEV | MS_NOEXEC | MS_SILENT | MS_RELATIME | MS_STRICTATIME) != 0 {
        return Err(EOPNOTSUPP);
    }
    let text = if data != 0 {
        handlers::helpers::read_user_str_safe(data).ok_or(EFAULT)?
    } else {
        ""
    };
    let mut mode = 0o1777;
    let mut size = 32 << 20;
    let mut nodes = tmpfs::MAX_NODES;
    for option in text.split(',').filter(|s| !s.is_empty()) {
        let (key, value) = option.split_once('=').ok_or(EINVAL)?;
        match key {
            "mode" => {
                mode = u16::from_str_radix(value, 8).map_err(|_| EINVAL)?;
                if mode > 0o1777 {
                    return Err(EINVAL);
                }
            }
            // Linux tools express quotas relative to machine RAM. Retain the
            // private pool ceiling and expose the effective limits in statfs.
            "size" if value.ends_with('%') => {
                let percent = quantity(&value[..value.len() - 1])?;
                if percent > 100 { return Err(EINVAL); }
                let pages = crate::memory::physical::total_frames()
                    .checked_mul(percent).ok_or(EINVAL)? / 100;
                size = pages.min(tmpfs::MAX_BYTES / tmpfs::PAGE) * tmpfs::PAGE;
            }
            "size" => size = quantity(value)?,
            "nr_inodes" => nodes = quantity(value)?.min(tmpfs::MAX_NODES),
            "uid" | "gid" => {
                let id = value.parse::<u32>().map_err(|_| EINVAL)?;
                let id = scheduler::current_linux_identity().native(key == "uid", id).ok_or(EINVAL)?;
                if id != scheduler::current_thread_linux_ids(key == "uid").1 {
                    return Err(EPERM);
                }
            }
            _ => return Err(EINVAL),
        }
    }
    tmpfs::Volume::private(
        tmpfs::encode_mode(mode, true),
        size,
        nodes,
        char_devices || flags & MS_NOEXEC != 0,
        flags & MS_STRICTATIME != 0,
        devtmpfs,
        char_devices,
    )
    .map_err(fs_errno)
}
