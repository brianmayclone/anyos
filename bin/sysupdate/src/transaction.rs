//! All replacement files are staged and read back before the first rename.
//! Publish the kernel last. Keep backups on any rollback failure.
use super::{Result, Source};
use libupdate::{
    journal::{self, Place},
    manifest::{self, Manifest, BIOS, EFI, KERNEL},
    replacement::{announce, matches, parents, prepare, publish, stat, Change},
};
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::{
    fs::{self, File},
    println, sys,
};
use core::sync::atomic::{AtomicU32, Ordering};

const HERE: Place = Place { root: "", boot: "/boot" };
const LOCK: &str = "/System/.sysupdate";
const CACHE: &str = "/System/.sysupdate/transfer";

fn kernel_path() -> Result<&'static str> {
    let mut hardware = [0u8; 96];
    if sys::sysinfo(4, &mut hardware) != hardware.len() as u32 {
        return Err("unsupported");
    }
    let mut there = [false; 3];
    for (path, there) in [EFI, BIOS, KERNEL].into_iter().zip(&mut there) {
        *there = stat(path)?.is_some();
    }
    manifest::kernel_path(hardware[72] == 1, there)
}

static PROGRESS: AtomicU32 = AtomicU32::new(0);
extern "C" fn downloaded(done: u32, _total: u32, size: u64) {
    let pct = ((done as u64 * 65) / size.max(1)).min(65) as u32;
    if pct > PROGRESS.fetch_max(pct, Ordering::Relaxed) {
        println!("UPDATE PROGRESS {}", pct);
    }
}

fn install(src: &Source, size: u32, changes: &[Change], buf: &mut [u8]) -> Result<()> {
    announce(HERE, changes)?;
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
    make_room(changes)?;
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
    publish(HERE, changes)
}

/// The boot volume holds two kernels, not three. The one from before the last
/// update goes before the new one is written. The running one stays.
fn make_room(changes: &[Change]) -> Result<()> {
    for c in changes {
        if c.target == EFI && stat(&c.backup)?.is_some() && fs::unlink(&c.backup) != 0 {
            return Err("storage");
        }
    }
    Ok(())
}

/// Whether the new kernel fits on the boot volume, asked before the download.
fn fits(changes: &[Change]) -> Result<bool> {
    let Some(kernel) = changes.iter().find(|c| c.target == EFI) else { return Ok(true) };
    let old = stat(&kernel.backup)?.map_or(0, |s| s[1] as u64);
    let free = fs::statfs("/boot").ok_or("storage")?.free_bytes;
    Ok(free + old >= kernel.file.size as u64 + 64 * 1024)
}

pub fn execute(src: &Source, plan: &Manifest, apply: bool) -> Result<()> {
    if !apply {
        return exchange(src, plan, false);
    }
    // `init` finishes what an earlier start left behind, so this one is alive.
    if stat(LOCK)?.is_some() || fs::mkdir(LOCK) != 0 {
        return Err("busy");
    }
    let result = exchange(src, plan, true);
    // The next start tries again to bring the old files back.
    if result != Err("recovery") {
        journal::finish(HERE)?;
    }
    result?;
    println!("UPDATE PROGRESS 100");
    println!("UPDATE DONE {}", plan.tag);
    Ok(())
}

fn exchange(src: &Source, plan: &Manifest, apply: bool) -> Result<()> {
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
        let (temp, backup) = if target == EFI {
            (
                String::from("/boot/System/kernel.new"),
                String::from("/boot/System/kernel.bak"),
            )
        } else {
            (format!("{}.au-new", target), format!("{}.au-old", target))
        };
        if apply {
            journal::settle(target, &temp, &backup, target == EFI)?;
        }
        if matches(target, file, &mut buf)? {
            continue;
        }
        let info = stat(target)?;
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
    let free = fs::statfs("/").ok_or("storage")?.free_bytes;
    if free < needed {
        // Settings shows how much is missing. An older one ignores the line.
        println!("SPACE MISSING {}", needed - free);
        return Err("storage");
    }
    if !fits(&changes)? {
        return Err("storage");
    }
    let result = install(src, plan.size, &changes, &mut buf);
    if result != Err("recovery") {
        for change in &changes {
            fs::unlink(&change.temp);
        }
    }
    result
}
