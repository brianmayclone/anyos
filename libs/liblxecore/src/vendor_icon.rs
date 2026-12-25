//! Icons for programs whose package has none. They come from the vendor while
//! the program is installed. Nothing of them is part of the system.
use crate::{
    config::LxeConfig,
    package::{self, InstallProgress},
    rootfs::{file_size, path_exists_no_follow, path_is_symlink, write_bytes_atomic},
};
use alloc::{format, string::String};
use anyos_std::{fs, println, process};
use libtls::crypto::sha256::Sha256;

struct Icon {
    /// Name of the icon in the desktop entry.
    name: &'static str,
    size: u32,
    digest: &'static str,
    url: &'static str,
}

const ICONS: [Icon; 2] = [
    Icon {
        name: "claude-code",
        size: 32280,
        digest: "e8dba9ae740e482533638ba1f4a45f6dc79cf0695428977f085d210781ae094b",
        url: "https://anthropic.gallerycdn.vsassets.io/extensions/anthropic/claude-code/2.1.358/1798084797136/Microsoft.VisualStudio.Services.Icons.Default",
    },
    Icon {
        name: "teams-web",
        size: 24185,
        digest: "93a5bf31c423dd7b41e13780738e167b7f9221436f110e9c3875d3954100cfb1",
        url: "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/66/3d/0b/663d0b8b-cb2c-927a-79c4-2881b6c06717/AppIcon-0-0-1x_U007epad-0-1-0-0-85-220.png/256x256bb.png",
    },
];

fn matches(icon: &Icon, data: &[u8]) -> bool {
    let mut digest = Sha256::new();
    digest.update(data);
    data.len() == icon.size as usize
        && digest
            .finalize()
            .iter()
            .enumerate()
            .all(|(i, byte)| u8::from_str_radix(&icon.digest[i * 2..i * 2 + 2], 16) == Ok(*byte))
}

/// Fetch the icon and return its path in the Linux environment. A program is
/// usable without one, so nothing here stops an installation.
pub(super) fn install(config: &LxeConfig, name: &str, progress: &mut InstallProgress) -> Option<String> {
    let icon = ICONS.iter().find(|icon| icon.name == name)?;
    let mut folder = config.rootfs.clone();
    for component in ["usr", "share", "pixmaps"] {
        folder.push('/');
        folder.push_str(component);
        if path_is_symlink(&folder) || (!path_exists_no_follow(&folder) && fs::mkdir(&folder) != 0) {
            return None;
        }
    }
    let rel = format!("usr/share/pixmaps/{name}.png");
    let dest = format!("{}/{rel}", config.rootfs);
    if path_is_symlink(&dest) {
        return None;
    }
    if file_size(&dest) == icon.size && fs::read_to_vec(&dest).is_ok_and(|data| matches(icon, &data)) {
        return Some(rel);
    }
    let temp = format!("{}/.lxe-icon-{}", config.rootfs, process::getpid());
    if path_exists_no_follow(&temp) {
        return None;
    }
    let loaded = package::download_url(config, icon.url, &temp, progress);
    let data = fs::read_to_vec(&temp).ok().filter(|data| loaded && matches(icon, data));
    let _ = fs::unlink(&temp);
    if data.is_some_and(|data| write_bytes_atomic(&dest, &data)) {
        return Some(rel);
    }
    println!("lxe: the icon of {} is not available", name);
    None
}
