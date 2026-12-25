//! The files on the disk, named by the hash of their address. Only this
//! service writes them, everybody reads them.
use alloc::{format, string::String, vec::Vec};
use anyos_std::fs;

const FOLDER: &str = "/System/var/certificates";
/// Everything together, and what stays after the oldest are gone.
const FULL: u64 = 64 * 1024 * 1024;
const KEEP: u64 = 48 * 1024 * 1024;
const HOUR: u64 = 3600;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// A list of revoked certificates.
    List,
    Certificate,
}

impl Kind {
    pub fn limit(self) -> usize {
        match self {
            Self::List => 8 * 1024 * 1024,
            Self::Certificate => 64 * 1024,
        }
    }

    fn seconds(self) -> u64 {
        match self {
            Self::List => 12 * HOUR,
            Self::Certificate => 30 * 24 * HOUR,
        }
    }
}

pub fn prepare() {
    let _ = fs::mkdir("/System/var");
    let _ = fs::mkdir(FOLDER);
    let _ = fs::chmod_unix(FOLDER, 0o755);
    // Left behind by a computer that was switched off.
    for file in fs::read_dir(FOLDER).into_iter().flatten().filter(|file| file.name.ends_with(".new")) {
        let _ = fs::unlink(&format!("{FOLDER}/{}", file.name));
    }
}

pub fn name(url: &str) -> String {
    libtls::crypto::sha256::sha256(url.as_bytes()).iter().fold(String::new(), |out, b| format!("{out}{b:02x}"))
}

fn path(url: &str) -> String {
    format!("{FOLDER}/{}", name(url))
}

fn written(path: &str) -> Option<u64> {
    let mut info = [0u32; 7];
    (fs::stat(path, &mut info) == 0).then_some(info[6].into())
}

pub fn exists(url: &str) -> bool {
    written(&path(url)).is_some()
}

pub fn is_fresh(url: &str, kind: Kind) -> bool {
    // A file from the future was written while the clock was wrong.
    let now = libtls::now();
    written(&path(url)).is_some_and(|at| at <= now + HOUR && now < at + kind.seconds())
}

/// Keep a file if it is a complete DER structure. The page of a hotel network
/// is not.
pub fn store(url: &str, file: &[u8]) -> bool {
    if !libtls::x509::asn1::parse_tlv(file).is_some_and(|all| all.tag == 0x30 && all.total_len == file.len()) {
        return false;
    }
    make_room(file.len() as u64);
    let path = path(url);
    let new = format!("{path}.new");
    let good = fs::write_bytes(&new, file).is_ok() && fs::chmod_unix(&new, 0o644) == 0 && fs::rename(&new, &path) == 0;
    if !good {
        let _ = fs::unlink(&new);
    }
    good
}

fn make_room(more: u64) {
    let files = fs::read_dir(FOLDER).into_iter().flatten().filter(|file| file.is_file());
    let mut files: Vec<(u64, u64, String)> = files
        .map(|file| (written(&format!("{FOLDER}/{}", file.name)).unwrap_or(0), file.size.into(), file.name))
        .collect();
    let mut total = more + files.iter().map(|(_, size, _)| size).sum::<u64>();
    if total <= FULL {
        return;
    }
    files.sort();
    for (_, size, name) in files {
        if total <= KEEP {
            return;
        }
        // Another thread may still write this one.
        if !name.ends_with(".new") && fs::unlink(&format!("{FOLDER}/{name}")) == 0 {
            total -= size;
        }
    }
}
