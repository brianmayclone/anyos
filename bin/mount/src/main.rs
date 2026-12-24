#![no_std]
#![no_main]

anyos_std::entry!(main);

/// Filesystem type constants (must match kernel mount_fs() dispatch).
const FS_TYPE_FAT: u32 = 0;
const FS_TYPE_ISO9660: u32 = 1;
const FS_TYPE_SMB: u32 = 5;
const FS_TYPE_COREFS: u32 = 6;
const FS_TYPE_SQUASHFS: u32 = 8;

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let args = anyos_std::process::args(&mut args_buf);

    if args.contains("--help") {
        anyos_std::println!("mount - Mount a filesystem");
        anyos_std::println!("");
        anyos_std::println!("Usage: mount [-t TYPE] DEVICE MOUNTPOINT");
        anyos_std::println!("       mount                (list mounts)");
        anyos_std::println!("");
        anyos_std::println!("Network block: -t iscsi iscsi://IP:3260/IQN?lun=0&fs=auto&part=1 /mnt/data");
        anyos_std::println!("               -t nvme-tcp nvme+tcp://IP:4420/NQN?nsid=1&fs=auto&part=1 /mnt/data");
        anyos_std::println!("No formatting is performed. Quote URIs containing shell metacharacters.");
        anyos_std::println!("Options:");
        anyos_std::println!("  -t TYPE   Filesystem type:");
        anyos_std::println!("              fat, vfat     FAT/exFAT filesystem");
        anyos_std::println!("              iso9660, iso  ISO 9660 (CD-ROM)");
        anyos_std::println!("              smb, cifs     SMB/CIFS network share");
        anyos_std::println!("              squashfs      Read-only file image under /mnt/<name>");
        anyos_std::println!("              corefs        CoreFS filesystem");
        anyos_std::println!("");
        anyos_std::println!("Examples:");
        anyos_std::println!(
            "  mount -t corefs 3 /mnt/data         Mount CoreFS partition (device ID)"
        );
        anyos_std::println!(
            "  mount -t corefs /dev/sdc1 /mnt/data Mount CoreFS partition (device path)"
        );
        anyos_std::println!(
            "  mount -t fat 2 /mnt/usb             Mount FAT partition (device ID)"
        );
        anyos_std::println!(
            "  mount -t fat /dev/sdb1 /mnt/usb     Mount FAT partition (device path)"
        );
        anyos_std::println!("  mount -t squashfs /hello.snap /mnt/snap");
        anyos_std::println!("  mount -t smb //10.0.0.1/share /mnt/share");
        anyos_std::println!("");
        anyos_std::println!("Devices can be given as numeric IDs ('lsblk', 'sysinfo --disks')");
        anyos_std::println!("or as paths like /dev/sda1, /dev/sdc, /dev/hd0p1.");
        return;
    }

    if args.is_empty() {
        // No arguments: list all mount points
        let mut buf = [0u8; 2048];
        let n = anyos_std::fs::list_mounts(&mut buf);
        if n == u32::MAX {
            anyos_std::println!("mount: failed to list mount points");
            return;
        }
        if n == 0 {
            anyos_std::println!("No filesystems mounted.");
            return;
        }
        // Parse and display "path\tfstype\tdev_id\n" entries
        if let Ok(text) = core::str::from_utf8(&buf[..n as usize]) {
            for line in text.lines() {
                if line.is_empty() {
                    continue;
                }
                let mut parts = line.splitn(3, '\t');
                let path = parts.next().unwrap_or("");
                let fstype = parts.next().unwrap_or("unknown");
                anyos_std::println!("{} type {}", path, fstype);
            }
        }
        return;
    }

    // Parse arguments: mount [-t fstype] device mountpoint
    // Or:              mount -t iso9660 /dev/cdrom0 /mnt/cdrom0
    let args_str = args.trim();
    let parsed=anyos_std::args::tokenize(args_str);
    let mut tokens=parsed.iter().map(|s|s.as_str());

    let mut fs_type_str: Option<&str> = None;
    let mut device: Option<&str> = None;
    let mut mount_point: Option<&str> = None;

    while let Some(tok) = tokens.next() {
        if tok == "-t" {
            fs_type_str = tokens.next();
            if fs_type_str.is_none(){anyos_std::println!("mount: -t requires a type");anyos_std::process::exit(1);}
        } else if tok.starts_with('-') {
            anyos_std::println!("mount: unknown option {}",tok);anyos_std::process::exit(1);
        } else if device.is_none() {
            device = Some(tok);
        } else if mount_point.is_none() {
            mount_point = Some(tok);
        }else{anyos_std::println!("mount: too many arguments");anyos_std::process::exit(1);}
    }

    let (device, mount_point_str) = match (device, mount_point) {
        (Some(d), Some(m)) => (d, anyos_std::String::from(m)),
        (Some(d), None) => {
            // Auto-generate mount point for SMB: //ip/share → /mnt/share
            if d.starts_with("//") {
                let stripped = &d[2..]; // ip/share
                let share = if let Some(pos) = stripped.find('/') {
                    &stripped[pos + 1..]
                } else {
                    stripped
                };
                let mut mp = anyos_std::String::from("/mnt/");
                mp.push_str(share);
                (d, mp)
            } else {
                anyos_std::println!("Usage: mount [-t fstype] device mountpoint");
                anyos_std::println!("       mount                (list mounts)");
                anyos_std::println!("Types: fat, iso9660, smb");
                return;
            }
        }
        _ => {
            anyos_std::println!("Usage: mount [-t fstype] device mountpoint");
            anyos_std::println!("       mount                (list mounts)");
            anyos_std::println!("Types: fat, exfat, iso9660, smb, corefs, squashfs");
            return;
        }
    };

    let fs_type = match fs_type_str {
        Some("fat") | Some("fat16") | Some("vfat") | Some("exfat") => FS_TYPE_FAT,
        Some("iso9660") | Some("iso") | Some("cdrom") => FS_TYPE_ISO9660,
        Some("smb") | Some("cifs") | Some("samba") => FS_TYPE_SMB,
        Some("squashfs") => FS_TYPE_SQUASHFS,
        Some("corefs") => FS_TYPE_COREFS,
        Some("iscsi") => 9,
        Some("nvme-tcp") | Some("nvme") => 10,
        Some(other) => {
            anyos_std::println!("mount: unknown filesystem type '{}'", other);
            anyos_std::println!("Supported types: fat, exfat, iso9660, smb, corefs, squashfs");
            return;
        }
        None => {
            // Try to auto-detect from device name
            if device.starts_with("iscsi://") {9} else if device.starts_with("nvme+tcp://") {10} else if device.contains("cdrom") || device.contains("dvd") {
                FS_TYPE_ISO9660
            } else if device.starts_with("//") {
                FS_TYPE_SMB
            } else {
                anyos_std::println!("mount: specify filesystem type with -t");
                anyos_std::println!("Supported types: fat, exfat, iso9660, smb, corefs, squashfs");
                return;
            }
        }
    };

    let result = anyos_std::fs::mount(&mount_point_str, device, fs_type);
    if result != 0 {
        anyos_std::println!("mount: failed to mount {} on {}", device, mount_point_str);
        anyos_std::process::exit(1);
    }
}

/// Simple space-delimited token iterator for argument parsing.
struct TokenIter<'a> {
    remaining: &'a str,
}

impl<'a> TokenIter<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            remaining: s.trim(),
        }
    }

    fn next(&mut self) -> Option<&'a str> {
        let s = self.remaining.trim_start();
        if s.is_empty() {
            return None;
        }
        if let Some(pos) = s.find(' ') {
            let token = &s[..pos];
            self.remaining = &s[pos + 1..];
            Some(token)
        } else {
            let token = s;
            self.remaining = "";
            Some(token)
        }
    }
}
