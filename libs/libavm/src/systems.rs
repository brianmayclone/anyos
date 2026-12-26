//! Guest systems that AVM offers, with the hardware each of them needs.
//!
//! The control center, `avmfetch` and the tests share this list. A system is
//! only added after it was installed and started from its disk in AVM, see
//! `docs/avm/guests.md`. Everything else goes through [`OTHER`].
use crate::media::{Medium, UBUNTU, WINDOWS};

/// Memory that a machine can have, in MiB.
pub const MEMORY_MIB: core::ops::RangeInclusive<u32> = 128..=32768;
/// The most for a Linux kernel that starts without firmware.
pub const DIRECT_MIB: u32 = 3072;

/// Selects the picture and the general behaviour of a system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Windows,
    WindowsServer,
    Linux,
    Other,
}

impl Family {
    /// File in `/System/media/icons/guests` without its extension.
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::WindowsServer => "windows-server",
            Self::Linux => "linux",
            Self::Other => "other",
        }
    }

    /// Windows expects the time of day in the clock of the computer, all other
    /// systems expect UTC.
    pub const fn local_clock(self) -> bool {
        matches!(self, Self::Windows | Self::WindowsServer)
    }

    /// Linux and others bring a driver for the virtio graphics card. It works
    /// as a VGA card for systems without one. Windows has no driver, and keeps
    /// the card that it was tested with.
    pub const fn virtio_graphics(self) -> bool {
        !matches!(self, Self::Windows | Self::WindowsServer)
    }

    /// A new machine gets virtio disks. Without its driver a system does not
    /// even start, so this needs a family in which every system has one.
    pub const fn fast_devices(self) -> bool {
        matches!(self, Self::Linux)
    }
}

pub struct System {
    /// Stored in the profile of a machine. Never change or reuse it.
    pub id: &'static str,
    pub name: &'static str,
    /// Short explanation below the name, translated by the control center.
    pub note: &'static str,
    pub family: Family,
    /// Recommended memory in MiB, processors and disk size in GiB.
    pub memory: u32,
    pub cpus: u32,
    pub disk: u32,
    /// The system starts with UEFI instead of a BIOS.
    pub uefi: bool,
    /// Official installer that AVM can download.
    pub medium: Option<&'static Medium>,
}

pub const OTHER: System = System {
    id: "other",
    name: "Another system",
    note: "Install from your own image file",
    family: Family::Other,
    memory: 2048,
    cpus: 2,
    disk: 32,
    uefi: false,
    medium: None,
};

/// A kernel without firmware and disk, for developers.
pub const KERNEL: System = System {
    id: "linux-kernel",
    name: "Linux kernel",
    note: "For developers, starts without installation",
    family: Family::Linux,
    memory: 256,
    cpus: 1,
    disk: 0,
    uefi: false,
    medium: None,
};

pub const SYSTEMS: &[System] = &[
    System {
        id: "windows-server-2022",
        name: "Windows Server 2022",
        note: "Evaluation from Microsoft, German",
        family: Family::WindowsServer,
        memory: 2048,
        cpus: 2,
        disk: 64,
        uefi: false,
        medium: Some(&WINDOWS),
    },
    System {
        id: "ubuntu",
        name: "Ubuntu Desktop",
        note: "Free desktop system for every day",
        family: Family::Linux,
        memory: 3072,
        cpus: 2,
        disk: 32,
        uefi: false,
        medium: Some(&UBUNTU),
    },
    System {
        id: "debian",
        name: "Debian",
        note: "Free system, needs your own image file",
        family: Family::Linux,
        memory: 2048,
        cpus: 2,
        disk: 32,
        uefi: false,
        medium: None,
    },
    System {
        id: "fedora",
        name: "Fedora Workstation",
        note: "Free system, needs your own image file",
        family: Family::Linux,
        memory: 4096,
        cpus: 2,
        disk: 32,
        uefi: true,
        medium: None,
    },
    OTHER,
    KERNEL,
];

/// The entry with this identifier, or [`OTHER`] for an unknown one.
pub fn by_id(id: &str) -> &'static System {
    SYSTEMS.iter().find(|system| system.id == id).unwrap_or(&OTHER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_unique_and_safe_to_store() {
        for (i, system) in SYSTEMS.iter().enumerate() {
            assert!(!system.id.is_empty() && system.id.len() <= 32);
            assert!(system.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
            assert!(SYSTEMS[..i].iter().all(|other| other.id != system.id));
            assert!((1..=16).contains(&system.cpus) && system.memory >= 128);
        }
    }

    #[test]
    fn unknown_systems_stay_usable() {
        assert_eq!(by_id("ubuntu").name, "Ubuntu Desktop");
        assert_eq!(by_id("from-the-future").id, "other");
    }
}
