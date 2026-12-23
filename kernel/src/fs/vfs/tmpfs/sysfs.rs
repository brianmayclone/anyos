//! Hardware visible to LXE: a snapshot of the processors, and the graphics
//! cards whose drivers registered device files. Programs cannot change it.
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
        (3 + 16 * 12) * PAGE,
        MAX_NODES,
        true,
        Backing::Sysfs,
    )?;
    {
        let mut tree = volume.tree.lock();
        for path in [
            // Always present on Linux, also without any device. Sandboxes bind
            // them by name.
            "/block",
            "/bus",
            "/class",
            "/dev",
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
    let volume = SYSTEM.lock().get_or_insert(volume).clone();
    // Later ones find the published volume themselves.
    #[cfg(all(target_arch = "x86_64", not(test)))]
    for device in crate::drivers::module::device::devices() {
        add(&volume, &device);
    }
    Ok(volume)
}

#[cfg(all(target_arch = "x86_64", not(test)))]
mod cards {
    use super::*;
    use crate::drivers::module::device::Device;

    /// Names stay the same when a driver starts again, so what exists is kept.
    fn place(tree: &mut Tree, path: &str, kind: FileType, link: Option<&str>, text: &str) -> Result<(), FsError> {
        let mut parent = tree.entries[0].node.clone();
        let mut parts = path.split('/').filter(|s| !s.is_empty()).peekable();
        while let Some(name) = parts.next() {
            let last = parts.peek().is_none();
            if let Some(i) = tree.find(parent.ino, name) {
                parent = tree.entries[i].node.clone();
                continue;
            }
            let (kind, link) = if last { (kind, link) } else { (FileType::Directory, None) };
            let mode = match (kind, link) {
                (FileType::Directory, _) => encode_mode(0o555, true),
                (_, Some(_)) => encode_mode(0o777, false),
                _ => encode_mode(0o444, false),
            };
            let node = Node::new(&parent.quota, tree.next, kind, mode, link)?;
            if last && !text.is_empty() {
                let mut data = node.data.lock();
                data.resize(&node.quota, text.len() as u64)?;
                let Storage::Bytes(pages) = &mut data.storage else { return Err(FsError::IoError) };
                pages[0][..text.len()].copy_from_slice(text.as_bytes());
            }
            tree.entries.try_reserve(1).map_err(|_| FsError::NoSpace)?;
            tree.next += 1;
            tree.entries.push(Entry { parent: parent.ino, name: String::from(name), node: node.clone() });
            parent = node;
        }
        Ok(())
    }

    fn describe(tree: &mut Tree, device: &Device) -> Result<(), FsError> {
        let (Some(pci), Some(node)) = (&device.pci, device.path.strip_prefix("/dev/dri/")) else { return Ok(()) };
        let (major, minor) = (device.major, device.minor);
        let slot = alloc::format!("0000:{:02x}:{:02x}.{:x}", pci.bus, pci.slot, pci.function);
        let card = alloc::format!("/devices/pci0000:00/{slot}");
        let drm = alloc::format!("{card}/drm/{node}");
        let mut file = |path: String, text: String| place(tree, &path, FileType::Regular, None, &text);
        for (name, value, digits) in [
            ("vendor", pci.vendor.into(), 4), ("device", pci.device.into(), 4),
            ("subsystem_vendor", pci.subsystem_vendor.into(), 4),
            ("subsystem_device", pci.subsystem_device.into(), 4),
            ("class", pci.class_code, 6), ("revision", pci.revision.into(), 2),
        ] {
            file(alloc::format!("{card}/{name}"), alloc::format!("0x{value:0digits$x}\n"))?;
        }
        file(alloc::format!("{card}/uevent"), alloc::format!(
            "PCI_CLASS={:X}\nPCI_ID={:04X}:{:04X}\nPCI_SUBSYS_ID={:04X}:{:04X}\nPCI_SLOT_NAME={slot}\n",
            pci.class_code, pci.vendor, pci.device, pci.subsystem_vendor, pci.subsystem_device))?;
        file(alloc::format!("{drm}/dev"), alloc::format!("{major}:{minor}\n"))?;
        file(alloc::format!("{drm}/uevent"), alloc::format!(
            "MAJOR={major}\nMINOR={minor}\nDEVNAME=dri/{node}\nDEVTYPE=drm_minor\n"))?;
        let mut link = |path: String, target: String| place(tree, &path, FileType::Regular, Some(&target), "");
        link(alloc::format!("{card}/subsystem"), String::from("../../../bus/pci"))?;
        link(alloc::format!("{drm}/device"), alloc::format!("../../../{slot}"))?;
        link(alloc::format!("{drm}/subsystem"), String::from("../../../../../class/drm"))?;
        link(alloc::format!("/bus/pci/devices/{slot}"), alloc::format!("../../..{card}"))?;
        link(alloc::format!("/class/drm/{node}"), alloc::format!("../..{drm}"))?;
        link(alloc::format!("/dev/char/{major}:{minor}"), alloc::format!("../..{drm}"))
    }

    pub(super) fn add(volume: &Volume, device: &Device) {
        if let Err(why) = describe(&mut volume.tree.lock(), device) {
            crate::serial_println!("sysfs: {} is missing, {:?}", device.path, why);
        }
    }
    /// A driver registered this device after programs saw /sys.
    pub(crate) fn appeared(device: &Device) {
        let volume = SYSTEM.lock().clone();
        if let Some(volume) = volume {
            add(&volume, device);
        }
    }
}
#[cfg(all(target_arch = "x86_64", not(test)))]
pub(crate) use cards::appeared;
#[cfg(all(target_arch = "x86_64", not(test)))]
use cards::add;
