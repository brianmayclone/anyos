//! Build via rustc --edition 2021 --test tests/compat/windows_msi_engine.rs.
//! Set WXE_TEST_MSI to the package generated from windows_msi_payload.wxs.
extern crate alloc;
extern crate self as anyos_std;
#[path = "../../libs/stdlib/src/crypto.rs"]
pub mod crypto;
#[path = "../../libs/stdlib/src/host/fs.rs"]
mod host;
mod fs {
    pub use super::host::{close, lstat, mkdir, open, read, unlink, write, O_CREATE, O_WRITE};
    pub use std::fs::read_dir;
}
#[path = "../../libs/libwxecore/src/msi/mod.rs"]
mod msi;

#[test]
fn cancel_and_restore() {
    let folder = std::env::temp_dir().join(format!("msi-rollback-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("app");
    let dir = path.to_str().unwrap();
    let files = vec![
        ("a.txt".into(), b"one".to_vec()),
        ("b.txt".into(), b"two".to_vec()),
    ];
    use msi::transaction::{transaction, CANCEL, CHANGED};
    assert_eq!(transaction(dir, &files, false, |n| n == 0), Err(CANCEL));
    assert!(!path.exists());
    transaction(dir, &files, false, |_| true).unwrap();
    assert!(transaction(dir, &files, false, |_| true).is_err());
    assert_eq!(transaction(dir, &files, true, |n| n == 0), Err(CANCEL));
    assert_eq!(std::fs::read(path.join("a.txt")).unwrap(), b"one");
    std::fs::write(path.join("b.txt"), b"new").unwrap();
    assert_eq!(transaction(dir, &files, true, |_| true), Err(CHANGED));
    assert_eq!(std::fs::read(path.join("a.txt")).unwrap(), b"one");
    std::fs::write(path.join("b.txt"), b"two").unwrap();
    transaction(dir, &files, true, |_| true).unwrap();
    std::fs::remove_dir(folder).unwrap();
}

#[test]
fn wix_payload() {
    let data = std::fs::read(std::env::var("WXE_TEST_MSI").unwrap()).unwrap();
    let package = msi::parse(&data).unwrap();
    assert_eq!(package.name, "anyOS MSI Demo");
    assert_eq!(package.directory, "MsiDemo");
    assert_eq!(package.files.len(), 2);
    for n in (0..data.len()).step_by(512) {
        assert!(msi::parse(&data[..n]).is_none());
    }
    for (needle, replacement) in [
        (b"MsiDemo".as_slice(), b"../demo".as_slice()),
        (b"hello.txt", b"../xx.txt"),
        (b"MSCF", b"ABCD"),
    ] {
        let mut corrupt = data.clone();
        let off = corrupt
            .windows(needle.len())
            .position(|s| s == needle)
            .unwrap();
        corrupt[off..off + needle.len()].copy_from_slice(replacement);
        assert!(msi::parse(&corrupt).is_none());
    }
}

#[test]
fn preview_database() {
    let data = std::fs::read(std::env::var("WXE_TEST_MSI").unwrap()).unwrap();
    msi::preview(&data, |p| {
        assert!(p.actions > 0);
        assert_eq!(p.custom_actions, 0);
        assert_eq!(p.components, [("Example", Some(true))]);
    })
    .unwrap();
}
