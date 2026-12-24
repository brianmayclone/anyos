//! Download fixed installation media in a separate process. Keep each HTTPS
//! response bounded while supporting content offsets and image sizes >4 GiB.
#![no_std]
#![no_main]
use anyos_std::{format, fs, println, process, vec, Vec};
use libavm::media::{by_argument, Medium};
use libtls::crypto::sha256::Sha256;
anyos_std::entry!(main);

type Result<T> = core::result::Result<T, &'static str>;
const CHUNK: u64 = 4 * 1024 * 1024;

fn exists(path: &str) -> bool {
    fs::lstat(path, &mut [0; 7]) == 0
}

fn get_range(m: &Medium, offset: u64, n: u64) -> Result<Vec<u8>> {
    if n == 0 || n > CHUNK || offset.checked_add(n).is_none_or(|end| end > m.size) {
        return Err("Invalid media range");
    }
    let headers = format!(
        "Accept-Encoding: identity\r\nRange: bytes={}-{}\r\n",
        offset,
        offset + n - 1
    );
    for attempt in 0..3 {
        if attempt > 0 {
            process::sleep(400 * attempt);
        }
        if let Some(data) = libhttp_client::request_with_headers(m.url, "GET", &[], "", &headers) {
            if libhttp_client::last_status() == 206 && data.len() as u64 == n {
                return Ok(data);
            }
        }
    }
    Err("Could not read the installation image. Check your connection.")
}

fn digest_matches(digest: [u8; 32], expected: &str) -> bool {
    expected.len() == 64
        && digest
            .iter()
            .zip(expected.as_bytes().chunks_exact(2))
            .all(|(&n, pair)| {
                let hex = b"0123456789abcdef";
                pair[0] == hex[(n >> 4) as usize] && pair[1] == hex[(n & 15) as usize]
            })
}

fn check_space(path: &str, bytes: u64) -> Result<()> {
    let mut dir = path.rsplit_once('/').map(|t| t.0).unwrap_or("");
    loop {
        if let Some(stat) = fs::statfs(if dir.is_empty() { "/" } else { dir }) {
            return if stat.free_bytes >= bytes + 16 * 1024 * 1024 {
                Ok(())
            } else {
                Err("Not enough free space for this installer. Choose a larger volume.")
            };
        }
        let Some((up, _)) = dir.rsplit_once('/') else {
            return Err("Could not check free space.");
        };
        dir = up;
    }
}

fn save(m: &Medium, fd: u32, cancel: &str, path: &str, resume: bool) -> Result<()> {
    let mut offset = 0;
    let mut hash = Sha256::new();
    let saved =
        fs::lseek64(fd, 0, fs::SEEK_END).ok_or("Could not measure the partial download.")?;
    if saved > m.size || (saved > 0 && !resume) {
        return Err("Unexpected partial file.");
    }
    check_space(path, m.size - saved)?;
    if saved > 0 {
        // Re-hash all existing bytes. Do not rely on a separately saved SHA
        // state or the truncated 32-bit size returned by the old stat ABI.
        println!("AVMFETCH VERIFY {}", saved);
        if fs::lseek64(fd, 0, fs::SEEK_SET) != Some(0) {
            return Err("Could not rewind partial file.");
        }
        let mut buf = vec![0u8; 128 * 1024];
        while offset < saved {
            if exists(cancel) {
                return Err("Download cancelled.");
            }
            let want = (saved - offset).min(buf.len() as u64) as usize;
            let n = fs::read(fd, &mut buf[..want]) as usize;
            if n == 0 || n > want {
                return Err("Could not read the partial download.");
            }
            if offset == 0 && get_range(m, 0, n as u64)?.as_slice() != &buf[..n] {
                return Err("This partial file belongs to a different installer.");
            }
            hash.update(&buf[..n]);
            offset += n as u64;
        }
    }
    println!("AVMFETCH PROGRESS {} {}", offset, m.size);
    while offset < m.size {
        if exists(cancel) {
            return Err("Download cancelled.");
        }
        let n = (m.size - offset).min(CHUNK);
        let chunk = get_range(m, offset, n)?;
        for part in chunk.chunks(128 * 1024) {
            if fs::write(fd, part) as usize != part.len() {
                return Err("Could not save the installation image.");
            }
        }
        hash.update(&chunk);
        offset += n;
        if offset % (64 << 20) < n && !fs::fsync(fd as i32) {
            return Err("Could not flush the installation image.");
        }
        println!("AVMFETCH PROGRESS {} {}", offset, m.size);
    }
    if !digest_matches(hash.finalize(), m.digest) {
        return Err("The installer checksum does not match.");
    }
    if !fs::fsync(fd as i32) || fs::lseek64(fd, 0, fs::SEEK_END) != Some(m.size) {
        return Err("Could not flush the installation image.");
    }
    Ok(())
}

fn install(m: &Medium, path: &str, resume: bool) -> Result<()> {
    if path.chars().any(|c| c.is_control())
        || !path.starts_with('/')
        || path.len() > 230
        || path.contains('"')
        || !path.to_ascii_lowercase().ends_with(".iso")
        || path.split('/').any(|p| p == "..")
    {
        return Err("Choose an absolute .iso path.");
    }
    if exists(path) {
        return Err("The destination already exists.");
    }
    let cancel = format!("{}.cancel", path);
    let lock = format!("{}.download", path);
    let temp = format!("{}/media.part", lock);
    let marker = format!("{}/source", lock);
    if exists(&cancel) {
        return Err("A cancellation file already exists at this location.");
    }
    let mut sha = Sha256::new();
    sha.update(path.to_ascii_lowercase().as_bytes());
    let id = u64::from_le_bytes(sha.finalize()[..8].try_into().unwrap());
    // Separate the runtime lock from persistent progress. /tmp is cleared
    // during boot, so a loss of power cannot strand the next download.
    let active = format!("/tmp/avmfetch-{:016x}", id);
    if fs::mkdir(&active) != 0 {
        return Err("Another download is using this location.");
    }
    let mut owned = false;
    let result = (|| {
        if resume {
            for (p, ty) in [(&lock, 1), (&temp, 0), (&marker, 0)] {
                let mut st = [0; 7];
                if fs::lstat(p, &mut st) != 0 || st[0] != ty || st[2] & 1 != 0 {
                    return Err("No matching partial download.");
                }
            }
            let mut proof = [0; 65];
            let fd = fs::open(&marker, 0);
            if fd == u32::MAX {
                return Err("No matching partial download.");
            }
            let n = fs::read(fd, &mut proof);
            fs::close(fd);
            if n != 64 || &proof[..64] != m.digest.as_bytes() {
                return Err("No matching partial download.");
            }
            owned = true;
        } else {
            check_space(path, m.size)?;
            if fs::mkdir(&lock) != 0 {
                return Err("This location is already in use.");
            }
            owned = true;
            fs::write_bytes(&marker, m.digest.as_bytes())
                .map_err(|_| "Could not save the download details.")?;
        }
        let fd = fs::open(
            &temp,
            if resume {
                fs::O_WRITE
            } else {
                fs::O_CREATE | fs::O_WRITE
            },
        );
        if fd == u32::MAX {
            return Err("Could not create the download file.");
        }
        let result = save(m, fd, &cancel, path, resume);
        let closed = fs::close(fd) == 0;
        result?;
        if !closed {
            return Err("Could not close the download file.");
        }
        if exists(&cancel) {
            return Err("Download cancelled.");
        }
        if exists(path) || fs::rename(&temp, path) != 0 {
            return Err("Could not publish the installer.");
        }
        Ok(())
    })();
    let cancelled = result == Err("Download cancelled.");
    if cancelled || (owned && result == Err("The installer checksum does not match.")) {
        fs::unlink(&temp);
    }
    if result.is_ok() || cancelled || (owned && !exists(&temp)) {
        fs::unlink(&marker);
        fs::unlink(&lock);
    }
    if owned && exists(&cancel) {
        fs::unlink(&cancel);
    }
    fs::unlink(&active);
    result
}

fn run() -> Result<()> {
    let mut buf = [0u8; anyos_std::process::ARGS_MAX];
    let (kind, target) = process::args(&mut buf)
        .split_once(' ')
        .ok_or("Usage: avmfetch linux|windows [--resume] /path/to/media.iso")?;
    let m = by_argument(kind).ok_or("Unknown installer.")?;
    let path = target.trim();
    if !libhttp_client::init() {
        return Err("HTTP service unavailable.");
    }
    if path == "--probe" {
        // Connectivity check above the 4 GiB boundary, without creating a file.
        let data = get_range(m, 1u64 << 32, 4096)?;
        let mut hash = Sha256::new();
        hash.update(&data);
        println!("AVMFETCH PROBE {:02x?}", hash.finalize());
        return Ok(());
    }
    let (resume, path) = match path
        .strip_prefix("--resume ")
        .or_else(|| path.strip_prefix("-r "))
    {
        Some(target) => (true, target.trim()),
        None => (false, path),
    };
    install(
        m,
        path.strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(path),
        resume,
    )
}
fn main() {
    match run() {
        Ok(()) => println!("AVMFETCH DONE"),
        Err(e) => {
            println!("AVMFETCH ERROR {}", e);
            process::exit(1);
        }
    }
}
