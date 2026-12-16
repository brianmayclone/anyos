//! All replacement files are staged and read back before the first rename.
//! Publish the kernel last. Keep backups on any rollback failure.
use super::{
    manifest::{FileEntry, Manifest, KERNEL},
    Result, Source,
};
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::{
    fs::{self, File, Read, Write},
    println,
};
use core::sync::atomic::{AtomicU32, Ordering};
use libtls::crypto::sha256::Sha256;

const LOCK: &str = "/System/.sysupdate";
const CACHE: &str = "/System/.sysupdate/transfer";
const EFI: &str = "/boot/System/kernel.bin";
const BIOS: &str = "/boot/System/krnl64";

struct Change<'a> {
    file: &'a FileEntry<'a>,
    target: &'a str,
    temp: String,
    backup: String,
    existed: bool,
    mode: u32,
}

fn stat(path: &str) -> Result<Option<[u32; 7]>> {
    let mut st = [0; 7];
    if fs::lstat(path, &mut st) != 0 {
        return Ok(None);
    }
    if st[2] & 1 != 0 {
        return Err("unsupported");
    }
    Ok(Some(st))
}

fn parents(path: &str, create: bool) -> Result<()> {
    for (n, _) in path.match_indices('/').skip(1) {
        let p = &path[..n];
        match stat(p)? {
            Some(st) if st[0] == 1 => {}
            None if !create => return Ok(()),
            None if fs::mkdir(p) == 0 => {}
            _ => return Err("storage"),
        }
    }
    Ok(())
}

fn matches(path: &str, file: &FileEntry, buf: &mut [u8]) -> Result<bool> {
    let Some(st) = stat(path)? else {
        return Ok(false);
    };
    if st[0] != 0 {
        return Err("unsupported");
    }
    if st[1] != file.size {
        return Ok(false);
    }
    let mut input = File::open(path).map_err(|_| "storage")?;
    let mut hash = Sha256::new();
    let mut left = file.size as usize;
    while left > 0 {
        let count = left.min(buf.len());
        let n = input.read(&mut buf[..count]).map_err(|_| "storage")?;
        if n == 0 || n > count {
            return Err("storage");
        }
        hash.update(&buf[..n]);
        left -= n;
    }
    Ok(hash.finalize() == file.hash)
}

fn kernel_path() -> Result<&'static str> {
    for path in [EFI, BIOS, KERNEL] {
        if stat(path)?.is_some() {
            return Ok(path);
        }
    }
    Err("unsupported")
}

fn prepare(change: &Change, src: &File, buf: &mut [u8]) -> Result<()> {
    let file = change.file;
    parents(change.target, true)?;
    if fs::lseek(src.fd(), file.offset as i32, 0) != file.offset {
        return Err("storage");
    }
    let mut out = File::create(&change.temp).map_err(|_| "storage")?;
    let mut left = file.size as usize;
    let mut hash = Sha256::new();
    while left > 0 {
        let count = left.min(buf.len());
        let n = fs::read(src.fd(), &mut buf[..count]) as usize;
        if n == 0 || n > count {
            return Err("storage");
        }
        hash.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(|_| "storage")?;
        left -= n;
    }
    drop(out);
    if hash.finalize() != file.hash {
        return Err("signature");
    }
    if !matches(&change.temp, file, buf)? {
        return Err("storage");
    }
    if change.mode != 0 && change.target != EFI {
        let mode = change.mode & 0o777;
        if stat(&change.temp)?.is_some_and(|s| s[5] & 0o777 != mode)
            && fs::chmod(&change.temp, mode as u16) != 0
        {
            return Err("storage");
        }
    }
    Ok(())
}

fn publish(changes: &[Change]) -> Result<()> {
    for (i, c) in changes.iter().enumerate() {
        let saved = !c.existed || fs::rename(c.target, &c.backup) == 0;
        if !saved || fs::rename(&c.temp, c.target) != 0 {
            let mut ok = true;
            if saved && c.existed {
                ok &= fs::rename(&c.backup, c.target) == 0;
            }
            for old in changes[..i].iter().rev() {
                ok &= fs::unlink(old.target) == 0;
                if old.existed {
                    ok &= fs::rename(&old.backup, old.target) == 0;
                }
            }
            fs::sync();
            return Err(if ok { "install" } else { "recovery" });
        }
    }
    fs::sync();
    for c in changes {
        if c.existed && c.target != EFI {
            fs::unlink(&c.backup);
        }
    }
    fs::sync();
    Ok(())
}

static PROGRESS: AtomicU32 = AtomicU32::new(0);
extern "C" fn downloaded(done: u32, _total: u32, size: u64) {
    let pct = ((done as u64 * 65) / size.max(1)).min(65) as u32;
    if pct > PROGRESS.fetch_max(pct, Ordering::Relaxed) {
        println!("UPDATE PROGRESS {}", pct);
    }
}

fn install(src: &Source, size: u32, changes: &[Change], buf: &mut [u8]) -> Result<()> {
    for c in changes {
        if stat(&c.temp)?.is_some() || (stat(&c.backup)?.is_some() && c.target != EFI) {
            return Err("busy");
        }
    }
    let path = if src.online {
        if !libhttp_client::download_progress(&src.path("payload"), CACHE, downloaded, size as u64)
        {
            return Err("network");
        }
        String::from(CACHE)
    } else {
        src.path("payload")
    };
    if !stat(&path)?.is_some_and(|s| s[0] == 0 && s[1] == size) {
        return Err("signature");
    }
    let input = File::open(&path).map_err(|_| "storage")?;
    let mut progress = 65;
    for (i, c) in changes.iter().enumerate() {
        prepare(c, &input, buf)?;
        let pct = 65 + 30 * (i + 1) / changes.len();
        if pct > progress {
            println!("UPDATE PROGRESS {}", pct);
            progress = pct;
        }
    }
    drop(input);
    fs::sync();
    for c in changes {
        if c.target == EFI && stat(&c.backup)?.is_some() && fs::unlink(&c.backup) != 0 {
            return Err("storage");
        }
    }
    publish(changes)
}

pub fn execute(src: &Source, plan: &Manifest, apply: bool) -> Result<()> {
    let kernel = kernel_path()?;
    let mut changes = Vec::new();
    let mut bytes = 0u64;
    let mut buf = vec![0; 64 * 1024];
    for file in &plan.files {
        let target = if file.path == KERNEL {
            kernel
        } else {
            file.path
        };
        parents(target, false)?;
        if matches(target, file, &mut buf)? {
            continue;
        }
        let info = stat(target)?;
        let (temp, backup) = if target == EFI {
            (
                String::from("/boot/System/kernel.new"),
                String::from("/boot/System/kernel.bak"),
            )
        } else {
            (format!("{}.au-new", target), format!("{}.au-old", target))
        };
        bytes += file.size as u64;
        changes.push(Change {
            file,
            target,
            temp,
            backup,
            existed: info.is_some(),
            mode: info.map_or(0, |s| s[5]),
        });
    }
    if !apply {
        println!(
            "UPDATE PLAN {} {} {} {}",
            plan.tag,
            changes.len(),
            plan.size,
            bytes
        );
        return Ok(());
    }
    let needed = bytes
        + if src.online { plan.size as u64 } else { 0 }
        + changes.len() as u64 * 8192
        + 8 * 1024 * 1024;
    if fs::statfs("/").ok_or("storage")?.free_bytes < needed {
        return Err("storage");
    }
    if stat(LOCK)?.is_some() || fs::mkdir(LOCK) != 0 {
        return Err("busy");
    }
    let result = install(src, plan.size, &changes, &mut buf);
    if result != Err("busy") && result != Err("recovery") {
        for change in &changes {
            fs::unlink(&change.temp);
        }
    }
    if src.online {
        fs::unlink(CACHE);
    }
    if result != Err("recovery") {
        fs::unlink(LOCK);
    }
    fs::sync();
    result?;
    println!("UPDATE PROGRESS 100");
    println!("UPDATE DONE {}", plan.tag);
    Ok(())
}
