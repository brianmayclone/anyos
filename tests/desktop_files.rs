//! Run with rustc --test --edition=2021 tests/desktop_files.rs.
extern crate alloc;
#[path = "../system/daemons/desktopd/src/grid.rs"]
mod grid;
#[path = "../system/daemons/desktopd/src/label.rs"]
mod label;
#[path = "../system/compositor/finder/src/transfers.rs"]
mod transfers;
#[path = "../system/compositor/finder/src/disc_image.rs"]
mod disc_image;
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
fn storage_icons_are_shipped() {
    use drives::{files, Case, Mark};
    let shipped = |path: &str| {
        std::path::Path::new(file!())
            .ancestors()
            .nth(2)
            .unwrap()
            .join("sysroot")
            .join(&path[1..])
            .is_file()
    };
    for case in [Case::Metal, Case::Portable, Case::Card, Case::Optical, Case::Network] {
        for mark in [Mark::Any, Mark::Windows, Mark::Linux, Mark::Usb, Mark::Network] {
            let (body, badge) = files(case, mark);
            assert!(shipped(body), "{body}");
            assert!(shipped(badge.unwrap()), "{badge:?}");
        }
        assert_eq!(files(case, Mark::None).1, None);
    }
}
