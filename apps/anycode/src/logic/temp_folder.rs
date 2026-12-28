//! Where Studio keeps files for a short time, such as the versions of a file
//! that are compared.
use alloc::string::String;
use anyos_std::{fs, i18n::t, user_dirs};

use crate::ui::notice;
use crate::util::path;

const NAME: &str = "studio";

/// The folder of the settings, or one that other accounts cannot look into.
/// None if there is no such folder: then nothing may be stored.
pub fn get() -> Option<String> {
    let chosen = crate::app().config.temp_dir.trim_end_matches('/');
    if !chosen.is_empty() {
        return Some(chosen.into());
    }
    let folder = path::join(&user_dirs::private_temp()?, NAME);
    (path::is_directory(&folder) || fs::mkdir(&folder) == 0).then_some(folder)
}

/// The same, and tells the user if there is none.
pub fn ask() -> Option<String> {
    let folder = get();
    if folder.is_none() {
        say_unsafe();
    }
    folder
}

pub fn say_unsafe() {
    let text = t("There is no safe place for temporary files. Restart the computer.");
    notice::show("temp-folder", notice::Level::Warning, t("Not Saved"), text, &[], |_| {});
}
