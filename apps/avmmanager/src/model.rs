//! Saved machines contain only configuration. Disks and boot media are external.
use alloc::{format, string::String, vec::Vec};
use core::fmt::Write;

pub const MAX_MACHINES: usize = 32;
/// Guest memory in MiB that the machine supports.
pub const MIN_RAM: u32 = *crate::systems::MEMORY_MIB.start();
pub const MAX_RAM: u32 = *crate::systems::MEMORY_MIB.end();
pub const MAX_CPUS: u32 = 16;
/// Memory and processors offered in the settings.
pub const RAM: [u32; 12] = [256, 512, 1024, 1536, 2048, 3072, 4096, 6144, 8192, 12288, 16384, 32768];
/// The choices that leave at least a quarter of this computer's memory to anyOS.
pub fn ram_choices(computer_mib: u32) -> &'static [u32] {
    let fitting = RAM.iter().take_while(|ram| **ram <= computer_mib / 4 * 3).count();
    &RAM[..fitting.max(1)]
}
pub const CPUS: [u32; 7] = [1, 2, 3, 4, 6, 8, 16];
/// Capacities of new disks in GiB.
pub const DISKS: [u32; 6] = [8, 16, 32, 64, 96, 128];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    Kernel,
    Linux,
    Windows,
    CustomIso,
}

impl Source {
    pub fn from_index(index: u32) -> Option<Source> {
        match index {
            0 => Some(Self::Kernel),
            1 => Some(Self::Linux),
            2 => Some(Self::Windows),
            3 => Some(Self::CustomIso),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Kernel => "Linux",
            Self::Linux => "Linux ISO",
            Self::Windows => "Windows",
            Self::CustomIso => "Custom ISO",
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Machine {
    pub source: Source,
    /// Identifier from `libavm::systems`, or empty in older profiles.
    pub system: String,
    pub name: String,
    pub medium: String,
    pub initrd: String,
    pub disk: String,
    pub disk2: String,
    pub disk3: String,
    pub nics: [u8; 2],
    pub append: String,
    pub ram: u32,
    pub cpus: u32,
    pub iso_first: bool,
    /// Starts with UEFI instead of a BIOS. An installed system needs what it was
    /// installed with.
    pub uefi: bool,
    /// With UEFI: only signed systems start, and there is a security chip.
    pub secure: bool,
    /// Attaches virtio disks. A system that was installed without them may miss
    /// the driver at its start.
    pub fast_devices: bool,
    /// Programs in the guest can draw in 3D with Vulkan.
    pub acceleration: bool,
    /// Copied text goes to the guest and back.
    pub clipboard: bool,
    /// The guest can record, anyOS asks each time.
    pub microphone: bool,
    /// Loudness in percent
    pub volume: u8,
}

impl Machine {
    /// `base`, or with a number if another machine has this name.
    pub fn free_name(base: &str, existing: &[Self]) -> String {
        let taken = |name: &str| existing.iter().any(|m| m.name.eq_ignore_ascii_case(name));
        let mut name = String::from(base);
        let mut n = 2;
        while taken(&name) {
            name = format!("{} {}", base, n);
            n += 1;
        }
        name
    }

    pub fn new() -> Self {
        Self {
            source: Source::Kernel,
            system: String::new(),
            name: String::from("Linux"),
            medium: String::new(),
            initrd: String::new(),
            disk: String::new(),
            disk2: String::new(),
            disk3: String::new(),
            nics: [1, 0],
            append: String::new(),
            ram: 256,
            cpus: 1,
            iso_first: false,
            uefi: false,
            secure: false,
            fast_devices: false,
            acceleration: false,
            clipboard: false,
            microphone: false,
            volume: 100,
        }
    }

    /// The file for the settings of the UEFI firmware lies next to the disk.
    fn uefi_file(&self) -> String {
        self.beside("nvram")
    }

    fn beside(&self, kind: &str) -> String {
        let end = self.disk.rfind('.').unwrap_or(self.disk.len());
        format!("{}.{}", &self.disk[..end], kind)
    }

    pub fn paths(&self) -> [&str; 5] {
        [
            &self.medium,
            &self.initrd,
            &self.disk,
            &self.disk2,
            &self.disk3,
        ]
    }

    pub fn can_eject_and_boot(&self) -> bool {
        self.source != Source::Kernel && !self.medium.is_empty() && !self.disk.is_empty()
    }

    /// Disconnect only the virtual DVD. No guest or host file is changed.
    pub fn eject_and_boot(&mut self) -> bool {
        if !self.can_eject_and_boot() {
            return false;
        }
        self.medium.clear();
        self.iso_first = false;
        true
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.name.trim().is_empty() || self.name.len() > 64 || !clean(&self.name) {
            return Err("Choose a shorter machine name.");
        }
        if !(MIN_RAM..=MAX_RAM).contains(&self.ram)
            || self.ram % 128 != 0
            || !(1..=MAX_CPUS).contains(&self.cpus)
        {
            return Err("Choose memory and 1 to 16 processors.");
        }
        if self.uefi && (self.source == Source::Kernel || self.disk.is_empty()) {
            return Err("UEFI needs a disk.");
        }
        if self.secure && !self.uefi {
            return Err("Secure Boot needs UEFI.");
        }
        if self.source == Source::Kernel && self.ram > crate::systems::DIRECT_MIB {
            return Err("A kernel without installation can use at most 3 GB.");
        }
        if self.append.len() > 192 || !clean(&self.append) {
            return Err("Check the kernel arguments.");
        }
        if self.nics.iter().any(|&v| v > 3) || self.nics[0] != 0 && self.nics[0] == self.nics[1] {
            return Err("Choose a different network for each adapter.");
        }
        if self.system.len() > 32
            || !self.system.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err("Choose a system.");
        }
        let paths = self.paths();
        for (i, p) in paths.iter().enumerate() {
            if p.is_empty() {
                continue;
            }
            if p.len() > 255
                || !p.starts_with('/')
                || !clean(p)
                || p.trim() != *p
                || p.split('/').skip(1).any(|s| matches!(s, "" | "." | ".."))
                || p.starts_with("/dev/")
            {
                return Err("A file was not found. Choose it with the button next to the field.");
            }
            if i >= 2
                && ![".avmdisk", ".raw", ".img"].iter().any(|ext| {
                    p.get(p.len().saturating_sub(ext.len())..)
                        .is_some_and(|s| s.eq_ignore_ascii_case(ext))
                })
            {
                return Err("Choose a dedicated .avmdisk, .img or .raw image.");
            }
            if paths[..i].iter().any(|other| p.eq_ignore_ascii_case(other)) {
                return Err("Choose a different file for each drive.");
            }
        }
        if (!self.disk2.is_empty() || !self.disk3.is_empty()) && self.disk.is_empty() {
            return Err("Select a system disk first.");
        }
        if self.source == Source::Kernel {
            if self.medium.is_empty() {
                return Err("Choose a Linux kernel.");
            }
            if self.iso_first {
                return Err("Check the boot order.");
            }
        } else {
            if self.source == Source::CustomIso {
                if !self.medium.is_empty() && !self.medium.to_ascii_lowercase().ends_with(".iso") {
                    return Err("Choose an installation ISO.");
                }
                if self.disk.is_empty() {
                    return Err("Select a system disk first.");
                }
            }
            if !self.initrd.is_empty() || !self.append.is_empty() {
                return Err("Check the installation media.");
            }
            if self.iso_first && self.medium.is_empty() {
                return Err("Choose an installation ISO.");
            }
            if !self.iso_first && self.disk.is_empty() {
                return Err("Choose a boot disk or start from ISO.");
            }
        }
        Ok(())
    }

    /// The CLI consumes a line-oriented UTF-8 snapshot. It never interprets a shell command.
    pub fn boot_config(&self) -> Result<String, &'static str> {
        self.validate()?;
        let mut out = format!("memory={}\ncpus={}\n", self.ram, self.cpus);
        if self.source != Source::Kernel && self.nics != [1, 0] {
            let _ = writeln!(out, "nics={},{}", self.nics[0], self.nics[1]);
        }
        for (key, value) in [
            ("disk", &self.disk),
            ("disk2", &self.disk2),
            ("disk3", &self.disk3),
        ] {
            if !value.is_empty() {
                let _ = writeln!(out, "{}={}", key, value);
            }
        }
        if self.source == Source::Kernel {
            let _ = writeln!(out, "kernel={}", self.medium);
            if !self.initrd.is_empty() {
                let _ = writeln!(out, "initrd={}", self.initrd);
            }
            if !self.append.is_empty() {
                let _ = writeln!(out, "append={}", self.append);
            }
        } else {
            let _ = writeln!(out, "boot={}", if self.iso_first { "iso" } else { "disk" });
            if !self.medium.is_empty() {
                let _ = writeln!(out, "iso={}", self.medium);
            }
            if self.uefi {
                let _ = writeln!(out, "uefi={}", self.uefi_file());
            }
            if self.secure {
                let _ = writeln!(out, "secure=yes\ntpm={}", self.beside("tpm"));
            }
            if crate::systems::by_id(&self.system).family.local_clock() {
                out.push_str("clock=local\n");
            }
            if crate::systems::by_id(&self.system).family.virtio_graphics() {
                out.push_str("graphics=virtio\n");
                if self.acceleration {
                    out.push_str("acceleration=yes\n");
                }
            }
            if self.fast_devices {
                out.push_str("disks=virtio\nnetwork=virtio\n");
            }
            if self.clipboard {
                out.push_str("clipboard=yes\n");
            }
            if self.microphone {
                out.push_str("microphone=yes\n");
            }
            if self.volume != 100 {
                let _ = writeln!(out, "volume={}", self.volume);
            }
        }
        Ok(out)
    }
}

fn clean(s: &str) -> bool {
    !s.chars().any(|c| c.is_control())
}

// Hex encoding keeps delimiters unambiguous in the versioned library
// snapshot and preserves arbitrary UTF-8 paths, including spaces.
pub fn encode(vms: &[Machine]) -> String {
    let mut s = String::from("avm1");
    for vm in vms {
        let _ = write!(
            s,
            "/{}:{}:{}:{}",
            vm.source as u32, vm.ram, vm.cpus, vm.iso_first as u8
        );
        for field in [
            &vm.name, &vm.medium, &vm.initrd, &vm.disk, &vm.disk2, &vm.append,
        ] {
            s.push(':');
            for byte in field.as_bytes() {
                let _ = write!(s, "{:02x}", byte);
            }
        }
        if vm.nics != [1, 0] || !vm.disk3.is_empty() {
            let _ = write!(s, ":n{}{}", vm.nics[0], vm.nics[1]);
        }
        if !vm.disk3.is_empty() {
            s.push_str(":d");
            for byte in vm.disk3.as_bytes() {
                let _ = write!(s, "{:02x}", byte);
            }
        }
        if vm.fast_devices {
            s.push_str(":v");
        }
        if vm.acceleration {
            s.push_str(":g");
        }
        if vm.clipboard {
            s.push_str(":c");
        }
        if vm.microphone {
            s.push_str(":m");
        }
        if vm.volume != 100 {
            let _ = write!(s, ":l{}", vm.volume);
        }
        if vm.uefi {
            s.push_str(if vm.secure { ":p" } else { ":u" });
        }
        if !vm.system.is_empty() {
            let _ = write!(s, ":s{}", vm.system);
        }
    }
    s
}

fn unhex(field: &str) -> Option<String> {
    if field.len() > 510 || !field.is_ascii() || field.len() % 2 != 0 {
        return None;
    }
    let mut bytes = Vec::new();
    for i in (0..field.len()).step_by(2) {
        bytes.push(u8::from_str_radix(&field[i..i + 2], 16).ok()?);
    }
    String::from_utf8(bytes).ok()
}

pub fn decode(s: &str) -> Option<Vec<Machine>> {
    let mut iter = s.split('/');
    if iter.next()? != "avm1" {
        return None;
    }
    let mut vms = Vec::new();
    for line in iter {
        if vms.len() >= MAX_MACHINES {
            return None;
        }
        // The system comes last and is missing in older profiles.
        let (line, system) = match line.rsplit_once(":s") {
            Some((_, "")) => return None,
            Some((rest, system)) => (rest, String::from(system)),
            None => (line, String::new()),
        };
        let (line, uefi, secure) = match (line.strip_suffix(":u"), line.strip_suffix(":p")) {
            (Some(rest), _) => (rest, true, false),
            (_, Some(rest)) => (rest, true, true),
            _ => (line, false, false),
        };
        let (line, volume) = match line.rsplit_once(":l") {
            Some((rest, percent)) => (rest, percent.parse().ok().filter(|v| *v < 100)?),
            None => (line, 100),
        };
        let (line, microphone) = line.strip_suffix(":m").map_or((line, false), |rest| (rest, true));
        let (line, clipboard) = line.strip_suffix(":c").map_or((line, false), |rest| (rest, true));
        let (line, acceleration) = line.strip_suffix(":g").map_or((line, false), |rest| (rest, true));
        let (line, fast_devices) = line.strip_suffix(":v").map_or((line, false), |rest| (rest, true));
        let mut f = line.split(':');
        let vm = Machine {
            system,
            uefi,
            secure,
            fast_devices,
            acceleration,
            clipboard,
            microphone,
            volume,
            source: Source::from_index(f.next()?.parse().ok()?)?,
            ram: f.next()?.parse().ok()?,
            cpus: f.next()?.parse().ok()?,
            iso_first: match f.next()? {
                "1" => true,
                "0" => false,
                _ => return None,
            },
            name: unhex(f.next()?)?,
            medium: unhex(f.next()?)?,
            initrd: unhex(f.next()?)?,
            disk: unhex(f.next()?)?,
            disk2: unhex(f.next()?)?,
            append: unhex(f.next()?)?,
            nics: match f.next().map(str::as_bytes) {
                None => [1, 0],
                Some([b'n', x @ b'0'..=b'3', y @ b'0'..=b'3']) => [x - b'0', y - b'0'],
                _ => return None,
            },
            disk3: match f.next() {
                Some(field) if field.len() > 1 => unhex(field.strip_prefix('d')?)?,
                Some(_) => return None,
                None => String::new(),
            },
        };
        if f.next().is_some() || vm.validate().is_err() {
            return None;
        }
        vms.push(vm);
    }
    Some(vms)
}

pub fn disk_header(gib: u32) -> Option<[u8; 512]> {
    if !(1..=128).contains(&gib) {
        return None;
    }
    let mut bytes = [0; 512];
    bytes[..8].copy_from_slice(b"AVMDISK1");
    bytes[8..16].copy_from_slice(&((gib as u64) << 30).to_le_bytes());
    Some(bytes)
}

/// Validate before creating an argv line or a cancellation marker. The worker
/// creates a private ".download" directory and verifies the published file.
pub fn installer_destination(dir: &str, name: &str) -> Result<String, &'static str> {
    if name.starts_with('.')
        || name.contains(['/', ':'])
        || !name.to_ascii_lowercase().ends_with(".iso")
    {
        return Err("Choose a file name ending in .iso.");
    }
    let path = format!("{}/{}", dir.trim_end_matches('/'), name);
    if !dir.starts_with('/')
        || path.len() > 230
        || path.contains(['"', '\\'])
        || !clean(&path)
        || path
            .split('/')
            .skip(1)
            .any(|s| matches!(s, "" | "." | ".."))
        || path.starts_with("/dev/")
    {
        return Err("Choose a shorter, absolute path.");
    }
    Ok(path)
}
