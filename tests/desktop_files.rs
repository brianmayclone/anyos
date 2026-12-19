//! Run with rustc --test --edition=2021 tests/desktop_files.rs.
extern crate alloc;
#[path = "../system/daemons/desktopd/src/grid.rs"]
mod grid;
#[path = "../system/compositor/finder/src/transfers.rs"]
mod transfers;
#[path = "../system/compositor/finder/src/volumes.rs"]
mod volumes;
#[path = "../system/daemons/desktopd/src/drives.rs"]
mod drives;

#[test]
fn storage_badges_follow_mount_and_transport() {
    use drives::{style, Case, Mark};
    assert_eq!(style(true, "exfat", 1, false), (Case::Metal, Mark::Any));
    assert_eq!(style(false, "exfat", 1, false), (Case::Metal, Mark::None));
    assert_eq!(style(false, "NTFS", 3, true), (Case::Portable, Mark::Windows));
    assert_eq!(style(false, "ext4", 4, true), (Case::Card, Mark::Linux));
    assert_eq!(style(false, "smb", 0, false), (Case::Network, Mark::Network));
    assert_eq!(style(false, "iso9660", 0, true), (Case::Optical, Mark::None));
}

#[test]
fn storage_icons_keep_transparent_edges_at_both_scales() {
    for size in [48, 96] {
        let pixels = drives::render(size, drives::Case::Metal, drives::Mark::Any);
        assert_eq!(pixels.len(), (size * size) as usize);
        assert_eq!(pixels[0], 0);
        assert!(pixels.iter().any(|p| p >> 24 == 255));
        assert!(pixels.iter().any(|p| (1..255).contains(&(p >> 24))));
    }
}
