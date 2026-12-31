//! Which part of the computer a message comes from.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Origin {
    System,
    Kernel,
    Services,
    Programs,
    Linux,
    Windows,
    Mac,
    Android,
}

impl Origin {
    pub fn name(self) -> &'static str {
        ["system", "kernel", "services", "programs", "linux", "windows", "mac", "android"][self as usize]
    }

    pub(crate) fn from_u8(value: u8) -> Self {
        use Origin::*;
        [System, Kernel, Services, Programs, Linux, Windows, Mac, Android][value as usize & 7]
    }
}

/// What starts, shows and looks after the desktop.
const SYSTEM: &[&str] = &[
    "compositor", "crashdialog", "displayd", "dock", "init", "inputmon", "logd", "login", "sessionhost", "svc", "sysupdate", "desktopd",
];
/// What works in the background for all programs.
const SERVICES: &[&str] = &[
    "amid", "certd", "confd", "contactsd", "crond", "dnsd", "domain-sync", "fontd", "ftpd", "httpd", "keyringd", "networkd", "notifyd",
    "ntpd", "rdpd", "searchd", "spoold", "sshd", "vdagent", "vncd",
];
const LAYERS: &[(&str, Origin)] = &[("lxe", Origin::Linux), ("wxe", Origin::Windows), ("mxe", Origin::Mac), ("axe", Origin::Android)];

/// Programs that also print to the console, where nothing else marks them.
pub fn is_program_of_system(name: &str) -> bool {
    SYSTEM.contains(&name) || SERVICES.contains(&name) || matches!(name, "lxed" | "mxe" | "axe")
}

/// `lxe`, `lxed`, `wxe-jobs` and the like, also at the start of a message.
fn layer(text: &str) -> Option<Origin> {
    let head = text.get(..3)?;
    let next = text.as_bytes().get(3);
    let ends = next.is_none_or(|b| !b.is_ascii_alphanumeric()) || text[3..].starts_with("d:") || &text[3..] == "d";
    let origin = LAYERS.iter().find(|(name, _)| head.eq_ignore_ascii_case(name))?.1;
    ends.then_some(origin)
}

pub fn of(console: bool, program: &str, text: &str) -> Origin {
    if let Some(origin) = layer(program) {
        return origin;
    }
    if SYSTEM.contains(&program) {
        return Origin::System;
    }
    if SERVICES.contains(&program) {
        return Origin::Services;
    }
    if !console {
        return Origin::Programs;
    }
    layer(text.trim_start_matches('[')).unwrap_or(Origin::Kernel)
}

/// Where a crashed program belongs, by the file it was started from.
pub fn of_image(path: &str) -> Origin {
    let path = path.trim();
    if path.contains("/var/lxe/") {
        Origin::Linux
    } else if path.contains("/var/wxe/") || path.to_ascii_lowercase().ends_with(".exe") || path.to_ascii_lowercase().ends_with(".dll") {
        Origin::Windows
    } else if path.contains("/var/mxe/") || path.contains("/Contents/MacOS/") {
        Origin::Mac
    } else if path.contains("/var/axe/") {
        Origin::Android
    } else {
        Origin::Programs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_find_their_source() {
        assert_eq!(of(false, "Notepad", "x"), Origin::Programs);
        assert_eq!(of(false, "wxe", "x"), Origin::Windows);
        assert_eq!(of(false, "wxe-jobs", "x"), Origin::Windows);
        assert_eq!(of(false, "lxed", "x"), Origin::Linux);
        assert_eq!(of(false, "axel", "x"), Origin::Programs);
        assert_eq!(of(true, "ntpd", "x"), Origin::Services);
        assert_eq!(of(true, "compositor", "x"), Origin::System);
        assert_eq!(of(true, "", "lxe exit: tid=1"), Origin::Linux);
        assert_eq!(of(true, "", "LXE audit user"), Origin::Linux);
        assert_eq!(of(true, "", "[wxe] a"), Origin::Windows);
        assert_eq!(of(true, "", "PCI 0:1"), Origin::Kernel);
        assert_eq!(of(true, "", "ä"), Origin::Kernel);
        assert_eq!(of(true, "", "xéa"), Origin::Kernel);
    }

    #[test]
    fn crashed_files_find_their_source() {
        assert_eq!(of_image("/Applications/Notepad.app/Notepad"), Origin::Programs);
        assert_eq!(of_image("/System/var/lxe/rootfs/usr/bin/gimp"), Origin::Linux);
        assert_eq!(of_image("/Users/a/Setup.EXE"), Origin::Windows);
    }

    #[test]
    fn numbers_and_names_belong_together() {
        for value in 0..8 {
            assert_eq!(Origin::from_u8(value) as u8, value);
        }
    }
}
