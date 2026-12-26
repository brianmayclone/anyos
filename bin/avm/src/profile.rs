//! Saved boot profiles deliberately take one UTF-8 field per line. This
//! preserves exact paths without shell interpolation or an argv size limit.
use crate::systems::{DIRECT_MIB, MEMORY_MIB};

#[derive(Debug)]
pub struct Profile<'a> {
    pub memory: u32,
    pub cpus: u32,
    pub display_shm: u32,
    pub kernel: &'a str,
    pub initrd: &'a str,
    pub append: &'a str,
    pub disk: &'a str,
    pub disk2: &'a str,
    pub disk3: &'a str,
    pub iso: &'a str,
    pub boot_iso: bool,
    /// File with the settings of the UEFI firmware. Empty for a BIOS.
    pub uefi: &'a str,
    /// A new machine with UEFI only starts signed systems.
    pub secure: bool,
    /// File of the security chip (TPM 2.0), or empty.
    pub tpm: &'a str,
    /// The graphics card is a virtio one.
    pub virtio_graphics: bool,
    /// This card offers 3D.
    pub acceleration: bool,
    /// The disks are virtio ones.
    pub virtio_disks: bool,
    pub virtio_network: bool,
    pub clipboard: bool,
    pub microphone: bool,
    /// In percent
    pub volume: u8,
    pub nics: [u8; 2],
    /// The clock of the machine shows the time of day instead of UTC.
    pub local_clock: bool,
    /// Where a debugger connects: a network port, or the path of a socket
    /// in the Linux environment.
    pub debug: &'a str,
    /// Do not start before the debugger is there.
    pub debug_wait: bool,
    /// Driver file that anyOS as the guest loads at its start.
    pub driver: &'a str,
}

impl<'a> Profile<'a> {
    pub fn parse(raw: &'a str) -> Result<Self, &'static str> {
        let mut profile = Self {
            memory: 256,
            cpus: 1,
            display_shm: 0,
            kernel: "",
            initrd: "",
            append: "",
            disk: "",
            disk2: "",
            disk3: "",
            iso: "",
            boot_iso: false,
            uefi: "",
            secure: false,
            tpm: "",
            virtio_graphics: false,
            acceleration: false,
            virtio_disks: false,
            virtio_network: false,
            clipboard: false,
            microphone: false,
            volume: 100,
            nics: [1, 0],
            local_clock: false,
            debug: "",
            debug_wait: false,
            driver: "",
        };
        let mut seen = 0u32;
        for line in raw
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with('#'))
        {
            let (key, value) = line
                .split_once('=')
                .ok_or("expected key=value in profile")?;
            if value.as_bytes().contains(&0) {
                return Err("invalid NUL in profile");
            }
            let bit = match key.trim() {
                "memory" => {
                    profile.memory = value.parse().map_err(|_| "invalid memory")?;
                    1
                }
                "cpus" => {
                    profile.cpus = value.parse().map_err(|_| "invalid CPU count")?;
                    2
                }
                "kernel" => {
                    profile.kernel = value;
                    4
                }
                "initrd" => {
                    profile.initrd = value;
                    8
                }
                "append" => {
                    profile.append = value;
                    16
                }
                "disk" => {
                    profile.disk = value;
                    32
                }
                "disk2" => {
                    profile.disk2 = value;
                    64
                }
                "disk3" => {
                    profile.disk3 = value;
                    2048
                }
                "iso" => {
                    profile.iso = value;
                    128
                }
                "boot" => {
                    profile.boot_iso = match value {
                        "iso" => true,
                        "disk" => false,
                        _ => return Err("boot must be disk or iso"),
                    };
                    256
                }
                "nics" => {
                    let [a @ b'0'..=b'3', b',', b @ b'0'..=b'3'] = value.as_bytes() else {
                        return Err("invalid network adapters");
                    };
                    if *a != b'0' && a == b {
                        return Err("duplicate network");
                    }
                    profile.nics = [a - b'0', b - b'0'];
                    1024
                }
                "clock" => {
                    profile.local_clock = match value {
                        "local" => true,
                        "utc" => false,
                        _ => return Err("clock must be local or utc"),
                    };
                    32768
                }
                "uefi" => {
                    profile.uefi = value;
                    65536
                }
                "secure" => {
                    profile.secure = match value {
                        "yes" => true,
                        "no" => false,
                        _ => return Err("secure must be yes or no"),
                    };
                    1 << 17
                }
                "tpm" => {
                    profile.tpm = value;
                    1 << 18
                }
                "graphics" => {
                    profile.virtio_graphics = match value {
                        "virtio" => true,
                        "vga" => false,
                        _ => return Err("graphics must be vga or virtio"),
                    };
                    1 << 19
                }
                "disks" => {
                    profile.virtio_disks = match value {
                        "virtio" => true,
                        "ide" => false,
                        _ => return Err("disks must be ide or virtio"),
                    };
                    1 << 20
                }
                "network" => {
                    profile.virtio_network = match value {
                        "virtio" => true,
                        "intel" => false,
                        _ => return Err("network must be intel or virtio"),
                    };
                    1 << 21
                }
                "clipboard" => {
                    profile.clipboard = match value {
                        "yes" => true,
                        "no" => false,
                        _ => return Err("clipboard must be yes or no"),
                    };
                    1 << 22
                }
                "microphone" => {
                    profile.microphone = match value {
                        "yes" => true,
                        "no" => false,
                        _ => return Err("microphone must be yes or no"),
                    };
                    1 << 23
                }
                "acceleration" => {
                    profile.acceleration = match value {
                        "yes" => true,
                        "no" => false,
                        _ => return Err("acceleration must be yes or no"),
                    };
                    1 << 25
                }
                "volume" => {
                    profile.volume =
                        value.parse().ok().filter(|v| *v <= 100).ok_or("volume must be 0 to 100")?;
                    1 << 24
                }
                "display_shm" => {
                    profile.display_shm = value.parse().map_err(|_| "invalid display handle")?;
                    512
                }
                "debug" => {
                    if !value.starts_with('/') && !value.parse::<u16>().is_ok_and(|port| port != 0) {
                        return Err("debug must be a port or a path");
                    }
                    profile.debug = value;
                    4096
                }
                "debug_wait" => {
                    profile.debug_wait = match value {
                        "yes" => true,
                        "no" => false,
                        _ => return Err("debug_wait must be yes or no"),
                    };
                    8192
                }
                "driver" => {
                    if !value.ends_with(".mod") {
                        return Err("driver must be a .mod file");
                    }
                    profile.driver = value;
                    16384
                }
                _ => return Err("unknown profile key"),
            };
            if seen & bit != 0 {
                return Err("duplicate profile key");
            }
            seen |= bit;
        }
        if !MEMORY_MIB.contains(&profile.memory) || !(1..=16).contains(&profile.cpus) {
            return Err("select 128 to 32768 MiB RAM and 1 to 16 CPUs");
        }
        if !profile.kernel.is_empty() && profile.memory > DIRECT_MIB {
            return Err("a Linux kernel without firmware gets at most 3072 MiB RAM");
        }
        if !profile.uefi.is_empty()
            && [profile.kernel, profile.disk, profile.disk2, profile.disk3, profile.iso]
                .iter()
                .enumerate()
                .any(|(i, file)| if i == 0 { !file.is_empty() } else { file.eq_ignore_ascii_case(profile.uefi) })
        {
            return Err("uefi needs its own file and no Linux kernel");
        }
        if profile.acceleration && !profile.virtio_graphics {
            return Err("acceleration needs graphics=virtio");
        }
        if profile.secure && profile.uefi.is_empty() {
            return Err("secure needs uefi");
        }
        let others = [profile.uefi, profile.disk, profile.disk2, profile.disk3, profile.iso];
        if !profile.tpm.is_empty()
            && (profile.uefi.is_empty() || others.iter().any(|file| file.eq_ignore_ascii_case(profile.tpm)))
        {
            return Err("tpm needs its own file and uefi");
        }
        if profile.kernel.is_empty() {
            if profile.boot_iso && profile.iso.is_empty() {
                return Err("missing ISO");
            }
            if !profile.boot_iso && profile.disk.is_empty() {
                return Err("missing boot disk");
            }
        }
        if profile.disk.is_empty() && (!profile.disk2.is_empty() || !profile.disk3.is_empty()) {
            return Err("missing system disk");
        }
        for (disk, other) in [
            (profile.disk, profile.disk3),
            (profile.disk2, profile.disk3),
            (profile.iso, profile.disk3),
            (profile.disk, profile.disk2),
            (profile.disk, profile.iso),
            (profile.disk2, profile.iso),
        ] {
            if !disk.is_empty() && disk.eq_ignore_ascii_case(other) {
                return Err("repeated disk path");
            }
        }
        Ok(profile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_paths_and_guest_arguments() {
        let p=Profile::parse("memory=512\ncpus=2\nboot=iso\niso=/Images/Línux Desktop.iso\nappend=root=/dev/sda quiet\n").unwrap();
        assert_eq!(p.iso, "/Images/Línux Desktop.iso");
        assert_eq!(p.append, "root=/dev/sda quiet");
        assert_eq!(p.cpus, 2);
        assert!(p.boot_iso);
    }
    #[test]
    fn accepts_three_gib_but_keeps_mmio_space_reserved() {
        let p = Profile::parse("memory=3072\nboot=iso\niso=/ubuntu.iso").unwrap();
        assert_eq!(p.memory, 3072);
        assert!(Profile::parse("memory=32769\ndisk=/system.img").is_err());
    }
    #[test]
    fn uefi_settings_have_their_own_file() {
        assert_eq!(Profile::parse("disk=/a\nuefi=/a.nvram").unwrap().uefi, "/a.nvram");
        assert!(Profile::parse("disk=/a\nuefi=/A").is_err());
        assert!(Profile::parse("disk=/a\niso=/b\nuefi=/b").is_err());
        assert!(Profile::parse("kernel=/v\nuefi=/a.nvram").is_err());
    }
    #[test]
    fn a_security_chip_needs_uefi_and_its_own_file() {
        let p = Profile::parse("disk=/a\nuefi=/a.nvram\nsecure=yes\ntpm=/a.tpm").unwrap();
        assert_eq!((p.secure, p.tpm), (true, "/a.tpm"));
        for wrong in ["disk=/a\ntpm=/a.tpm", "disk=/a\nsecure=yes", "disk=/a\nuefi=/n\ntpm=/N", "disk=/a\nuefi=/n\ntpm=/a"] {
            assert!(Profile::parse(wrong).is_err());
        }
    }
    #[test]
    fn acceleration_needs_the_virtio_card() {
        assert!(!Profile::parse("disk=/a\ngraphics=virtio").unwrap().acceleration);
        assert!(Profile::parse("disk=/a\nacceleration=yes\ngraphics=virtio").unwrap().acceleration);
        for wrong in ["acceleration=yes", "graphics=vga\nacceleration=yes", "graphics=virtio\nacceleration=1"] {
            assert!(Profile::parse(&alloc::format!("disk=/a\n{wrong}")).is_err());
        }
    }
    #[test]
    fn sound_settings() {
        let p = Profile::parse("disk=/a").unwrap();
        assert_eq!((p.microphone, p.volume), (false, 100));
        let p = Profile::parse("disk=/a\nmicrophone=yes\nvolume=0").unwrap();
        assert_eq!((p.microphone, p.volume), (true, 0));
        for wrong in ["disk=/a\nvolume=101", "disk=/a\nvolume=-1", "disk=/a\nvolume=300", "disk=/a\nmicrophone=1"] {
            assert!(Profile::parse(wrong).is_err());
        }
    }
    #[test]
    fn debugger_address() {
        let p = Profile::parse("disk=/a\ndebug=1234\ndebug_wait=yes").unwrap();
        assert_eq!((p.debug, p.debug_wait), ("1234", true));
        assert!(Profile::parse("disk=/a\ndebug=/tmp/vm").is_ok());
        assert!(Profile::parse("disk=/a\ndebug=0").is_err());
        assert!(Profile::parse("disk=/a\ndebug=here").is_err());
        assert_eq!(Profile::parse("disk=/a\ndriver=/b/c.mod").unwrap().driver, "/b/c.mod");
        assert!(Profile::parse("disk=/a\ndriver=/b/c.o").is_err());
    }
    #[test]
    fn invalid_boot_inputs() {
        for raw in [
            "boot=iso",
            "disk=/a\ndisk2=/a",
            "kernel=/v\ncpus=0",
            "kernel=/v\ncpus=2\ncpus=3",
            "kernel=/v\nmemory=3073",
            "disk=abc\nno_such_arg=yes",
        ] {
            assert!(Profile::parse(raw).is_err());
        }
    }
}
