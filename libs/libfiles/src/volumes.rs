//! Shared view of public mounts for Finder and the desktop service.
//! The device ID in list_mounts refers to a partition, not the physical disk.
use alloc::{format, string::String, vec::Vec};
#[cfg(not(test))]
use anyos_std::{fs, ipc, sys};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Volume {
    pub name: String,
    pub mount_path: String,
    pub fs_type: String,
    pub network: bool,
    pub removable: bool,
    pub transport: u8,
    pub disk_id: u32,
    pub device_id: Option<u8>,
}

/// In place of a disk number, as `sys::DISC`: the disc in the drive. An ISO
/// file is a disc without this number.
const DISC: u32 = 255;

impl Volume {
    pub fn can_eject(&self) -> bool {
        self.network || self.is_disc() || self.removable && self.disk_id != 0
    }

    fn is_disc(&self) -> bool {
        self.fs_type.eq_ignore_ascii_case("iso9660")
    }

    #[cfg(not(test))]
    pub fn eject(&self) -> bool {
        // Refresh identities before acting on a menu that may have been open
        // while the volume disappeared or another device took its place.
        if !self.can_eject() || !discover_volumes().contains(self) {
            return false;
        }
        if self.network || self.is_disc() && self.disk_id != DISC {
            fs::umount(&self.mount_path) == 0
        } else {
            sys::disk_eject(self.disk_id) == 0
        }
    }
}

#[cfg(not(test))]
use anyos_std::i18n::t as tr;
#[cfg(test)]
fn tr(name: &str) -> &str {
    name
}

/// Some drives name their maker twice ("QEMU QEMU HARDDISK").
fn without_repeated_maker(model: &str) -> &str {
    match model.split_once(' ') {
        Some((maker, rest)) if rest.split(' ').next() == Some(maker) => rest,
        _ => model,
    }
}

fn parse_mounts(mounts: &str, devices: &[u8]) -> Vec<Volume> {
    let mut list = Vec::new();
    for line in mounts.split_terminator('\n') {
        let mut fields = line.split('\t');
        let Some(path) = fields.next() else { continue };
        let Some(fs_type) = fields.next() else {
            continue;
        };
        let device = fields.next().and_then(|s| s.parse::<u32>().ok());
        let device_id = device.and_then(|id| u8::try_from(id).ok());
        let Some(name) = path.rsplit('/').next().filter(|s| !s.is_empty()) else {
            continue;
        };
        let network = fs_type.eq_ignore_ascii_case("smb");
        let cd = fs_type.eq_ignore_ascii_case("iso9660");
        if !(network || cd || path.starts_with("/Volumes/") || path.starts_with("/mnt/") || path.starts_with("/media/")) {
            continue;
        }
        let record = devices.chunks_exact(64).find(|r| Some(r[0]) == device_id);
        let disk_id = if cd && device == Some(u32::MAX) { DISC } else { record.map_or(0, |r| r[1] as u32) };
        let removable = !network && record.is_some_and(|r| r[3] & 1 != 0);
        let mut label = String::from(name);
        if cd {
            // An ISO file is a drive with the name of the file.
            label = String::from(path.strip_prefix("/Volumes/").unwrap_or("CD/DVD"));
        } else if let Some(record) = record.filter(|_| path.starts_with("/Volumes/disk")) {
            let model = &record[24..64];
            let end = model.iter().position(|&b| b == 0).unwrap_or(model.len());
            let model = core::str::from_utf8(&model[..end]).unwrap_or("").trim();
            let title = if model.is_empty() || model.starts_with("disk") {
                if removable {
                    tr("USB drive")
                } else {
                    tr("Disk")
                }
            } else {
                without_repeated_maker(model)
            };
            label = if record[2] == 255 {
                format!("{} {}", title, disk_id)
            } else {
                format!("{} {}.{}", title, disk_id, record[2] as u32 + 1)
            };
        }
        list.push(Volume {
            name: label,
            mount_path: String::from(path),
            fs_type: String::from(fs_type),
            network,
            removable,
            transport: record.map_or(0, |r| r[4]),
            disk_id,
            device_id,
        });
    }
    list
}

#[cfg(not(test))]
const MOUNT_BUFFER: usize = 16384;

/// Limit automatic reads to known local mounts.
/// Consult the live mount table, even before the sidebar has been rebuilt.
fn local_folder(mounts: &str, path: &str) -> bool {
    if !mounts.ends_with('\n') || !path.starts_with('/') || path.contains("//")
        || path.split('/').any(|part| matches!(part, "." | "..")) {
        return false;
    }
    let mut local = false;
    for line in mounts.lines() {
        let Some((mount, rest)) = line.split_once('\t') else { return false };
        let Some((kind, _)) = rest.split_once('\t') else { return false };
        let mount = mount.trim_end_matches('/');
        if path.get(..mount.len()).is_some_and(|p| p.eq_ignore_ascii_case(mount))
            && matches!(path.as_bytes().get(mount.len()), None | Some(b'/')) {
            if !matches!(kind, "exfat" | "fat16" | "iso9660" | "ntfs" | "devfs" | "overlay") {
                return false;
            }
            local = true;
        }
    }
    local
}

#[cfg(not(test))]
pub fn local(path: &str) -> bool {
    with_mounts(|mounts| Some(local_folder(mounts, path))).unwrap_or(false)
}

// Match the longest complete path component, in the same spelling as the VFS.
fn mount_for<'a>(mounts: &'a str, path: &str) -> Option<(&'a str, &'a str)> {
    mounts
        .split_terminator('\n')
        .filter_map(|line| line.split_once('\t'))
        .filter(|(mount, _)| {
            let mount = mount.trim_end_matches('/');
            path.strip_prefix(mount).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
        .max_by_key(|(mount, _)| mount.len())
}

/// Optical media and the boot partition can be read, but not changed.
fn is_read_only(mounts: &str, path: &str) -> bool {
    mount_for(mounts, path)
        .is_some_and(|(mount, rest)| mount == "/boot" || rest.split('\t').next() == Some("iso9660"))
}

fn on_exfat(mounts: &str, path: &str) -> Option<bool> {
    if !mounts.ends_with('\n') {
        return None;
    }
    let (_, fields) = mount_for(mounts, path)?;
    Some(fields.split_once('\t')?.0 == "exfat")
}

// Other filesystems can report Unix bits in the same stat field.
pub(crate) fn native_copy(mounts: &str, src: &str, dst: &str) -> Option<bool> {
    Some(on_exfat(mounts, src)? && on_exfat(mounts, dst)?)
}

/// A folder keeps its place while a drive is mounted in it.
fn has_mount(mounts: &str, path: &str) -> bool {
    mounts
        .split_terminator('\n')
        .filter_map(|line| line.split('\t').next())
        .any(|mount| mount.strip_prefix(path).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')))
}

#[cfg(not(test))]
fn ask_mounts(check: impl Fn(&str) -> bool) -> bool {
    read_mounts(check).unwrap_or(false)
}

#[cfg(not(test))]
pub(crate) fn with_mounts<T>(check: impl FnOnce(&str) -> Option<T>) -> Option<T> {
    // list_mounts reserves one byte for NUL. A full buffer may omit a mount.
    read_mounts(|mounts| if mounts.len() < MOUNT_BUFFER - 1 { check(mounts) } else { None })?
}

#[cfg(not(test))]
fn read_mounts<T>(check: impl FnOnce(&str) -> T) -> Option<T> {
    let mut buf = [0; MOUNT_BUFFER];
    let n = fs::list_mounts(&mut buf) as usize;
    buf.get(..n)
        .and_then(|bytes| core::str::from_utf8(bytes).ok())
        .map(check)
}

#[cfg(not(test))]
pub fn read_only(path: &str) -> bool {
    ask_mounts(|mounts| is_read_only(mounts, path))
}

#[cfg(not(test))]
pub fn in_use(path: &str) -> bool {
    ask_mounts(|mounts| has_mount(mounts, path))
}

#[cfg(not(test))]
pub fn discover_volumes() -> Vec<Volume> {
    let mut buf = [0; MOUNT_BUFFER];
    let n = fs::list_mounts(&mut buf) as usize;
    let Some(bytes) = buf.get(..n) else {
        return Vec::new();
    };
    let Ok(text) = core::str::from_utf8(bytes) else {
        return Vec::new();
    };
    let mut devices = [0; 64 * 256];
    let count = sys::disk_list(&mut devices) as usize;
    let available = if count <= 256 { count * 64 } else { 0 };
    parse_mounts(text, &devices[..available])
}

#[cfg(not(test))]
pub fn mounts_changed(subscription: u32) -> bool {
    let mut event = [0; 5];
    let mut changed = false;
    for _ in 0..64 {
        if !ipc::evt_sys_poll(subscription, &mut event) {
            break;
        }
        // EVT_VOLUME_MOUNTED / UNMOUNTED / EJECTED
        changed |= matches!(event[0], 0x32..=0x34);
    }
    changed
}

#[cfg(not(test))]
pub fn desktop_path() -> Option<String> {
    anyos_std::user_dirs::home().map(|home| format!("{home}/Desktop"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_copy_native_modes_between_exfat_volumes() {
        let mounts = "/\texfat\t1\n/boot\tfat16\t2\n/mnt/usb\texfat\t3\n/share\tsmb\t4\n";
        // ESP files report Unix 0644. It is not a native 0x1a4 mode.
        assert_eq!(native_copy(mounts, "/boot/kernel", "/local/a"), Some(false));
        assert_eq!(native_copy(mounts, "/share/a", "/local/a"), Some(false));
        assert_eq!(native_copy(mounts, "/local/a", "/share/a"), Some(false));
        assert_eq!(native_copy(mounts, "/mnt/usb/a", "/local/a"), Some(true));
    }
    #[test]
    fn native_copy_volume() {
        let mounts = "/mnt/files/usb\texfat\t2\n/\texfat\t1\n/mnt/files\tsmb\t0\n/remote\tfuse\t3\n";
        assert_eq!(on_exfat(mounts, "/mnt/files/usb/a"), Some(true));
        assert_eq!(on_exfat(mounts, "/mnt/files/a"), Some(false));
        assert_eq!(on_exfat(mounts, "/MNT/files/a"), Some(true));
        assert_eq!(on_exfat(mounts, "/mnt/files2/a"), Some(true));
        assert_eq!(on_exfat(mounts, "/remote/a"), Some(false));
        assert_eq!(on_exfat("/\texfat\t1\n/mnt", "/mnt/a"), None);
    }
    #[test]
    fn focus_refresh_only_on_local_mounts() {
        let mounts = "/\texfat\t1\n/Volumes/disk\tntfs\t2\n/Volumes/a\tsmb\t0\n/mnt/share\tsmb\t0\n/remote\tfuse\t0\n";
        for path in ["/", "/Users/me/Downloads", "/Volumes/disk/a", "/Volumes/ab", "/mnt/shared"] {
            assert!(local_folder(mounts, path), "{path}");
        }
        for path in ["/Volumes/a", "/Volumes/a/", "/Volumes/A/docs", "/mnt/share/a/b", "/remote",
                     "/dir/../Volumes/a", "/Volumes//a", "relative"] {
            assert!(!local_folder(mounts, path), "{path}");
        }
        assert!(!local_folder("", "/"));
        assert!(!local_folder("/\texfat\t1\n/Volumes/a\tsm", "/Volumes/a"));
    }

    #[test]
    fn folders_with_a_drive_in_them() {
        let mounts = "/\texfat\t1\n/Users/a/work/disk\texfat\t7\n";
        for path in ["/Users/a/work", "/Users/a/work/disk"] {
            assert!(has_mount(mounts, path), "{path}");
        }
        for path in ["/Users/a/wo", "/Users/a/work/disk/file", "/Users/b"] {
            assert!(!has_mount(mounts, path), "{path}");
        }
    }
    #[test]
    fn internal_mounts_hidden_usb_eject_by_disk_id() {
        let mut devices = [0u8; 128];
        devices[0..4].copy_from_slice(&[7, 2, 1, 1]);
        devices[4] = 3;
        devices[24..27].copy_from_slice(b"USB");
        devices[64..68].copy_from_slice(&[8, 3, 255, 0]);
        let list=parse_mounts("/\texfat\t1\n/boot\tfat16\t2\n/dev\tdevfs\t0\n/Volumes/disk2p2\texfat\t7\n/Volumes/disk3\tfat\t8\n/mnt/files\tsmb\t0\n",&devices);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].name, "USB 2.2");
        assert_eq!(list[0].disk_id, 2);
        assert_eq!(list[0].transport, 3);
        assert!(list[0].can_eject());
        assert!(!list[1].can_eject());
        assert!(list[2].network);
    }
    #[test]
    fn optical_media_and_boot_partition_are_read_only() {
        let mounts = "/\texfat\t1\n/boot\tfat16\t2\n/Volumes/disk2p1\tfat16\t7\n/Volumes/disk2p10\texfat\t8\n/mnt/cdrom0\tiso9660\t0\n";
        for path in ["/boot", "/boot/a", "/mnt/cdrom0/x"] {
            assert!(is_read_only(mounts, path), "{path}");
        }
        for path in ["/", "/Users/me", "/Volumes/disk2p1/a/b", "/Volumes/disk2p10/a", "/Volumes"] {
            assert!(!is_read_only(mounts, path), "{path}");
        }
    }
    #[test]
    fn the_maker_is_named_once() {
        assert_eq!(without_repeated_maker("QEMU QEMU HARDDISK"), "QEMU HARDDISK");
        assert_eq!(without_repeated_maker("QEMU"), "QEMU");
        assert_eq!(without_repeated_maker("SD/SDHC Card"), "SD/SDHC Card");
    }
    #[test]
    fn never_infer_ejectable_from_name() {
        let list = parse_mounts(
            "/Volumes/disk99p2\texfat\t87\n/mnt/cdrom0\tiso9660\t4294967295\n/Volumes/My Disc\tiso9660\t16385\n",
            &[],
        );
        assert!(!list[0].can_eject());
        assert_eq!(list[1].name, "CD/DVD");
        assert!(list[1].can_eject());
        assert_eq!((list[1].disk_id, list[2].disk_id), (DISC, 0));
        assert_eq!(list[2].name, "My Disc");
        assert!(list[2].can_eject() && !list[2].network);
    }
}
