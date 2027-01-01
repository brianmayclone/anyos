//! The folders of a Windows profile, for `C:\Users\Default` and for the one of
//! each account.
use libuserdirs::FOLDERS;

/// The first folders of a new profile, each after its parent. Those of
/// `PROFILE_FOLDERS` follow.
const FIRST: [&str; 10] = [
    "AppData", "AppData/Local", "AppData/Local/Temp", "AppData/LocalLow", "AppData/Roaming",
    "AppData/Roaming/Microsoft", "AppData/Roaming/Microsoft/Windows", "AppData/Roaming/Microsoft/Windows/Desktop",
    "AppData/Roaming/Microsoft/Windows/Start Menu", "AppData/Roaming/Microsoft/Windows/Start Menu/Programs",
];

/// The other folders of a new profile, each after its parent. The shell
/// functions only return folders that exist (folder_paths.h, shell_folders.h).
/// The profile of each account has those of `Users/Default` too.
pub(crate) const PROFILE_FOLDERS: &[&str] = &[
    "Users/Default/Favorites",
    "Users/Default/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Startup",
    "Users/Default/AppData/Roaming/Microsoft/Windows/SendTo",
    "Users/Default/Music",
    "Users/Default/Videos",
    "Users/Default/AppData/Roaming/Microsoft/Windows/Network Shortcuts",
    "Users/Default/AppData/Roaming/Microsoft/Windows/Templates",
    "ProgramData/Microsoft/Windows/Start Menu/Programs/Startup",
    "Users/Default/AppData/Roaming/Microsoft/Windows/Printer Shortcuts",
    "Users/Default/AppData/Local/Microsoft",
    "Users/Default/AppData/Local/Microsoft/Windows",
    "Users/Default/AppData/Local/Microsoft/Windows/INetCache",
    "Users/Default/AppData/Local/Microsoft/Windows/INetCookies",
    "Users/Default/AppData/Local/Microsoft/Windows/History",
    "Users/Default/Pictures",
    "ProgramData/Microsoft/Windows/Templates",
    "ProgramData/Microsoft/Windows/Start Menu/Programs/Administrative Tools",
    "Users/Default/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Administrative Tools",
    "Users/Public/Music",
    "Users/Public/Pictures",
    "Users/Public/Videos",
    "Windows/Resources",
    "Users/Default/AppData/Local/Microsoft/Windows/Burn",
    "Users/Default/AppData/Local/Microsoft/Windows/Burn/Burn",
    "Users/Default/Downloads",
    "Users/Public/Downloads",
    "Users/Default/Saved Games",
    "Users/Default/Contacts",
    "Users/Default/Links",
    "Users/Default/Searches",
    "Users/Default/AppData/Roaming/Microsoft/Internet Explorer",
    "Users/Default/AppData/Roaming/Microsoft/Internet Explorer/Quick Launch",
    "Users/Default/AppData/Roaming/Microsoft/Internet Explorer/Quick Launch/User Pinned",
    "Users/Default/AppData/Roaming/Microsoft/Internet Explorer/Quick Launch/User Pinned/ImplicitAppShortcuts",
    "Users/Default/AppData/Local/Programs",
    "Users/Default/AppData/Local/Programs/Common",
];

/// Setup programs remove the folders of the start menu that they find empty,
/// and publish no shortcut if one of these is missing afterwards. Like on
/// Windows, a file with the settings of the folder keeps them.
pub(crate) const MENU_FOLDERS: [&str; 4] = [
    "ProgramData/Microsoft/Windows/Start Menu",
    "ProgramData/Microsoft/Windows/Start Menu/Programs",
    "Users/Default/AppData/Roaming/Microsoft/Windows/Start Menu",
    "Users/Default/AppData/Roaming/Microsoft/Windows/Start Menu/Programs",
];

/// `desktop.ini`
pub(crate) const FOLDER_SETTINGS: &[u8] = b"[.ShellClassInfo]\r\n";

/// The names of the folders in the shared profile, for the own one.
pub(crate) fn own(shared: &'static [&'static str]) -> impl Iterator<Item = &'static str> {
    shared.iter().filter_map(|name| name.strip_prefix("Users/Default/"))
}

/// All folders of the own profile, each after its parent.
pub(crate) fn own_folders() -> impl Iterator<Item = &'static str> {
    FOLDERS.iter().chain(&FIRST).copied().chain(own(PROFILE_FOLDERS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_folder_follows_its_parent() {
        let all: std::vec::Vec<&str> = own_folders().collect();
        for (n, name) in all.iter().enumerate() {
            assert!(name.rsplit_once('/').map_or(true, |(parent, _)| all[..n].contains(&parent)), "{name}");
        }
        assert!(own(&MENU_FOLDERS).count() == 2 && own(&MENU_FOLDERS).all(|name| all.contains(&name)));
    }
}
