//! An immutable boot-time snapshot of hardware visible to LXE.
//! Per-launch cgroups are routed separately under /sys/fs/cgroup.
use super::*;
use crate::sync::spinlock::Spinlock;

static SYSTEM: Spinlock<Option<Arc<Volume>>> = Spinlock::new(None);

pub(crate) fn volume() -> Result<Arc<Volume>, FsError> {
    if let Some(existing) = SYSTEM.lock().clone() {
        return Ok(existing);
    }
    let cpus = crate::arch::hal::cpu_count();
    let list = if cpus == 1 {
        String::from("0\n")
    } else {
        alloc::format!("0-{}\n", cpus - 1)
    };
    // Only the unpublished tree is writable during construction. The
    // immutable volume and its bind views reject all later modifications.
    let volume = Volume::allocate(
        encode_mode(0o777, true),
        3 * PAGE,
        MAX_NODES,
        true,
        Backing::Sysfs,
    )?;
    {
        let mut tree = volume.tree.lock();
        for path in [
            "/fs",
            "/fs/cgroup",
            "/devices",
            "/devices/system",
            "/devices/system/cpu",
        ] {
            tree.create(path, FileType::Directory, encode_mode(0o777, true), None)?;
        }
        for cpu in 0..cpus {
            tree.create(
                &alloc::format!("/devices/system/cpu/cpu{cpu}"),
                FileType::Directory,
                encode_mode(0o555, true),
                None,
            )?;
        }
        for name in ["online", "present", "possible"] {
            let path = alloc::format!("/devices/system/cpu/{name}");
            let node = tree.create(&path, FileType::Regular, encode_mode(0o444, false), None)?;
            let mut data = node.data.lock();
            data.resize(&node.quota, list.len() as u64)?;
            let Storage::Bytes(pages) = &mut data.storage else {
                return Err(FsError::IoError);
            };
            pages[0][..list.len()].copy_from_slice(list.as_bytes());
        }
        for entry in &tree.entries {
            if entry.node.kind == FileType::Directory {
                entry.node.data.lock().mode = encode_mode(0o555, true);
            }
        }
    }
    Ok(SYSTEM.lock().get_or_insert(volume).clone())
}
