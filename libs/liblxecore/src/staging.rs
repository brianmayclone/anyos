//! A folder for downloads of programs that LXE starts. They have no permission
//! to change the Linux environment. Only LXE makes such a folder, only the
//! account that installs can write into it, and nothing in it is trusted.
use crate::{config::LxeConfig, rootfs::{ensure_own_dir, path_exists_no_follow, remove_tree}};
use alloc::{format, string::String};
use anyos_std::{fs, process};

pub(crate) struct Staging(String);

impl Staging {
    pub fn new(config: &LxeConfig) -> Option<Self> {
        let parent = format!("{}/staging", config.root);
        ensure_own_dir(config, &parent);
        // An installation that was cut off. No two run at the same time.
        for entry in fs::read_dir(&parent).ok()? {
            if !matches!(entry.name.as_str(), "." | "..") {
                remove_tree(&format!("{parent}/{}", entry.name));
            }
        }
        let folder = Self(format!("{parent}/{}", process::getpid()));
        let private = crate::posix::encode(0o700, true);
        (!path_exists_no_follow(&folder.0) && fs::mkdir(&folder.0) == 0 && fs::chmod(&folder.0, private) == 0)
            .then_some(folder)
    }

    pub fn file(&self, number: usize) -> String {
        format!("{}/{number}", self.0)
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        remove_tree(&self.0);
    }
}
