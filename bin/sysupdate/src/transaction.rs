//! All replacement files are staged and read back before the first rename.
//! Publish the kernel last. Keep backups on any rollback failure.
use super::{
    manifest::{Manifest, KERNEL},
    replacement::{matches, parents, prepare, publish, stat, Change},
    Result, Source,
};
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::{
    fs::{self, File},
    println,
};
use core::sync::atomic::{AtomicU32, Ordering};

const LOCK: &str = "/System/.sysupdate";
const CACHE: &str = "/System/.sysupdate/transfer";
const EFI: &str = "/boot/System/kernel.bin";
const BIOS: &str = "/boot/System/krnl64";

fn kernel_path() -> Result<&'static str> {
    for path in [EFI, BIOS, KERNEL] {
        if stat(path)?.is_some() {
            return Ok(path);
        }
    }
    Err("unsupported")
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
        prepare(c, &input, buf, c.file.offset, 0)?;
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
        parents(target, false, 0)?;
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
            boot: target == EFI,
            atomic_swap: false,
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
