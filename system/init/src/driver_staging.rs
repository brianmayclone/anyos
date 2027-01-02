//! A privileged search leaves its package for Device Manager to inspect.
//! Only at the next boot, before services and login, is that handoff over.
use crate::retire_asl::{directory, metadata};
use anyos_std::{fs, println};

/// The system staging area used by libdevices::windows::DOWNLOAD.
const DOWNLOAD: &str = "/System/Drivers/download";

pub fn clean(recovering: bool) {
    if recovering
        || !matches!(metadata("/System/live"), Ok(None))
        || !["/System", "/System/Drivers", DOWNLOAD]
            .iter()
            .all(|path| directory(path) == Ok(true))
    {
        return;
    }
    if !fs::remove_tree(DOWNLOAD) {
        println!("init: unfinished driver download remains, retrying on next boot");
    }
}
