//! Download fixed installation media in a separate process. Keep each HTTPS
//! response bounded while supporting content offsets and image sizes >4 GiB.
#![no_std]
#![no_main]
use anyos_std::{format, fs, println, process, Vec};
use libtls::crypto::sha256::Sha256;
anyos_std::entry!(main);

type Result<T> = core::result::Result<T, &'static str>;
const CHUNK: u64 = 4 * 1024 * 1024;

use libavm::media::{by_argument, Medium};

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

fn save(m: &Medium, fd: u32, cancel: &str) -> Result<()> {
    let mut offset = 0;
    let mut hash = Sha256::new();
    println!("AVMFETCH PROGRESS 0 {}", m.size);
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

fn install(m: &Medium, path: &str) -> Result<()> {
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
    check_space(path, m.size)?;
    if exists(&cancel) {
        return Err("A cancellation file already exists at this location.");
    }
    if fs::mkdir(&lock) != 0 {
        return Err("Another download is using this location.");
    }
    let result = (|| {
        let fd = fs::open(&temp, fs::O_CREATE | fs::O_WRITE);
        if fd == u32::MAX {
            return Err("Could not create the download file.");
        }
        let result = save(m, fd, &cancel);
        fs::close(fd);
        result?;
        if exists(&cancel) {
            return Err("Download cancelled.");
        }
        if exists(path) || fs::rename(&temp, path) != 0 {
            return Err("Could not publish the installer.");
        }
        Ok(())
    })();
    if result.is_err() {
        fs::unlink(&temp);
    }
    fs::unlink(&lock);
    if exists(&cancel) {
        fs::unlink(&cancel);
    }
    result
}

fn run() -> Result<()> {
    let mut buf = [0; 512];
    let (kind, target) = process::args(&mut buf)
        .split_once(' ')
        .ok_or("Usage: avmfetch linux|windows /path/to/media.iso")?;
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
    install(
        m,
        path.strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(path),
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
