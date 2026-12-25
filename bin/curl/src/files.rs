//! Files and the standard input.
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::{fs, sys};

const PART: usize = 64 * 1024;

fn read_all(fd: u32) -> Option<Vec<u8>> {
    let mut all = Vec::new();
    let mut part = vec![0; PART];
    loop {
        match fs::read(fd, &mut part) {
            0 => return Some(all),
            n if n as usize <= PART => all.extend_from_slice(&part[..n as usize]),
            _ => return None,
        }
    }
}

/// The content of a file, or with "-" what comes in.
pub fn read(path: &str) -> Result<Vec<u8>, String> {
    let bad = || format!("cannot read '{path}'");
    if path == "-" { read_all(0).ok_or_else(bad) } else { fs::read_to_vec(path).map_err(|_| bad()) }
}

/// "@file" or the text itself.
pub fn given(value: String) -> Result<Vec<u8>, String> {
    match value.strip_prefix('@') {
        Some(file) => read(file),
        None => Ok(value.into_bytes()),
    }
}

pub fn size(path: &str) -> Option<u64> {
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return None;
    }
    let size = fs::lseek64(fd, 0, fs::SEEK_END);
    fs::close(fd);
    size
}

pub fn random() -> u64 {
    let mut bytes = [0; 8];
    sys::random(&mut bytes);
    u64::from_le_bytes(bytes)
}

pub fn write_all(fd: u32, mut data: &[u8]) -> bool {
    while !data.is_empty() {
        let part = &data[..data.len().min(PART)];
        match fs::write(fd, part) {
            0 => return false,
            n if n as usize <= part.len() => data = &data[n as usize..],
            _ => return false,
        }
    }
    true
}

/// The folders above a file.
pub fn make_folders(path: &str) {
    for (at, _) in path.match_indices('/').filter(|m| m.0 != 0) {
        fs::mkdir(&path[..at]);
    }
}
