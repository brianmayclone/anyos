//! Storage discovery, mounts, and late boot handoff into userspace.

use crate::arch;
use crate::boot::{NOGUI, SETUP_MODE};
use crate::boot_info::BootInfo;
use crate::drivers;
use crate::fs;
use crate::ipc;
use crate::net;
use crate::serial_println;
use crate::task;
use core::sync::atomic::Ordering;

pub(super) fn init_storage_and_userspace(
    boot_info: &BootInfo,
    mut acpi_info: Option<arch::x86::acpi::AcpiInfo>,
) -> ! {
    let params = boot_info.boot_params;
    let len = params.iter().position(|&byte| byte == 0).unwrap_or(params.len());
    let params = core::str::from_utf8(&params[..len]).unwrap_or("");
    let esp = params.split_ascii_whitespace()
        .find_map(|token| token.strip_prefix("esp=")?.parse::<u64>().ok());
    let raw_iso = params.split_ascii_whitespace().any(|token| token == "iso_disk");
    let optical_iso = params.split_ascii_whitespace().any(|token| token == "iso_cd");
    let optical = drivers::storage::atapi::is_present() && drivers::storage::atapi::capacity_lba() > 0
        || drivers::storage::ahci::optical::present()
        || drivers::usb::storage::first_cdrom_disk_id().is_some();
    let setup = raw_iso || optical_iso || (SETUP_MODE.load(Ordering::Relaxed) && optical);
    crate::drivers::rsod::stage(&"Root device");
    let esp_id = params.split_ascii_whitespace()
        .find_map(|token| token.strip_prefix("espid="))
        .map(|s| u128::from_str_radix(s, 16).expect("Invalid boot partition ID").to_le_bytes());
    detect_and_register_root_partition(esp, esp_id, setup);

    crate::drivers::rsod::stage(&"Filesystem and block cache");
    fs::blockcache::init();
    serial_println!("  Block cache initialized (8 MiB, 16384 sectors)");
    fs::vfs::init();
    // Discover before mounting devfs: late USB devices must not be auto-mounted
    // as removable volumes while we are still identifying the installer.
    let installer = raw_iso.then(|| {
        crate::drivers::rsod::stage(&"USB installer discovery");
        find_raw_installer(esp)
    });

    // Installer boot must never initialize the destination filesystem.
    if !setup {
        let disk = fs::vfs::root_blockdev_id()
            .and_then(drivers::storage::blockdev::get_device)
            .map_or(0, |dev| u32::from(dev.disk_id));
        fs::vfs::mount("/", fs::vfs::FsType::Fat, disk);
        fs::vfs::mount_boot_if_present();
        if boot_info.boot_mode == 1 && !SETUP_MODE.load(Ordering::Relaxed) {
            fs::vfs::mount_uefi_boot();
        }
    }
    fs::vfs::mount_devfs();
    drivers::storage::async_io::init();
    if let Some(source) = installer {
        SETUP_MODE.store(true, Ordering::Relaxed);
        crate::drivers::rsod::stage(&"USB installer filesystem");
        fs::vfs::mount_installer_disk(&source).expect("Failed to mount raw installer filesystem");
        serial_println!("  Raw ISO installer mounted from disk {} (device {})", source.disk_id, source.id);
    } else {
        crate::drivers::rsod::stage(&"Optical filesystem");
        maybe_mount_cdrom_root();
        assert!(!setup || fs::vfs::has_overlay(), "Installer optical media unavailable");
    }
    if !SETUP_MODE.load(Ordering::Relaxed) {
        try_mount_corefs_partitions();
        drivers::storage::blockdev::mount_secondary_disks();
    }
    crate::boot::reset_root_tmp_dir_or_halt();

    #[cfg(not(test))]
    crate::drivers::rsod::stage(&"Graphics drivers");
    drivers::gpu::video::probe::init(boot_info, acpi_info.as_mut());
    #[cfg(not(test))]
    drivers::network::iwl_wifi::inspect_installed(acpi_info.as_ref(), params);
    #[cfg(not(test))]
    drivers::network::rtw89::inspect_installed(acpi_info.as_ref());
    #[cfg(not(test))]
    drivers::network::wlan::inspect_installed(acpi_info.as_ref());
    crate::drivers::rsod::stage(&"External drivers");
    #[cfg(not(test))]
    drivers::nt::start(acpi_info.as_ref());
    drivers::kdrv::probe_external_drivers();
    #[cfg(not(test))]
    drivers::pci_hotplug::start();
    crate::drivers::rsod::stage(&"User accounts and input");
    task::users::init();
    net::load_config_files();
    drivers::input::vmmouse::init();

    ipc::event_bus::system_emit(ipc::event_bus::EventData::new(
        ipc::event_bus::EVT_BOOT_COMPLETE,
        0,
        0,
        0,
        0,
    ));

    crate::drivers::rsod::stage(&"Secondary CPUs");
    start_application_processors(acpi_info.as_ref());
    drivers::storage::nvme::spread_interrupts();
    // Modules set up data for every processor, so all of them run by now.
    #[cfg(not(test))]
    drivers::gpu::picture::choose(params);
    drivers::module::start(params);
    // Before the desktop asks for acceleration, after modules took their cards.
    #[cfg(not(test))]
    if !SETUP_MODE.load(Ordering::Relaxed) {
        drivers::gpu::intel_fb::native::start(params);
    }

    if !NOGUI.load(Ordering::Relaxed) {
        crate::drivers::rsod::stage(&"System libraries");
        load_boot_dlls();
    }

    super::userspace::start_userspace(boot_info, NOGUI.load(Ordering::Relaxed))
}

fn matches_esp_id(dev: &drivers::storage::blockdev::BlockDevice, wanted: [u8; 16]) -> bool {
    let Some(index) = dev.partition else { return false };
    let Some(disk) = drivers::storage::blockdev::find_device(dev.disk_id, None) else {
        return false;
    };
    let mut buf = [0; 512];
    if !disk.read_sector(1, &mut buf) || &buf[..8] != b"EFI PART"
        || u32::from_le_bytes(buf[84..88].try_into().unwrap()) != 128
    {
        return false;
    }
    let entries = u64::from_le_bytes(buf[72..80].try_into().unwrap());
    let Some(lba) = entries.checked_add(u64::from(index / 4))
        .and_then(|v| u32::try_from(v).ok()) else { return false };
    let offset = usize::from(index % 4) * 128;
    disk.read_sector(lba, &mut buf) && buf[offset + 16..offset + 32] == wanted
        && u64::from_le_bytes(buf[offset + 32..offset + 40].try_into().unwrap()) == dev.start_lba
}

fn detect_and_register_root_partition(esp: Option<u64>, esp_id: Option<[u8; 16]>, setup: bool) {
    use drivers::storage::blockdev;
    use fs::partition::PartitionType;

    let (disk_sectors, disk_label, transport) = {
        let ahci_sectors = drivers::storage::ahci::disk_total_sectors();
        if let Some((sectors, model)) = drivers::storage::primary_nvme() {
            (sectors, model, blockdev::Transport::Nvme)
        } else if ahci_sectors > 0 {
            (ahci_sectors, drivers::storage::ahci::disk_model(), blockdev::Transport::Sata)
        } else {
            (
                drivers::storage::ata::disk_total_sectors(),
                drivers::storage::ata::disk_model(),
                blockdev::Transport::Ata,
            )
        }
    };

    blockdev::register_device(blockdev::BlockDevice {
        transport,
        id: 0,
        disk_id: 0,
        partition: None,
        part_type: PartitionType::Empty,
        start_lba: 0,
        size_sectors: disk_sectors,
        label: disk_label,
    });
    // ATA warm-up read: the first read issued to the IDE/ATA backend
    // right after IDENTIFY DEVICE occasionally returns a zeroed buffer
    // (the DMA transfer completes one command too late).  The later
    // blockdev::scan_and_register_partitions would then see a zero
    // MBR and report "no MBR signature", making the kernel fall back
    // to DEFAULT_PARTITION_LBA and miss all partitions.  A single
    // discarded read before the scan reliably primes the channel.
    // (Phase-5 regression investigation, kept here rather than in
    // the ATA driver so the fix is visible at the call site.)
    {
        let mut warmup = [0u8; 512];
        let _ = drivers::storage::read_sectors(0, 1, &mut warmup);
    }

    blockdev::scan_and_register_partitions(0);
    drivers::storage::add_sata_beside_nvme();

    if setup {
        return;
    }

    let devices = blockdev::list_devices();

    if let Some(id) = esp_id {
        let mut matches = devices.iter().filter(|d| d.part_type == PartitionType::GptEsp
            && d.size_sectors == 31 * 2048 && matches_esp_id(d, id));
        let boot = matches.next().expect("Firmware-selected GPT boot partition unavailable");
        assert!(matches.next().is_none(), "Duplicate boot partition ID");
        let root = devices.iter().find(|d| d.disk_id == boot.disk_id
            && d.part_type == PartitionType::GptBasicData
            && d.start_lba == boot.start_lba + boot.size_sectors)
            .expect("Missing anyOS volume next to the selected EFI partition");
        fs::vfs::set_root_partition_lba(root.start_lba as u32);
        fs::vfs::set_root_blockdev_id(root.id);
        serial_println!("  GPT boot volume on disk {}, root LBA {}", root.disk_id, root.start_lba);
        return;
    }

    // An image written to a drive has the same partition IDs as every other
    // copy, so only its position counts. The first drive comes first.
    let boot_disk = esp
        .and_then(|esp| {
            devices
                .iter()
                .filter(|d| {
                    d.part_type == PartitionType::GptEsp
                        && d.start_lba == esp
                        && devices.iter().any(|root| {
                            root.disk_id == d.disk_id
                                && root.part_type == PartitionType::GptBasicData
                                && root.start_lba == d.start_lba + d.size_sectors
                        })
                })
                .map(|d| d.disk_id)
                .min()
        })
        .unwrap_or(0);

    // Collect all data-carrying partitions on the boot disk in MBR order.
    //
    // Criteria:
    //  - Partition slot assigned (skips the whole-disk pseudo-entry).
    //  - Not a GPT EFI System Partition (ESP is bootloader-only).
    //  - Not CoreFS — CoreFS partitions are mounted separately under
    //    /mnt/corefs* (or /System with the opt-in flag from Phase 1),
    //    not used as the classic Root-FS.
    //
    // The sort key is the partition-table index so we always see the
    // partitions in the same order the MBR lists them, regardless of
    // registration order.
    let mut data_parts: alloc::vec::Vec<&blockdev::BlockDevice> = devices
        .iter()
        .filter(|d| d.disk_id == boot_disk && d.partition.is_some())
        .filter(|d| d.part_type != PartitionType::GptEsp)
        .collect();
    data_parts.sort_by_key(|d| d.partition.unwrap_or(0));

    // A private installer ESP can follow foreign partitions. Resolve its
    // adjacent volume before applying the older single/dual image heuristic.
    let mut private_root = false;
    if let Some(esp) = esp {
        if let Some(boot) = devices.iter().find(|d| d.disk_id == boot_disk
            && d.part_type == PartitionType::GptEsp && d.start_lba == esp
            && d.size_sectors == 31 * 2048 && esp <= u32::MAX as u64
            && fs::fat::esp::Esp::probe(boot_disk, esp as u32, d.size_sectors as u32).is_ok()) {
            let start = esp + boot.size_sectors;
            data_parts.retain(|d| d.start_lba == start && d.part_type == PartitionType::GptBasicData);
            assert!(data_parts.len() == 1, "Missing anyOS partition after installer ESP");
            private_root = true;
        }
    }

    // Single-partition + appended-CoreFS layout detection:
    //   * Slot 0 = exFAT/FAT/NTFS with the full sysroot (the real `/`).
    //   * Slot 1 = CoreFS, appended by tools/anyos_append_corefs.py as an
    //     empty sandbox (Targets.cmake deliberately does NOT populate it
    //     in single-partition mode).
    // Dual-partition + CoreFS-root layout (Phase 6) looks superficially
    // identical in the MBR, but there the boot partition (slot 0) is
    // much smaller than the CoreFS root (slot 1).  Use relative size:
    // if slot 0 is at least as large as slot 1, the CoreFS slot is the
    // appended sandbox — drop it from root selection so the FAT is
    // picked, and suppress the Phase-5c auto-mount as /System (the
    // sandbox is empty and would shadow the real /System on FAT).
    let appended_corefs_sandbox = data_parts.len() >= 2
        && data_parts[1].part_type == PartitionType::CoreFs
        && data_parts[0].part_type != PartitionType::CoreFs
        && data_parts[0].size_sectors >= data_parts[1].size_sectors;
    if appended_corefs_sandbox {
        let sandbox = data_parts.remove(1);
        serial_println!(
            "  Appended CoreFS sandbox detected on sda{} ({} sectors) — not used as root",
            sandbox.partition.unwrap() + 1,
            sandbox.size_sectors
        );
    }

    for dev in &devices {
        if dev.disk_id == boot_disk && dev.partition.is_some() {
            serial_println!(
                "  Partition sda{}: start_lba={} type={}",
                dev.partition.unwrap() + 1,
                dev.start_lba,
                dev.part_type.label()
            );
        }
    }

    // Policy for picking `/` vs `/boot`:
    //
    //  - 0 data partitions: no MBR, fall back to DEFAULT_PARTITION_LBA
    //    (setup mode / legacy CD-booted images).
    //  - 1 data partition: classic single-partition layout — this is
    //    `/`, there is no separate `/boot` mount.
    //  - 2+ data partitions (dual-partition layout, Phase 5): the first
    //    partition is the boot filesystem (kernel assets, boot.cfg,
    //    logo/font) and gets mounted under `/boot`; the second is the
    //    root filesystem (/System, /Applications, /Users, …).  Any
    //    extra data partitions beyond the first two are ignored here
    //    and can still be mounted manually.
    match data_parts.len() {
        0 => {
            serial_println!("  No partition table found, using default LBA 8192");
        }
        1 => {
            let root = data_parts[0];
            fs::vfs::set_root_partition_lba(root.start_lba as u32);
            fs::vfs::set_root_blockdev_id(root.id);
            serial_println!(
                "  Root partition: sda{} (LBA {}, blockdev id={}) — single-partition layout",
                root.partition.unwrap() + 1,
                root.start_lba,
                root.id
            );
        }
        _ => {
            let boot = data_parts[0];
            let root = data_parts[1];
            fs::vfs::set_root_partition_lba(root.start_lba as u32);
            fs::vfs::set_root_blockdev_id(root.id);
            fs::vfs::set_boot_blockdev_id(boot.id);
            serial_println!(
                "  Root partition: sda{} (LBA {}, blockdev id={})",
                root.partition.unwrap() + 1,
                root.start_lba,
                root.id
            );
            serial_println!(
                "  Boot partition: sda{} (LBA {}, blockdev id={}) — dual-partition layout",
                boot.partition.unwrap() + 1,
                boot.start_lba,
                boot.id
            );
        }
    }

    // Phase 5c — auto-activate CoreFS-as-/System when the dual-partition
    // image carries a *separate* CoreFS system partition (MBR type 0xCF)
    // on the boot disk that is not already serving as `/`.  In Phase 6
    // the dual-partition layout can also use CoreFS *as the root*
    // (FAT /boot + CoreFS /), in which case the partition is mounted
    // by the generic root probe and we must NOT also try to attach it
    // under /System — that would be a double mount.
    //
    // Detection: CoreFS counts as "extra system partition" only when it
    // is not the chosen root.  data_parts[1] is the root in dual-
    // partition mode, data_parts[0] in single-partition mode.
    let root_part_lba = match data_parts.len() {
        0 => None,
        1 => Some(data_parts[0].start_lba),
        _ => Some(data_parts[1].start_lba),
    };
    let extra_corefs = !private_root && !appended_corefs_sandbox
        && devices.iter().any(|d| {
            d.disk_id == boot_disk
                && d.partition.is_some()
                && d.part_type == PartitionType::CoreFs
                && Some(d.start_lba) != root_part_lba
        });
    if extra_corefs {
        fs::corefs::enable_mount_as_system();
        serial_println!(
            "  Extra CoreFS partition detected on boot disk — /System will be served from CoreFS"
        );
    }
}

fn try_mount_corefs_partitions() {
    use drivers::storage::blockdev;

    let devices = blockdev::list_devices();
    let root_disk_id = fs::vfs::root_blockdev_id().and_then(blockdev::get_device)
        .map_or(0, |root| root.disk_id);
    let root_lba = fs::vfs::root_partition_lba();
    let mut mount_index: u32 = 0;
    let mut system_mounted = false;
    let want_system_mount = fs::corefs::mount_as_system_enabled();

    for dev in &devices {
        // Skip the "whole-disk" pseudo-entry (partition == None) and any
        // entry that obviously can't host a filesystem (size 0).
        if dev.partition.is_none() || dev.size_sectors == 0 {
            continue;
        }
        // Skip the partition that is already serving as `/` — re-mounting
        // it under /mnt/corefs* or /System would be a duplicate of the
        // root mount the generic FS-probe loop already performed.
        if dev.disk_id == root_disk_id && dev.start_lba as u32 == root_lba {
            continue;
        }
        // Ersten CoreFS-Hit auf der Root-Disk optional nach /System mounten,
        // damit `/System/bin/*`, `/System/lib/*` usw. aus CoreFS bedient
        // werden können. Alle weiteren CoreFS-Partitionen landen wie gehabt
        // unter /mnt/corefs*. Nach VFS-Dispatch verhält sich `/System` wie
        // jeder andere Sub-Mount — siehe `fs::vfs::path::find_submount`.
        let mount_path = if want_system_mount && !system_mounted && dev.disk_id == root_disk_id {
            alloc::string::String::from("/System")
        } else if mount_index == 0 {
            alloc::string::String::from("/mnt/corefs")
        } else {
            alloc::format!("/mnt/corefs{}", mount_index)
        };
        let did_mount = fs::corefs::try_auto_mount_corefs(
            &mount_path,
            dev.disk_id,
            dev.start_lba as u32,
            dev.size_sectors,
            dev.id as u32,
        );
        if did_mount {
            if mount_path == "/System" {
                system_mounted = true;
            } else {
                mount_index += 1;
            }
        }
    }
}

/// Select the raw installer by its MBR signature, ISO identifier and, when
/// supplied by UEFI, the exact ESP offset of the booted medium.
fn find_raw_installer(esp: Option<u64>) -> drivers::storage::blockdev::BlockDevice {
    use crate::arch::x86::pit::{delay_ms, get_ticks, TICK_HZ};
    use drivers::storage::blockdev::{self, Transport};

    let start = get_ticks();
    for attempt in 0..=50 {
        if attempt != 0 {
            // usb_poll is spawned only after mounting root. A newly connected
            // xHCI port needs separate discovery and debounce passes.
            delay_ms(200);
            drivers::usb::poll_all_controllers();
            drivers::usb::hub::poll_all(true);
        }
        let mut source = None;
        let mut usb_disks = 0;
        let mut reason = "No USB disk detected";
        for dev in blockdev::list_devices() {
            if dev.partition.is_some() || dev.size_sectors == 0
                || Some(dev.disk_id) == drivers::usb::storage::first_cdrom_disk_id()
            {
                continue;
            }
            let usb = dev.transport == Transport::Usb;
            if usb {
                usb_disks += 1;
            } else if attempt != 0 {
                // Don't keep probing unrelated internal disks.
                continue;
            }
            let mut mbr = [0u8; 512];
            let mut pvd = [0u8; 2048];
            let failure = if !dev.read_sector(0, &mut mbr) {
                "Cannot read sector 0"
            } else if &mbr[440..444] != b"ANYO" || mbr[450] != 0xef
                || &mbr[510..512] != b"\x55\xaa"
            {
                "Missing anyOS disk signature"
            } else if esp.is_some_and(|expected| {
                u64::from(u32::from_le_bytes(mbr[454..458].try_into().unwrap())) != expected
            }) {
                "EFI partition offset mismatch"
            } else if !dev.read_sectors(64, 4, &mut pvd) {
                "Cannot read ISO descriptor"
            } else if &pvd[..7] != b"\x01CD001\x01"
                || !core::str::from_utf8(&pvd[40..72]).is_ok_and(|s| s.trim() == "ANYOS_LIVE")
            {
                "Invalid installer ISO descriptor"
            } else {
                assert!(source.is_none(), "Multiple matching raw installer media");
                source = Some(dev);
                continue;
            };
            if usb {
                reason = failure;
                if attempt == 0 || attempt % 10 == 0 {
                    serial_println!("  Installer USB disk {}: {}", dev.disk_id, failure);
                }
            }
        }
        if let Some(disk) = source {
            serial_println!("  Installer found after {} USB rescans", attempt);
            return disk;
        }
        if attempt == 0 {
            serial_println!("  Waiting for installer USB disk (up to 10 seconds)");
        }
        if attempt == 50 || get_ticks().wrapping_sub(start) >= 10 * TICK_HZ {
            let devices = drivers::usb::devices();
            let storage = devices.iter().filter(|d| d.interfaces.iter().any(|i| i.class == 8)).count();
            panic!("Installer missing: {}. USB devices={}, storage={}, disks={}. Try another USB port.",
                reason, devices.len(), storage, usb_disks);
        }
    }
    unreachable!()
}

fn maybe_mount_cdrom_root() {
    let ide_cd =
        drivers::storage::atapi::is_present() && drivers::storage::atapi::capacity_lba() > 0;
    let ahci_cd = drivers::storage::ahci::optical::present();
    serial_println!("  CD-ROM: IDE={} AHCI={}", ide_cd, ahci_cd);

    let usb_cd = drivers::usb::storage::first_cdrom_disk_id().is_some();
    if !(ide_cd || ahci_cd || usb_cd) {
        return;
    }

    if fs::vfs::has_root_fs() {
        fs::vfs::mount("/mnt/cdrom0", fs::vfs::FsType::Iso9660, u32::MAX);
        return;
    }

    serial_println!("  No disk filesystem detected, using ISO 9660 as root filesystem");
    fs::vfs::remove_mount("/");
    fs::vfs::mount("/", fs::vfs::FsType::Iso9660, u32::MAX);
    fs::vfs::enable_overlay();
    SETUP_MODE.store(true, Ordering::Relaxed);
    crate::drivers::serial::set_verbose(true);
    serial_println!("  CD-ROM boot detected - entering setup mode (verbose enabled)");
}

fn start_application_processors(acpi_info: Option<&arch::x86::acpi::AcpiInfo>) {
    if let Some(info) = acpi_info {
        if info.processors.len() > 1 {
            arch::x86::smp::start_aps(&info.processors);
        }
    }
}

fn load_boot_dlls() {
    const DLLS: [(&str, u64); 4] = [
        ("/Libraries/uisys.dlib", 0x0400_0000u64),
        ("/Libraries/libimage.dlib", 0x0410_0000u64),
        ("/Libraries/librender.dlib", 0x0430_0000u64),
        ("/Libraries/libcompositor.dlib", 0x0438_0000u64),
    ];

    for (path, base) in DLLS {
        let name = path.rsplit('/').next().unwrap_or(path);
        match task::dll::load_dll(path, base) {
            Ok(pages) => serial_println!("[OK] {}: {} pages", name, pages),
            Err(err) => serial_println!("[WARN] {} not loaded: {}", name, err),
        }
    }
}
