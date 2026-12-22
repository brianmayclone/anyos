//! Chooses the desktop drawing for a volume. The drawings live in
//! `assets/icons/drives`, see `docs/icons.md`.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Case {
    Metal,
    Portable,
    Card,
    Optical,
    Network,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mark {
    None,
    Any,
    Windows,
    Linux,
    Usb,
    Network,
}

pub fn style(root: bool, fs: &str, bus: u8, removable: bool) -> (Case, Mark) {
    if fs.eq_ignore_ascii_case("iso9660") {
        return (Case::Optical, Mark::None);
    }
    if fs.eq_ignore_ascii_case("smb") {
        return (Case::Network, Mark::Network);
    }
    let body = match bus {
        4 => Case::Card,
        3 => Case::Portable,
        _ if removable => Case::Portable,
        _ => Case::Metal,
    };
    let mark = if root || fs.eq_ignore_ascii_case("corefs") {
        Mark::Any
    } else if fs.eq_ignore_ascii_case("ntfs") {
        Mark::Windows
    } else if ["ext2", "ext3", "ext4", "btrfs", "xfs"]
        .iter()
        .any(|v| fs.eq_ignore_ascii_case(v))
    {
        Mark::Linux
    } else if bus == 3 {
        Mark::Usb
    } else {
        Mark::None
    };
    (body, mark)
}

/// Files of the housing and of the badge above it.
pub fn files(case: Case, mark: Mark) -> (&'static str, Option<&'static str>) {
    let case = match case {
        Case::Metal => "/System/media/icons/drives/internal.ico",
        Case::Portable => "/System/media/icons/drives/external.ico",
        Case::Card => "/System/media/icons/drives/card.ico",
        Case::Optical => "/System/media/icons/devices/cdrom.ico",
        Case::Network => "/System/media/icons/drives/network.ico",
    };
    let mark = match mark {
        Mark::None => None,
        Mark::Any => Some("/System/media/icons/drives/badge-anyos.ico"),
        Mark::Windows => Some("/System/media/icons/drives/badge-window.ico"),
        Mark::Linux => Some("/System/media/icons/drives/badge-linux.ico"),
        Mark::Usb => Some("/System/media/icons/drives/badge-usb.ico"),
        Mark::Network => Some("/System/media/icons/drives/badge-network.ico"),
    };
    (case, mark)
}
