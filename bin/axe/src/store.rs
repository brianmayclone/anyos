//! Install only signed APKs bound to F-Droid metadata or a pinned release. A catalog
//! row is display data and is never an authority for a download or launch.
extern crate alloc;
#[path = "store_cache.rs"]
mod cache;
#[path = "store_desktop.rs"]
mod desktop;
#[path = "store_local.rs"]
pub(crate) mod local;
#[path = "store_profile.rs"]
pub(crate) mod profile;
use crate::repo::{self, original, Entry, Package, TWO_FAS};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, println, sys};
use core::{
    fmt::Write,
    sync::atomic::{AtomicU32, Ordering},
};
use libtls::crypto::sha256::sha256;
const BASE: &str = "https://f-droid.org/repo";
const UNCIV: &str = "com.unciv.app";
const GAME_SIZE: usize = 27_662_625;
const GAME_PIN: &str = "fa1b429b5ac3c9698e32c3ab284670aab6ad5ded01e52d047a7fe05ebe1ba71f";
const GAME_SIGNER: &str = "cd16e386469f23988fc9cdeca01bfefbd0deaed13a4907bce76e91acc9662c68";
const GAME_LIBRARY: &str = "6b8527a3c338cbf9515462ca5fd3ba1a14ef1f92ad94161e1442eb94270653ca";
const AEGIS: &str = "com.beemdevelopment.aegis";
const PIN: &str = "0eecec45de0da3ff1358004b51e2960d9178551643a6ed44f6496ea9ec999c19";
const SIGNER: &str = "09cfde62e2a81c8050d3be4c20e3f8d8ddd01531be1b47cb3b0eec213f641f89";
const APP_SIZE: usize = 6869856;
type Result<T> = core::result::Result<T, &'static str>;

fn now() -> Result<u64> {
    let mut time = [0; 8];
    sys::time(&mut time);
    let year = u16::from_le_bytes([time[0], time[1]]) as u64;
    let month = time[2] as u64;
    let day = time[3] as u64;
    if !(2024..=2099).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return Err("Set the system clock");
    }
    let mut days = (year - 1970) * 365 + (year - 1969) / 4;
    for m in 1..month {
        days += match m {
            2 if year % 4 == 0 => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
    }
    Ok(
        ((days + day - 1) * 86400 + time[4] as u64 * 3600 + time[5] as u64 * 60 + time[6] as u64)
            * 1000,
    )
}
fn info(path: &str) -> Option<[u32; 7]> {
    let mut data = [0; 7];
    (fs::lstat(path, &mut data) == 0).then_some(data)
}
fn directory(path: &str) -> Result<()> {
    if info(path).is_none() {
        fs::mkdir(path);
    }
    if !info(path).is_some_and(|s| s[0] == 1 && s[2] & 1 == 0) {
        return Err("Store directory unavailable");
    }
    Ok(())
}
fn read(path: &str, limit: usize) -> Result<Vec<u8>> {
    use anyos_std::fs::Read;
    let s = info(path).ok_or("File missing")?;
    if s[0] != 0 || s[2] & 1 != 0 || s[1] as usize > limit {
        return Err("Invalid file");
    }
    let mut file = fs::File::open(path).map_err(|_| "Read failed")?;
    let mut data = Vec::new();
    data.try_reserve_exact(s[1] as usize)
        .map_err(|_| "Insufficient memory")?;
    data.resize(s[1] as usize, 0);
    let mut cursor = 0;
    while cursor < data.len() {
        let n = file.read(&mut data[cursor..]).map_err(|_| "Read failed")?;
        if n == 0 {
            return Err("Truncated file");
        }
        cursor += n;
    }
    Ok(data)
}
struct Temp(String);
impl Drop for Temp {
    fn drop(&mut self) {
        fs::unlink(&self.0);
    }
}
impl Temp {
    fn new(path: &str) -> Result<Self> {
        let name = format!("{path}.part");
        if let Some(s) = info(&name) {
            if s[0] != 0 || s[2] & 1 != 0 || fs::unlink(&name) != 0 {
                return Err("Unsafe staging path");
            }
        }
        Ok(Self(name))
    }
    fn publish(self, path: &str) -> Result<()> {
        if fs::rename(&self.0, path) != 0 {
            return Err("Could not publish verified file");
        }
        Ok(())
    }
}
fn publish(path: &str, bytes: &[u8]) -> Result<()> {
    let stage = Temp::new(path)?;
    fs::write_bytes(&stage.0, bytes).map_err(|_| "Staging write failed")?;
    if read(&stage.0, bytes.len())? != bytes {
        return Err("Staging check failed");
    }
    stage.publish(path)
}
static PROGRESS: AtomicU32 = AtomicU32::new(0);
extern "C" fn downloaded(bytes: u32, _total: u32, expected: u64) {
    if expected == 0 {
        return;
    }
    let n = 10 + ((bytes as u64 * 70 / expected.max(1)).min(70) as u32);
    if PROGRESS.swap(n, Ordering::Relaxed) != n {
        println!("AXE-PROGRESS {} Receiving package data", n);
    }
}
fn fetch(url: &str, target: &str, size: usize) -> Result<Temp> {
    let stage = Temp::new(target)?;
    if !libhttp_client::init() {
        return Err("HTTP library unavailable");
    }
    if !libhttp_client::download_progress(
        url,
        &stage.0,
        downloaded,
        if target.ends_with("/entry.jar") {
            0
        } else {
            size as u64
        },
    ) {
        return Err("Android HTTPS download failed");
    }
    Ok(stage)
}
fn snapshot(dir: &str, online: bool) -> Result<(Entry, Vec<u8>)> {
    let index_path = format!("{dir}/index-v2.json");
    let entry_path = format!("{dir}/entry.jar");
    let now = now()?;
    let cached = read(&entry_path, 65536)
        .ok()
        .and_then(|b| repo::entry(b, now));
    let entry = if online {
        println!("AXE-PROGRESS 1 Checking F-Droid signature");
        let stage = fetch("https://f-droid.org/repo/entry.jar", &entry_path, 65536)?;
        let signed = repo::entry(read(&stage.0, 65536)?, now)
            .ok_or("Invalid or expired F-Droid signature")?;
        if cached.is_some_and(|e| e.timestamp > signed.timestamp) {
            return Err("F-Droid index rollback");
        }
        if let Ok(index) = read(&index_path, signed.size) {
            if index.len() == signed.size && repo::hex(&sha256(&index)) == signed.digest {
                stage.publish(&entry_path)?;
                return Ok((signed, index));
            }
        }
        let download = fetch(
            "https://f-droid.org/repo/index-v2.json",
            &index_path,
            signed.size,
        )?;
        let index = read(&download.0, signed.size)?;
        if index.len() != signed.size || repo::hex(&sha256(&index)) != signed.digest {
            return Err("F-Droid index digest mismatch");
        }
        download.publish(&index_path)?;
        stage.publish(&entry_path)?;
        return Ok((signed, index));
    } else {
        cached.ok_or("Refresh the F-Droid catalog first")?
    };
    let index = read(&index_path, entry.size)?;
    Ok((entry, index))
}
fn path(dir: &str, id: &str) -> String {
    if id == AEGIS {
        format!("{dir}/AXEStore.apk")
    } else if id == TWO_FAS {
        format!("{dir}/AXEStore2.apk")
    } else {
        format!("{dir}/{}.apk", repo::hex(&sha256(id.as_bytes())))
    }
}
fn installed(dir: &str, p: &Package) -> bool {
    let target = path(dir, &p.id);
    info(&target).is_some_and(|s| s[1] as usize == p.size)
        && read(&target, p.size).is_ok_and(|bytes| repo::verify_apk(bytes, p).is_ok())
}
fn runtime_ready(profile: &str) -> bool {
    read("/System/axe/system/bin/axe-profiles", 1024).is_ok_and(|data| {
        core::str::from_utf8(&data).is_ok_and(|text| text.lines().any(|line| line == profile))
    }) && libaxe::probe("/System/axe/system/bin/axe-runtime") == Some(true)
}
fn game_ready() -> bool {
    runtime_ready(crate::play::UNCIV)
        && libaxe::probe("/System/axe/system/lib64/libstdc++.so") == Some(true)
        && libaxe::probe("/System/axe/system/lib64/libsoundpool.so") == Some(true)
}

// The APK stores libgdx compressed. Bind it to the verified release before
// publishing a private copy. The kernel checks both snapshots independently.
fn prepare_game(dir: &str) -> Result<()> {
    let bytes = read(&path(dir, UNCIV), GAME_SIZE)?;
    let checked = repo::verify_identity(bytes, UNCIV, GAME_PIN, GAME_SIGNER)?;
    let file = format!("{dir}/AXEStore3.so");
    if let Some(s) = info(&file) {
        if s[0] != 0 || s[2] & 1 != 0 {
            return Err("Invalid game library path");
        }
        if read(&file, 193_008).is_ok_and(|data| repo::hex(&sha256(&data)) == GAME_LIBRARY) {
            return Ok(());
        }
    }
    let zip = libzip::zip::ZipReader::parse(checked).ok_or("Invalid signed APK")?;
    let library =
        repo::member(&zip, "lib/x86_64/libgdx.so", 193_008).ok_or("Invalid game library")?;
    if repo::hex(&sha256(&library)) != GAME_LIBRARY {
        return Err("Invalid game library digest");
    }
    publish(&file, &library)
}

fn launchable(p: &Package) -> bool {
    if p.id == UNCIV {
        return p.digest == GAME_PIN
            && p.signer == GAME_SIGNER
            && p.size == GAME_SIZE
            && game_ready();
    }
    if p.id == TWO_FAS {
        let trusted = original();
        return p.digest == trusted.digest
            && p.signer == trusted.signer
            && p.size == trusted.size
            && runtime_ready(crate::play::TWO_FAS);
    }
    p.id == AEGIS
        && p.digest == PIN
        && p.signer == SIGNER
        && p.size == APP_SIZE
        && runtime_ready(crate::play::AEGIS)
}
fn render(dir: &str, packages: &[Package]) -> Result<()> {
    println!("AXE-PROGRESS 92 Updating Android catalog");
    let mut tsv = String::new();
    let mut icons = String::new();
    for p in packages {
        if let Some(icon) = &p.icon {
            icons.push_str(icon);
        }
        let name = if p.title.trim().is_empty() || p.title.len() > 256 {
            &p.id
        } else {
            &p.title
        };
        let present = installed(dir, p);
        let supported = launchable(p);
        if present && supported {
            if let Err(message) = desktop::publish(dir, &p.id) {
                println!("axe: Finder entry unavailable for {} ({})", p.id, message);
            }
        }
        let _ = writeln!(
            tsv,
            "{}\t{}\t{}\t{}\t{}\t{}{}",
            p.id,
            name,
            p.version,
            p.summary,
            present as u8,
            supported as u8,
            if p.id == TWO_FAS { "\tupstream" } else { "" }
        );
    }
    if tsv.len() > 8 * 1024 * 1024 {
        return Err("Android catalog exceeds Store capacity");
    }
    publish(&format!("{dir}/icons.tsv"), icons.as_bytes())?;
    publish(&format!("{dir}/catalog.tsv"), tsv.as_bytes())?;
    println!("AXE-PROGRESS 100 Android catalog ready");
    println!(
        "AXE catalog: {} authenticated F-Droid packages, 1 pinned upstream release",
        packages.len() - 1
    );
    Ok(())
}
pub fn run(action: &str, id: &str) -> Result<()> {
    if !id.is_empty() && !repo::valid_id(id) {
        return Err("Invalid Android package ID");
    }
    let dir = libaxe::store_dir().ok_or("Account home unavailable")?;
    if anyos_std::process::getuid() == 0 {
        directory("/System/axe")?;
    }
    directory(&dir)?;
    let _guard = fs::File::open_with("/System/bin/axe", fs::O_EXLOCK)
        .map_err(|_| "Another AXE transaction is running")?;
    if action == "open" {
        // The fixed profile has its own release pin. An expired catalog
        // does not prevent offline launch of an already verified release.
        if id == UNCIV && game_ready() {
            prepare_game(&dir)?;
            drop(_guard);
            return crate::play::store_unciv();
        }
        if id == TWO_FAS && runtime_ready(crate::play::TWO_FAS) {
            println!("AXE: experimental encrypted local profile. Use synthetic accounts only.");
            let package = original();
            repo::verify_apk(read(&path(&dir, id), package.size)?, &package)?;
            let profile = profile::Profile::open(&dir)?;
            drop(_guard);
            return crate::play::store_twofas(profile);
        }
        if id != AEGIS || !runtime_ready(crate::play::AEGIS) {
            return Err("No verified AXE launch profile for this package");
        }
        let bytes = read(&path(&dir, id), APP_SIZE)?;
        if bytes.len() != APP_SIZE {
            return Err("Invalid installed APK length");
        }
        repo::verify_identity(bytes, AEGIS, PIN, SIGNER)?;
        drop(_guard);
        crate::play::store_aegis();
        return Ok(());
    }
    let (entry, index) = snapshot(&dir, action == "catalog")?;
    println!(
        "AXE-PROGRESS {} Verifying Android catalog",
        if id.is_empty() { 82 } else { 5 }
    );
    let mut packages = Vec::new();
    repo::catalog(&index, &entry, |p| packages.push(p)).ok_or("Invalid F-Droid catalog")?;
    drop(index);
    // Reserve the identity even if a future repo carries a different 2FAS build.
    packages.retain(|p| p.id != TWO_FAS);
    packages.push(original());
    if id.is_empty() {
        cache::prune(&dir, &packages, None);
        return render(&dir, &packages);
    }
    let Some(p) = packages.iter().find(|p| p.id == id) else {
        return Err("Package absent from signed index");
    };
    let file = path(&dir, id);
    match action {
        "install" => {
            if !installed(&dir, p) {
                if let Some(bytes) = cache::lookup(&dir, p) {
                    println!("AXE-PROGRESS 87 Restoring verified Android package");
                    publish(&file, &bytes)?;
                } else {
                    let url = if p.id == TWO_FAS {
                        p.path.clone()
                    } else {
                        format!("{BASE}{}", p.path)
                    };
                    let download = fetch(&url, &file, p.size)?;
                    println!("AXE-PROGRESS 87 Checking Android signer");
                    let verified = repo::verify_apk(read(&download.0, p.size)?, p)?;
                    download.publish(&file)?;
                    cache::remember(&dir, &packages, p, &verified);
                }
            }
        }
        "remove" => {
            if id == UNCIV {
                let library = format!("{dir}/AXEStore3.so");
                if info(&library).is_some() && fs::unlink(&library) != 0 {
                    return Err("Cannot remove game library");
                }
            }
            if id == TWO_FAS && info(&file).is_some() {
                let active = fs::File::open_with(&file, fs::O_EXLOCK)
                    .map_err(|_| "Close 2FAS before removing it")?;
                profile::remove(&dir)?;
                drop(active);
            }
            if info(&file).is_some() && fs::unlink(&file) != 0 {
                return Err("Removal failed");
            }
            desktop::remove(&dir, id);
        }
        _ => return Err("Unknown Android operation"),
    }
    render(&dir, &packages)
}
