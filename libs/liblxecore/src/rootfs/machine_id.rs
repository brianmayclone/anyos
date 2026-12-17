//! A persistent identifier for D-Bus clients, scoped to this LXE rootfs.
//! Never derive it from a host identifier, account name or hardware address.

fn render(mut entropy: [u8; 16]) -> [u8; 33] {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    entropy[6] = (entropy[6] & 15) | 0x40;
    entropy[8] = (entropy[8] & 63) | 0x80;
    let mut result = [b'\n'; 33];
    for (index, byte) in entropy.into_iter().enumerate() {
        result[2 * index] = HEX[(byte >> 4) as usize];
        result[2 * index + 1] = HEX[(byte & 15) as usize];
    }
    result
}

#[cfg(not(test))]
pub(super) fn ensure(rootfs: &str) {
    use super::*;
    let path = linux_path_in_rootfs(rootfs, "/etc/machine-id");
    if path_exists_no_follow(&path)
        || resolve_rootfs_symlink_path(rootfs, &path).as_deref() != Some(&path)
    {
        return;
    }
    let mut bytes = [0; 16];
    if !anyos_std::sys::random_strong(&mut bytes) {
        // Retry on a subsequent preparation rather than reusing a fixed ID.
        return;
    }
    let tmp = temp_file_path(&path);
    if path_is_symlink(&tmp) {
        return;
    }
    // Both the daemon and the CLI can prepare the same installation. Lock
    // the staging file and check again before publishing the complete ID.
    let fd = fs::open(&tmp, fs::O_CREATE | fs::O_WRITE);
    if fd == u32::MAX {
        return;
    }
    fs::close(fd);
    let fd = fs::open(&tmp, fs::O_EXLOCK | fs::O_WRITE);
    if fd == u32::MAX {
        return;
    }
    let data = render(bytes);
    if !path_exists_no_follow(&path)
        && fs::write(fd, &data) == data.len() as u32
        && fs::fsync(fd as i32)
        && file_size(&tmp) == data.len() as u32
        && !path_exists_no_follow(&path)
    {
        // Native R/R/R and the local POSIX marker, visible as 0444 in LXE.
        if fs::chmod(&tmp, 0x8111) == 0 {
            let _ = fs::rename(&tmp, &path);
        }
    }
    fs::close(fd);
}

#[cfg(test)]
mod tests {
    use super::render;

    #[test]
    fn canonical_uuid_without_separators() {
        for byte in 0..=255 {
            let value = render([byte; 16]);
            assert!(value[..32].iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')));
            assert!(value[12] == b'4');
            assert!(matches!(value[16], b'8' | b'9' | b'a' | b'b'));
            assert!(value[32] == b'\n');
        }
    }
}
