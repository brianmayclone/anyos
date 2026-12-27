//! The layers for programs of other systems. The table of file types in
//! `anyos_std::icons` names their programs.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Windows,
    MacOs,
    Linux,
    Android,
}

/// Whether `lxe /PATH` opens packages and programs.
const LINUX_FILES: bool = false;

impl Layer {
    /// Each takes the whole path of a file as its only argument.
    pub const fn program(self) -> &'static str {
        match self {
            Layer::Windows => "/System/bin/wxe",
            Layer::MacOs => "/System/bin/mxe",
            Layer::Linux => "/System/bin/lxe",
            Layer::Android => "/System/bin/axe",
        }
    }

    pub fn of(program: &str) -> Option<Layer> {
        [Layer::Windows, Layer::MacOs, Layer::Linux, Layer::Android].into_iter().find(|l| l.program() == program)
    }

    /// Files without which the layer cannot start anything.
    pub const fn parts(self) -> &'static [&'static str] {
        match self {
            Layer::Windows => &["/System/bin/wxe"],
            Layer::MacOs => &["/System/bin/mxe", "/System/mxe/bin/mxe-host"],
            Layer::Linux => &["/System/bin/lxe"],
            Layer::Android => &["/System/bin/axe", "/System/axe/system/framework/framework.jar"],
        }
    }

    pub const fn missing(self) -> &'static str {
        match self {
            Layer::Windows => "This is a Windows program. The part of anyOS that runs Windows programs is missing on this computer.",
            Layer::MacOs => "This is a macOS program. The part of anyOS that runs macOS programs is missing on this computer.",
            Layer::Linux => "This is a Linux program. The part of anyOS that runs Linux programs is missing on this computer.",
            Layer::Android => "This is an Android app. The part of anyOS that runs Android apps is missing on this computer.",
        }
    }

    pub const fn opens_files(self) -> bool {
        !matches!(self, Layer::Linux) || LINUX_FILES
    }
}

pub const NO_LINUX_FILES: &str =
    "anyOS cannot open Linux programs and packages from a file yet. Many Linux programs are in the App Store.";

/// Why files of this type cannot be opened, for types that people download
/// to install a program.
pub fn unsupported(name: &str) -> Option<&'static str> {
    let (stem, ext) = name.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    let is = |known: &[&str]| known.iter().any(|k| ext.eq_ignore_ascii_case(k));
    if is(&["snap", "flatpak", "flatpakref"]) {
        Some("anyOS cannot install Snap and Flatpak packages. Look for the program as a .deb package or as an AppImage.")
    } else if is(&["msixbundle", "appxbundle"]) {
        Some("anyOS cannot install this bundle of Windows packages. Look for the program as an .exe or .msi file.")
    } else if is(&["ipa"]) {
        Some("This is an app for iPhone and iPad. anyOS cannot run it.")
    } else if is(&["aab"]) {
        Some("This is a bundle for app stores. Look for the app as an .apk file.")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_by_program() {
        assert_eq!(Layer::of("/System/bin/wxe"), Some(Layer::Windows));
        assert_eq!(Layer::of("/System/bin/axe"), Some(Layer::Android));
        assert_eq!(Layer::of("/Applications/Notepad.app"), None);
    }

    #[test]
    fn reasons() {
        assert!(unsupported("Spiel für Ümläute.FLATPAK").is_some() && unsupported("a.ipa").is_some());
        assert!(unsupported("a.txt").is_none() && unsupported(".snap").is_none() && unsupported("snap").is_none());
    }
}
