//! `C:\Users\NAME`: the profile of the current user on drive C.
//!
//! The folders for the files of the user are the ones in `/Users/NAME`. The
//! kernel leads Windows programs there, see `libs/libuserdirs`. The empty
//! folders of the same names here only make them appear in lists.
use crate::config::WxeConfig;
use alloc::{format, string::String};
use anyos_std::{fs, process, user_dirs};
use libuserdirs::{windows::{self, Place}, Account, FOLDERS};

/// Only for the owner.
const MINE: u16 = 0xF00;

/// Shortcuts to programs that setups put on the desktop. The desktop is the one
/// of anyOS and shows them as applications.
pub const DESKTOP: &str = "AppData/Roaming/Microsoft/Windows/Desktop";
/// The programs of this user in the start menu.
pub const MENU: &str = "AppData/Roaming/Microsoft/Windows/Start Menu/Programs";

/// The folders of a new profile, each after its parent. The shell functions
/// only return folders that exist (folder_paths.h, shell_folders.h).
const OTHERS: [&str; 11] = [
    "Favorites", "AppData", "AppData/Local", "AppData/Local/Temp", "AppData/LocalLow", "AppData/Roaming",
    "AppData/Roaming/Microsoft", "AppData/Roaming/Microsoft/Windows", DESKTOP,
    "AppData/Roaming/Microsoft/Windows/Start Menu", "AppData/Roaming/Microsoft/Windows/Start Menu/Programs",
];

/// The folder of the profile below drive C. Accounts of services share one.
pub fn folder() -> String {
    format!("Users/{}", user_dirs::account().as_ref().map_or("Default", Account::name))
}

/// The real place of a path on drive C, written with `/` and without the drive.
/// `None` stands for drive C itself.
fn elsewhere(path: &str) -> Option<Place> {
    windows::real(path, &user_dirs::account()?)
}

/// The same for the folder that a configuration uses as drive C. Only the usual
/// one has users.
pub fn native(config: &WxeConfig, path: &str) -> String {
    let path = path.trim_matches('/');
    match config.is_stock().then(|| elsewhere(&format!("/{path}"))).flatten() {
        Some(Place::Real(path)) => path,
        Some(Place::Drive(path)) => format!("{}{path}", config.drive_c),
        None => format!("{}/{path}", config.drive_c),
    }
}

/// The name of a file for Windows programs, `C:\Users\NAME\Documents\a.txt`.
pub fn shown(config: &WxeConfig, path: &str) -> String {
    let rest = path.strip_prefix(config.drive_c.as_str()).filter(|rest| rest.is_empty() || rest.starts_with('/'));
    let name = rest.map_or_else(|| windows::named(path, user_dirs::account().as_ref()), String::from);
    format!("C:{}", name.replace('/', "\\"))
}

/// Creates what is missing. False if the folder belongs to somebody else, who
/// could then read what programs store there.
pub fn ensure(config: &WxeConfig) -> bool {
    if user_dirs::account().is_none() || !config.is_stock() {
        return true;
    }
    user_dirs::ensure();
    let home = format!("{}/{}", config.drive_c, folder());
    let made = fs::mkdir(&home) == 0 && fs::chmod(&home, MINE) == 0;
    let mut stat = [0u32; 7];
    if fs::lstat(&home, &mut stat) != 0 {
        return false;
    }
    let [kind, _, flags, owner, _, mode, _] = stat;
    if kind != 1 || flags & 1 != 0 || owner != process::getuid() as u32 || !made && mode as u16 & 0xff != 0 {
        return false;
    }
    FOLDERS.iter().chain(&OTHERS).all(|name| crate::rootfs::ensure_dir(&format!("{home}/{name}")))
}
