//! Build via rustc --edition 2021 --test tests/compat/windows_msi_engine.rs.
//! Set WXE_TEST_MSI to the package generated from windows_msi_payload.wxs.
extern crate alloc;
extern crate self as anyos_std;
#[path = "../../libs/stdlib/src/crypto.rs"]
pub mod crypto;
#[path = "../../libs/stdlib/src/host/fs.rs"]
mod host;
// The answers of the system for texts of a live session.
mod timezone {
    pub struct Now { pub year: u16, pub month: u8, pub day: u8, pub hour: u8, pub minute: u8, pub second: u8 }
    pub fn now() -> Now {
        Now { year: 2026, month: 12, day: 31, hour: 1, minute: 2, second: 3 }
    }
}
mod sys {
    pub fn get_hostname(out: &mut [u8]) -> u32 {
        out[..4].copy_from_slice(b"host");
        4
    }
}
mod process {
    pub fn getuid() -> u16 {
        0
    }
    pub fn getusername(_: u16, out: &mut [u8]) -> u32 {
        super::sys::get_hostname(out)
    }
}
mod config {
    pub struct WxeConfig {
        pub drive_c: String,
    }
    impl WxeConfig {
        pub fn defaults() -> Self {
            Self {
                drive_c: super::fs::DRIVE.with(|drive| drive.borrow().clone()),
            }
        }
    }
}

mod fs {
    pub use super::host::{
        chmod_unix, close, fsync, lseek64, lstat, mkdir, open, rename, O_CREATE, O_EXLOCK, O_WRITE,
    };
    // Adapt host directory metadata to the native ReadDir shape.
    pub struct Entry {
        pub name: String,
        pub file_type: u8,
        pub is_symlink: bool,
    }

    impl Entry {
        pub fn is_dir(&self) -> bool {
            self.file_type == 1
        }
    }

    pub fn read_dir(path: &str) -> std::io::Result<std::vec::IntoIter<Entry>> {
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(path)? {
            let e = entry?;
            let ty = e.file_type()?;
            entries.push(Entry {
                name: e.file_name().to_string_lossy().into_owned(),
                file_type: ty.is_dir() as u8,
                is_symlink: ty.is_symlink(),
            });
        }
        Ok(entries.into_iter())
    }

    // Only the worker's two pipe descriptors use this transport. Every
    // package, cache, receipt and transaction path goes through real files.
    use std::{cell::RefCell, io::Read};
    thread_local! {
        pub static DRIVE: RefCell<String> = RefCell::new(String::new());
        pub static INPUT: RefCell<Option<Box<dyn Read>>> = RefCell::new(None);
        pub static OUTPUT: RefCell<Vec<u8>> = RefCell::new(Vec::new());
        pub static STDERR: RefCell<Option<Vec<u8>>> = const { RefCell::new(None) };
    }
    pub fn read(fd: u32, buf: &mut [u8]) -> u32 {
        if fd != 0 {
            return super::host::read(fd, buf);
        }
        let count = buf.len().min(4093);
        INPUT.with_borrow_mut(|pipe| pipe.as_mut().unwrap().read(&mut buf[..count]).unwrap() as u32)
    }

    thread_local! {
        pub static FAIL_PAYLOAD: std::cell::Cell<Option<&'static [u8]>> = const { std::cell::Cell::new(None) };
        pub static FAIL_WRITES: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
        pub static FAIL_UNLINK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    pub fn write(fd: u32, bytes: &[u8]) -> u32 {
        if fd == 1 {
            OUTPUT.with(|pipe| pipe.borrow_mut().extend_from_slice(bytes));
            return bytes.len() as u32;
        }
        if fd == 2 {
            STDERR.with_borrow_mut(|log| {
                if let Some(log) = log { log.extend_from_slice(bytes); }
            });
        }
        // Fail once during publication, after validation and staging.
        if FAIL_PAYLOAD.with(|fail| fail.get() == Some(bytes)) {
            FAIL_PAYLOAD.set(None);
            return super::host::write(fd, &bytes[..bytes.len() / 2]);
        }
        if FAIL_WRITES.with(|fail| {
            let n = fail.get();
            fail.set(n.saturating_sub(1));
            n != 0
        }) {
            return super::host::write(fd, &bytes[..bytes.len() / 2]);
        }
        super::host::write(fd, bytes)
    }
    pub fn unlink(path: &str) -> u32 {
        if FAIL_UNLINK.with(|fail| fail.replace(false)) {
            return u32::MAX;
        }
        super::host::unlink(path)
    }
}

#[path = "../../libs/libwxecore/src/msi/mod.rs"]
mod msi;
#[path = "../../libs/libwxecore/src/typelib.rs"]
mod typelib;
#[path = "../../libs/libwxecore/src/sltg.rs"]
mod sltg;
#[path = "../../libs/libwxecore/src/msft.rs"]
mod msft;
#[path = "../../libs/libwxecore/src/automation_abi.rs"]
mod automation_abi;
#[path = "../../libs/libwxecore/src/apartment_abi.rs"]
mod apartment_abi;
#[path = "../../libs/libshelllink/src/codec.rs"]
mod shell_link;

// Host fixture for the generated WXE DLL. The production resolver verifies
// the architecture and file format of the replacement as well.
mod rootfs {
    pub fn generated_runtime(path: &str) -> bool {
        path.eq_ignore_ascii_case("Windows/System32/vcruntime140.dll")
    }

    pub fn redistributable_fallback(path: &str, data: &[u8]) -> Option<Vec<u8>> {
        (path == "Windows/System32/runtime.dll" && data == b"native"
            || generated_runtime(path) && data.starts_with(b"MZ"))
            .then(|| b"generated".to_vec())
    }
}

#[test]
fn runtime_replacement_verification_rollback_and_uninstall() {
    use msi::transaction::{transaction_at, verify_at, CHANGED};
    let root = std::env::temp_dir().join(format!("msi-runtime-{}", std::process::id()));
    std::fs::create_dir_all(root.join("Windows/System32")).unwrap();
    let dir = root.to_str().unwrap();
    let dll = "Windows/System32/runtime.dll";
    let path = root.join(dll);
    let files = vec![
        (dll.into(), b"native".to_vec()),
        ("MSI-cache/.wxe-msi".into(), b"receipt".to_vec()),
    ];
    let run = |remove, publish| {
        transaction_at(dir, Some("MSI-cache"), &files, &[], remove, |_| true, || publish)
    };
    std::fs::write(&path, b"private").unwrap();
    assert_eq!(run(false, true), Err(CHANGED));
    assert_eq!(std::fs::read(&path).unwrap(), b"private");
    std::fs::write(&path, b"generated").unwrap();
    assert!(run(false, false).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"generated");
    run(false, true).unwrap();
    verify_at(dir, Some("MSI-cache"), &files, &[]).unwrap();
    assert!(run(true, false).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"native");
    std::fs::write(&path, b"modify").unwrap();
    assert_eq!(run(true, true), Err(CHANGED));
    std::fs::write(&path, b"native").unwrap();
    run(true, true).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"generated");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn removal_takes_changed_files_and_brings_them_back() {
    use msi::transaction::{transaction_at, verify_at, CHANGED};
    let root = std::env::temp_dir().join(format!("msi-changed-{}", std::process::id()));
    std::fs::create_dir_all(root.join("Windows/Temp")).unwrap();
    let dir = root.to_str().unwrap();
    let files = vec![
        ("App/settings.xml".into(), b"new".to_vec()),
        ("App/gone.txt".into(), b"text".to_vec()),
        ("App/same.txt".into(), b"same".to_vec()),
        ("MSI-cache/.wxe-msi".into(), b"receipt".to_vec()),
    ];
    let run = |remove, publish| {
        transaction_at(dir, Some("MSI-cache"), &files, &[], remove, |_| true, || publish)
    };
    run(false, true).unwrap();
    let settings = root.join("App/settings.xml");
    std::fs::write(&settings, b"written by an action").unwrap();
    std::fs::remove_file(root.join("App/gone.txt")).unwrap();
    assert_eq!(verify_at(dir, Some("MSI-cache"), &files, &[]), Err(CHANGED));
    assert!(run(true, false).is_err());
    assert_eq!(std::fs::read(&settings).unwrap(), b"written by an action");
    assert_eq!(std::fs::read(root.join("App/same.txt")).unwrap(), b"same");
    assert!(!root.join("App/gone.txt").exists());
    // The installer's own record is no such file.
    let record = root.join("MSI-cache/.wxe-msi");
    std::fs::write(&record, b"other").unwrap();
    assert_eq!(run(true, true), Err(CHANGED));
    std::fs::write(&record, b"receipt").unwrap();
    run(true, true).unwrap();
    assert!(!root.join("App").exists() && !root.join("MSI-cache").exists());
    assert_eq!(std::fs::read_dir(root.join("Windows/Temp")).unwrap().count(), 0);
    std::fs::remove_dir_all(&root).unwrap();
}

/// A library without code whose version resource says `version`.
fn versioned_image(version: [u16; 4], text: &[u8]) -> Vec<u8> {
    let mut image = vec![0u8; 0x400];
    let mut put = |at: usize, bytes: &[u8]| image[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, b"MZ");
    put(0x3c, &0x40u32.to_le_bytes());
    put(0x40, b"PE\0\0");
    put(0x46, &1u16.to_le_bytes()); // sections
    put(0x54, &0xe0u16.to_le_bytes()); // size of the optional header
    put(0x58, &0x10bu16.to_le_bytes());
    put(0x58 + 96 + 16, &0x1000u32.to_le_bytes()); // resource directory
    let section = 0x58 + 0xe0;
    for (at, value) in [(12, 0x1000u32), (16, 0x200), (20, 0x200)] {
        put(section + at, &value.to_le_bytes());
    }
    // Type, name and language, then the data entry and the version itself.
    for (at, id, next) in [(0u32, 16u32, 0x8000_0018u32), (0x18, 1, 0x8000_0030), (0x30, 0x409, 0x48)] {
        let at = 0x200 + at as usize;
        put(at + 14, &1u16.to_le_bytes());
        put(at + 16, &id.to_le_bytes());
        put(at + 20, &next.to_le_bytes());
    }
    put(0x248, &0x1060u32.to_le_bytes());
    let fixed = 0x260 + 40;
    put(fixed, &0xfeef_04bdu32.to_le_bytes());
    for (at, part) in [(10, 0), (8, 1), (14, 2), (12, 3)] {
        put(fixed + at, &version[part].to_le_bytes());
    }
    image.extend_from_slice(text);
    image
}

#[test]
fn versions_decide_about_files_of_others() {
    use msi::transaction::{apply_versions, Input, Mode, CHANGED};
    let root = std::env::temp_dir().join(format!("msi-versions-{}", std::process::id()));
    for folder in ["Windows/Temp", "Windows/System32", "Program Files (x86)"] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
    }
    let dir = root.to_str().unwrap();
    let system = |name: &str| root.join("Windows/System32").join(name);
    let names = ["older.dll", "newer.dll", "equal.dll", "plain.dll", "older.txt", "fresh.dll"];
    let old = |name: &str| match name {
        "older.dll" => versioned_image([1, 9, 0, 0], b"found"),
        "newer.dll" => versioned_image([2, 0, 0, 1], b"found"),
        "equal.dll" => versioned_image([2, 0, 0, 0], b"found"),
        _ => b"found".to_vec(),
    };
    for name in &names[..5] {
        std::fs::write(system(name), old(name)).unwrap();
    }
    let version = msi::versioning::Rule::Version([2, 0, 0, 0]);
    let install = |cache: &str, publish: bool, mode| {
        let mut files: Vec<_> = names
            .iter()
            .map(|n| (format!("Windows/System32/{n}"), versioned_image([2, 0, 0, 0], b"package")))
            .collect();
        files.push((format!("{cache}/.wxe-msi"), b"receipt".to_vec()));
        let inputs: Vec<_> = files.iter().map(|(n, d)| (n, Input::Memory(d))).collect();
        let versions: Vec<_> = files[..6]
            .iter()
            .map(|(n, _)| {
                let follows = n.ends_with(".txt");
                let parent = "Windows/System32/older.dll".into();
                (n.clone(), if follows { msi::versioning::Rule::Follows(parent) } else { version.clone() })
            })
            .collect();
        apply_versions(dir, Some(cache), &inputs, &[], &versions, mode, |_| true, || publish)
    };
    let ours = versioned_image([2, 0, 0, 0], b"package");
    let state = |changed: bool| {
        for name in &names[..5] {
            let replaced = changed && matches!(*name, "older.dll" | "plain.dll" | "older.txt");
            let expected = if replaced { ours.clone() } else { old(name) };
            assert_eq!(std::fs::read(system(name)).unwrap(), expected, "{name}");
        }
    };
    let (first, second) = ("Program Files (x86)/MSI-one", "Program Files (x86)/MSI-two");
    // A failure brings the replaced files back.
    assert!(install(first, false, Mode::Install).is_err());
    state(false);
    assert!(!system("fresh.dll").exists() && !root.join(first).exists());
    install(first, true, Mode::Install).unwrap();
    state(true);
    install(first, true, Mode::Verify).unwrap();
    // Another product with the same files. Its file is found by the second.
    install(second, true, Mode::Install).unwrap();
    install(first, true, Mode::Remove).unwrap();
    state(true);
    assert_eq!(std::fs::read(system("fresh.dll")).unwrap(), ours);
    install(second, true, Mode::Verify).unwrap();
    install(second, true, Mode::Remove).unwrap();
    state(true);
    assert!(!root.join(first).exists() && !root.join(second).exists());
    // Two different files without versions are still refused.
    let name = "Windows/System32/plain.dll".to_string();
    let inputs = [(&name, Input::Memory(b"other"))];
    std::fs::write(system("plain.dll"), b"found").unwrap();
    let refused = apply_versions(dir, Some(first), &inputs, &[], &[], Mode::Install, |_| true, || true);
    assert_eq!(refused, Err(CHANGED));
    assert_eq!(std::fs::read(system("plain.dll")).unwrap(), b"found");
    assert_eq!(std::fs::read_dir(root.join("Windows/Temp")).unwrap().count(), 0);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn generated_shortcut_preserves_an_equivalent_existing_link() {
    use msi::transaction::{apply_versions, Input, Mode, CHANGED, IO};
    use msi::versioning::Rule;
    use shell_link::{encode, Link};
    let root = std::env::temp_dir().join(format!("msi-shortcut-{}", std::process::id()));
    let name = String::from("Users/Menu/Demo/Viewer.lnk");
    let path = root.join(&name);
    let cache = "Program Files (x86)/MSI-viewer";
    let receipt = format!("{cache}/.wxe-msi");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::create_dir_all(root.join("Windows/Temp")).unwrap();
    std::fs::create_dir(root.join("Program Files (x86)")).unwrap();

    let link = |target: &str, description: &str, arguments: &str| {
        encode(&Link {
            target: target.into(),
            description: description.into(),
            arguments: arguments.into(),
            show: 1,
            ..Link::default() // No working directory in either shortcut.
        })
        .unwrap()
    };
    let target = r"C:\Program Files\Demo\Viewer.exe";
    let original = link(target, "Existing viewer", "/read");
    let generated = link(target, "View documents", "/read");
    assert_ne!(original, generated);
    let inputs = [
        (&name, Input::Memory(&generated)),
        (&receipt, Input::Memory(b"receipt")),
    ];
    let rules = [(name.clone(), Rule::Shortcut)];
    let run = |versions: &[(String, Rule)], mode, publish| {
        apply_versions(
            root.to_str().unwrap(), Some(cache), &inputs, &[], versions, mode, |_| true, || publish,
        )
    };
    // Only the Shortcut table supplies a rule. The same .lnk as an ordinary
    // payload still needs an exact byte match.
    let reject = |bytes: &[u8], versions: &[(String, Rule)]| {
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(run(versions, Mode::Install, true), Err(CHANGED));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert!(!root.join(cache).exists());
    };
    reject(&link(target, "View documents", "/edit"), &rules);
    reject(&link(r"C:\Other\Viewer.exe", "View documents", "/read"), &rules);
    reject(&generated[..40], &rules);
    reject(&original, &[]);

    std::fs::write(&path, &original).unwrap();
    let check = |installed: bool| {
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert_eq!(root.join(&receipt).is_file(), installed);
        assert_eq!(root.join(cache).exists(), installed);
    };
    assert_eq!(run(&rules, Mode::Install, false), Err(IO));
    check(false);
    run(&rules, Mode::Install, true).unwrap();
    check(true);
    run(&rules, Mode::Verify, true).unwrap();
    check(true);
    assert_eq!(run(&rules, Mode::Remove, false), Err(IO));
    check(true);
    run(&rules, Mode::Remove, true).unwrap();
    check(false);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn generated_shortcut_size_and_drive_root() {
    use msi::transaction::{apply_versions, Input, Mode, CHANGED};
    use msi::versioning::Rule;
    use shell_link::{encode, Link};
    let root = std::env::temp_dir().join(format!("msi-root-link-{}", std::process::id()));
    std::fs::create_dir_all(root.join("Windows/Temp")).unwrap();
    std::fs::create_dir(root.join("Program Files (x86)")).unwrap();
    let cache = "Program Files (x86)/MSI-root-link";
    let receipt = format!("{cache}/.wxe-msi");
    let name = String::from("Viewer.lnk");
    let path = root.join(&name);
    let link = |target: &str, folder: &str, length| {
        encode(&Link {
            target: target.into(),
            folder: folder.into(),
            description: "x".repeat(length),
            show: 1,
            ..Link::default()
        })
        .unwrap()
    };
    let check = |old: &[u8], new: &[u8], equivalent: bool| {
        std::fs::write(&path, old).unwrap();
        let files = [(&name, Input::Memory(new)), (&receipt, Input::Memory(b"receipt"))];
        let rules = [(name.clone(), Rule::Shortcut)];
        let run = |mode| {
            apply_versions(
                root.to_str().unwrap(), Some(cache), &files, &[], &rules, mode, |_| true, || true,
            )
        };
        if equivalent {
            run(Mode::Install).unwrap();
            run(Mode::Verify).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), old);
            run(Mode::Remove).unwrap();
        } else {
            assert_eq!(run(Mode::Install), Err(CHANGED));
        }
        assert_eq!(std::fs::read(&path).unwrap(), old);
        assert!(!root.join(cache).exists());
    };
    // Vary the ANSI path by one byte to hit both sides of the limit
    // with complete links and whole UTF-16 description characters.
    for (target, size) in [(r"C:\View.exe", 65536), (r"C:\View1.exe", 65537)] {
        let new = link(target, "", 1);
        let old = link(target, "", 1 + (size - new.len()) / 2);
        assert_eq!(old.len(), size);
        check(&old, &new, size == 65536);
        check(&old, &old, true); // Exact matches need no semantic comparison.
    }
    let target = r"C:\View.exe";
    check(&link(target, r"C:\", 1), &link(target, "", 1), false);
    check(&link(target, r"C:\", 1), &link(target, r"c:\", 2), true);
    for relative in [r"\View.exe", "C:View.exe"] {
        check(&link(relative, "", 1), &link(relative, "", 2), false);
    }
    std::fs::remove_dir_all(root).unwrap();
}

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
    msi::transaction::verify_at(dir, None, &files, &[]).unwrap();
    assert_eq!(transaction(dir, &files, true, |n| n == 0), Err(CANCEL));
    assert_eq!(std::fs::read(path.join("a.txt")).unwrap(), b"one");
    std::fs::write(path.join("b.txt"), b"new").unwrap();
    assert_eq!(msi::transaction::verify_at(dir, None, &files, &[]), Err(CHANGED));
    assert_eq!(std::fs::read(path.join("b.txt")).unwrap(), b"new");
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

#[test]
fn nested_removal_and_cancellation() {
    use msi::transaction::{transaction, CANCEL, CHANGED, UNSUPPORTED};
    let root = std::env::temp_dir().join(format!("msi-nested-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let path = root.join("app");
    let dir = path.to_str().unwrap();
    let files = vec![
        ("Assets/Local/test.txt".into(), b"one".to_vec()),
        ("readme".into(), b"two".to_vec()),
    ];
    for conflict in [
        "Assets",
        "assets/test.txt",
        "Assets/Local/Test.txt",
        "../test.txt",
    ] {
        let mut bad = files.clone();
        bad.push((conflict.into(), Vec::new()));
        assert_eq!(transaction(dir, &bad, false, |_| true), Err(UNSUPPORTED));
        assert!(!path.exists());
    }
    assert_eq!(transaction(dir, &files, false, |i| i == 0), Err(CANCEL));
    assert!(!path.exists());
    transaction(dir, &files, false, |_| true).unwrap();
    let nested = path.join("Assets/Local/test.txt");
    assert_eq!(transaction(dir, &files, true, |i| i == 0), Err(CANCEL));
    assert_eq!(std::fs::read(&nested).unwrap(), b"one");
    std::fs::write(&nested, b"edit").unwrap();
    assert_eq!(transaction(dir, &files, true, |_| true), Err(CHANGED));
    std::fs::write(&nested, b"one").unwrap();
    let extra = path.join("Assets/extra");
    std::fs::write(&extra, b"user").unwrap();
    assert_eq!(transaction(dir, &files, true, |_| true), Err(CHANGED));
    std::fs::remove_file(extra).unwrap();
    transaction(dir, &files, true, |_| true).unwrap();
    assert!(!path.exists());
    std::fs::remove_dir(root).unwrap();
}

#[test]
#[ignore = "Set WXE_TEST_NESTED_MSI to the package generated from windows_msi_nested.wxs"]
fn nested_package() {
    let data = std::fs::read(std::env::var("WXE_TEST_NESTED_MSI").unwrap()).unwrap();
    let package = msi::parse(&data).unwrap();
    assert_eq!(package.directory, "MsiNested");
    assert_eq!(package.files.len(), 2);
    assert!(package
        .files
        .iter()
        .any(|(path, _)| path == "Assets/Local/second.txt"));
    assert!(package.files.iter().any(|(path, _)| path == "hello.txt"));
    let mut invalid = data.clone();
    let start = invalid.windows(6).position(|w| w == b"Assets").unwrap();
    invalid[start..start + 6].copy_from_slice(b"../dir");
    assert!(msi::parse(&invalid).is_none());
}

#[test]
#[ignore = "Set WXE_TEST_CAB_MSI to an MSI containing one embedded cabinet"]
fn embedded_payload() {
    let input = std::fs::read(std::env::var("WXE_TEST_CAB_MSI").unwrap()).unwrap();
    let (files, bytes, hashes) = msi::verify_payload(&input).unwrap();
    println!("{files} files, {bytes} bytes, {hashes} hashes");
    assert!(files > 0);
    assert!(msi::verify_payload(&input[..input.len()-1]).is_none());
}

#[test]
#[ignore = "Set WXE_TEST_CAB_MSI to the package to inspect"]
fn feature_selection() {
    let input = std::fs::read(std::env::var("WXE_TEST_CAB_MSI").unwrap()).unwrap();
    msi::preview_with_properties(&input, "C2RINT=1 ADDLOCAL=ALL", |p| {
        let selected = p.features.iter().filter(|(_, s)| *s == Some(true)).count();
        let uncertain = p.features.iter().filter(|(_, s)| s.is_none()).count();
        println!("{} features, {selected} selected, {uncertain} uncertain, {} components",
                 p.features.len(),p.components.len());
        assert!(!p.features.is_empty());
    }).unwrap();
}

#[test]
#[ignore = "Set WXE_TEST_FEATURE_MSI to the package generated from windows_msi_features.wxs"]
fn shared_component() {
    let input = std::fs::read(std::env::var("WXE_TEST_FEATURE_MSI").unwrap()).unwrap();
    let pkg = msi::parse(&input).unwrap();
    assert_eq!(pkg.features, [("Extra".into(),false),("Main".into(),true)]);
    assert_eq!(pkg.files.len(), 2);
    for name in ["shared.txt","hello.txt"] {
        assert!(pkg.files.iter().any(|(path,_)| path==name));
    }
}

#[test]
#[ignore = "Set WXE_TEST_CONDITIONAL_MSI to the package from build-msi-conditional.sh"]
fn conditional_component() {
    let data = std::fs::read(std::env::var("WXE_TEST_CONDITIONAL_MSI").unwrap()).unwrap();
    msi::preview_with_properties(&data, "ADDLOCAL=ALL", |p| {
        assert_eq!(p.custom_actions, 1);
        assert!(p.features.iter().all(|(_, v)| *v == Some(true)));
        assert!(p.components.contains(&("Example", Some(true))));
        assert!(p.components.contains(&("Optional", Some(false))));
    })
    .unwrap();
    assert!(msi::parse(&data).is_some());
    // An unresolved reference cannot select a component or become a path.
    let mut broken = data.clone();
    let reference = b"[ProgramFilesFolder]";
    let pos = broken.windows(reference.len()).position(|w| w == reference).unwrap();
    broken[pos + 1] = b'X';
    assert!(msi::parse(&broken).is_none());
}

#[test]
#[ignore = "WXE_TEST_FOLDERS_MSI from windows_msi_folders.wxs"]
fn explicit_directories() {
    use msi::transaction::{transaction_with_publish, CANCEL, CHANGED};
    let data = std::fs::read(std::env::var("WXE_TEST_FOLDERS_MSI").unwrap()).unwrap();
    let pkg = msi::parse(&data).unwrap();
    assert_eq!(pkg.folders, ["Assets/Cache"]);
    let root = std::env::temp_dir().join(format!("msi-folders-{}", std::process::id()));
    let dir = root.to_str().unwrap();
    let run = |remove, proceed, publish| {
        transaction_with_publish(dir, &pkg.files, &pkg.folders, remove, |_| proceed, || publish)
    };
    for bad in ["../outside", ".wxe-msi", "hello.txt", "assets/Other"] {
        assert!(transaction_with_publish(dir, &pkg.files, &[bad.into()], false, |_| true, || true).is_err());
        assert!(!root.exists());
    }
    assert_eq!(run(false, false, true), Err(CANCEL));
    assert!(!root.exists());
    run(false, true, true).unwrap();
    let cache = root.join("Assets/Cache");
    assert!(cache.is_dir());
    let saved = cache.join("user.txt");
    std::fs::write(&saved, b"saved").unwrap();
    assert_eq!(run(true, true, true), Err(CHANGED));
    assert_eq!(std::fs::read(&saved).unwrap(), b"saved");
    std::fs::remove_file(saved).unwrap();
    assert!(run(true, true, false).is_err());
    assert!(cache.is_dir());
    run(true, true, true).unwrap();
    assert!(!root.exists());
}

#[test]
fn shared_folders_rollback_and_uninstall() {
    use msi::transaction::{transaction_at, CANCEL, CHANGED};
    let root = std::env::temp_dir().join(format!("msi-shared-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let common = root.join("Common Files");
    std::fs::create_dir(&common).unwrap();
    let dir = root.to_str().unwrap();
    let files = vec![
        ("Common Files/A/test.dll".into(), b"payload".to_vec()),
        ("Program Files/B/test.exe".into(), b"program".to_vec()),
        ("MSI-cache/.wxe-msi".into(), b"receipt".to_vec()),
    ];
    let run = |remove, cancel, publish| {
        transaction_at(dir, Some("MSI-cache"), &files, &[], remove, |i| i != cancel, || publish)
    };
    assert_eq!(run(false, 1, true), Err(CANCEL));
    assert!(common.exists() && !common.join("A").exists());
    assert!(run(false, 10, false).is_err());
    assert!(!root.join("Program Files").exists());
    run(false, 10, true).unwrap();
    assert_eq!(run(false, 10, true), Err(CHANGED));
    assert_eq!(run(true, 1, true), Err(CANCEL));
    assert_eq!(std::fs::read(common.join("A/test.dll")).unwrap(), b"payload");
    std::fs::write(common.join("A/local.txt"), b"keep").unwrap();
    let verify = || msi::transaction::verify_at(dir, Some("MSI-cache"), &files, &[]);
    verify().unwrap();
    let owner = root.join("MSI-cache/wxe-ownership.bin");
    let original = std::fs::read(&owner).unwrap();
    std::fs::write(&owner, [0]).unwrap();
    assert_eq!(verify(), Err(CHANGED));
    assert_eq!(std::fs::read(&owner).unwrap(), [0]);
    std::fs::write(&owner, &original).unwrap();
    verify().unwrap();
    run(true, 10, true).unwrap();
    assert_eq!(std::fs::read(common.join("A/local.txt")).unwrap(), b"keep");
    assert!(!root.join("Program Files").exists() && !root.join("MSI-cache").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_product_whose_menu_was_moved_can_be_removed() {
    use msi::transaction::{transaction_at, verify_at, CHANGED};
    let root = std::env::temp_dir().join(format!("msi-moved-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(root.join("Users")).unwrap();
    let dir = root.to_str().unwrap();
    let files = vec![
        ("Users/Menu/Demo/Demo.lnk".into(), b"link".to_vec()),
        ("Program Files/Demo/demo.exe".into(), b"program".to_vec()),
        ("MSI-cache/.wxe-msi".into(), b"receipt".to_vec()),
    ];
    let run = |remove| transaction_at(dir, Some("MSI-cache"), &files, &[], remove, |_| true, || true);
    run(false).unwrap();
    std::fs::remove_dir_all(root.join("Users/Menu")).unwrap();
    assert_eq!(verify_at(dir, Some("MSI-cache"), &files, &[]), Err(CHANGED));
    run(true).unwrap();
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "WXE_STREAM_MSI must include a nonempty checksummed cabinet"]
fn checked_payload_rejects_late_failure() {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(std::env::var("WXE_STREAM_MSI").unwrap()).unwrap();
    let size = file.metadata().unwrap().len() as usize;
    let mut read = |at: usize, buf: &mut [u8]| {
        assert!(buf.len() <= 256 * 1024);
        file.seek(SeekFrom::Start(at as u64)).ok()?;
        file.read_exact(buf).ok()
    };
    // Trace the final cabinet read instead of guessing its location in the
    // file. The last sector on disk may belong to a different stream.
    let mut last = None;
    let stats = msi::stream::verify(size, |at, buf| {
        read(at, buf)?;
        if !buf.is_empty() {
            last = Some(at + buf.len() - 1);
        }
        Some(())
    })
    .expect("intact package");
    println!("files, bytes, hashes = {stats:?}");
    assert!(stats.0 > 0 && stats.1 > 0);
    let last = last.unwrap();
    for io_error in [true, false] {
        let mut injected = false;
        let result = msi::stream::verify(size, |at, buf| {
            read(at, buf)?;
            if (at..at + buf.len()).contains(&last) {
                injected = true;
                if io_error {
                    return None;
                }
                buf[last - at] ^= 1;
            }
            Some(())
        });
        assert!(injected, "did not reach the last data block");
        assert_eq!(result, None, "I/O failure = {io_error}");
    }
}

#[test]
#[ignore = "WXE_STREAM_MSI with a nonempty stored or MSZIP cabinet"]
fn stage_payload_to_private_scratch() {
    use std::io::{Read, Seek, SeekFrom, Write};
    let mut file = std::fs::File::open(std::env::var("WXE_STREAM_MSI").unwrap()).unwrap();
    let size = file.metadata().unwrap().len() as usize;
    let mut read = |at: usize, buf: &mut [u8]| {
        file.seek(SeekFrom::Start(at as u64)).ok()?;
        file.read_exact(buf).ok()
    };
    let path = std::env::temp_dir().join(format!("wxe-stage-{}", std::process::id()));
    let mut spool = std::fs::File::create_new(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let payload = msi::stream::stage(size, &mut read, usize::MAX, |bytes| {
        assert!(!bytes.is_empty() && bytes.len() <= 32768);
        spool.write_all(bytes).ok()
    }).unwrap();
    spool.flush().unwrap();
    assert_eq!(spool.metadata().unwrap().len(), payload.bytes as u64);
    let mut ranges: Vec<_> = payload.files.values().map(|r| (r.start, r.end)).collect();
    ranges.sort_unstable();
    let mut offset = 0;
    for (start, end) in ranges {
        assert_eq!(start, offset);
        offset = end;
    }
    assert_eq!(offset, payload.bytes);
    println!("{} staged files, {} bytes", payload.files.len(), offset);
    if let Ok(reference) = std::env::var("WXE_STREAM_REFERENCE") {
        let key = std::env::var("WXE_STREAM_KEY").unwrap();
        let range = &payload.files[&key];
        spool.seek(SeekFrom::Start(range.start as u64)).unwrap();
        let mut actual = vec![0; range.len()];
        spool.read_exact(&mut actual).unwrap();
        assert!(actual == std::fs::read(reference).unwrap());
    }
    // Exercise file publication only, never run package actions or derive
    // installation paths from untrusted cabinet member names.
    use msi::transaction::{apply_inputs, Input, Mode};
    use std::cell::RefCell;
    let spool = RefCell::new(spool);
    let load = |at: usize, buf: &mut [u8]| {
        let mut f = spool.borrow_mut();
        f.seek(SeekFrom::Start(at as u64)).is_ok() && f.read_exact(buf).is_ok()
    };
    let plan = msi::stream::destinations(&payload).expect("cost file paths");
    println!("{} active file destinations", plan.len());
    assert!(!plan.is_empty());
    let files: Vec<_> = plan.iter().map(|(name, r)| (name, Input::Staged {
        at: r.start, len: r.len(), read_at: &load,
    })).collect();
    let root = std::env::temp_dir().join(format!("wxe-tx-{}", std::process::id()));
    let run = |mode| apply_inputs(root.to_str().unwrap(), None, &files, &[], mode, |_| true, || true);
    run(Mode::Install).unwrap();
    run(Mode::Verify).unwrap();
    run(Mode::Remove).unwrap();
    assert!(!root.exists());
    assert!(msi::stream::stage(size, &mut read, offset - 1, |_| panic!("over budget")).is_none());
    let mut written = 0;
    assert!(msi::stream::stage(size, read, offset, |bytes| {
        written += bytes.len();
        (written < offset).then_some(())
    }).is_none());
    assert_eq!(written, offset);
}

#[test]
fn staged_transaction_rollback() {
    use msi::transaction::{apply_inputs, Input, Mode, CHANGED, IO};
    use std::cell::Cell;
    let root = std::env::temp_dir().join(format!("wxe-rollback-{}", std::process::id()));
    let first = String::from("a.txt");
    let second = String::from("sub/b.bin");
    let fail = Cell::new(true);
    let load = |at: usize, buf: &mut [u8]| {
        assert!(buf.len() <= 32768);
        if fail.get() && at >= 32768 {
            return false;
        }
        buf.fill((at >> 15) as u8);
        true
    };
    let files = [
        (&first, Input::Memory(b"one")),
        (&second, Input::Staged { at: 5, len: 65537, read_at: &load }),
    ];
    let run = |mode, ok| {
        apply_inputs(root.to_str().unwrap(), None, &files, &[], mode, |_| true, || ok)
    };
    assert_eq!(run(Mode::Install, true), Err(IO));
    assert!(!root.exists());
    fail.set(false);
    assert_eq!(run(Mode::Install, false), Err(IO));
    assert!(!root.exists());
    run(Mode::Install, true).unwrap();
    assert_eq!(run(Mode::Remove, false), Err(IO));
    run(Mode::Verify, true).unwrap();
    let path = root.join(&second);
    let mut bytes = std::fs::read(&path).unwrap();
    assert_eq!((bytes[0], bytes[32768], bytes[65536]), (0, 1, 2));
    bytes[65536] = 3;
    std::fs::write(&path, &bytes).unwrap();
    assert_eq!(run(Mode::Remove, true), Err(CHANGED));
    assert!(root.join(&first).is_file() && path.exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn staged_cleanup_failure_in_shared_folder_reports_incomplete_rollback() {
    use msi::transaction::{apply_inputs, Input, Mode, ROLLBACK};
    let root = std::env::temp_dir().join(format!("wxe-shared-cleanup-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let first = String::from("first.bin");
    let second = String::from("second.bin");
    let load = |offset: usize, buf: &mut [u8]| {
        buf.fill(123);
        if offset != 0 {
            fs::FAIL_UNLINK.with(|fail| fail.set(true));
            return false;
        }
        true
    };
    let files = [
        (&first, Input::Memory(b"one")),
        (&second, Input::Staged { at: 0, len: 32769, read_at: &load }),
    ];
    let result = apply_inputs(root.to_str().unwrap(), Some("cache"), &files, &[],
                              Mode::Install, |_| true, || panic!("cannot publish"));
    assert_eq!(result, Err(ROLLBACK));
    assert!(!root.join(first).exists());
    assert!(!root.join("cache").exists());
    assert_eq!(std::fs::metadata(root.join(second)).unwrap().len(), 32768);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn memory_cleanup_failure_in_shared_folder_reports_incomplete_rollback() {
    use msi::transaction::{transaction_at, ROLLBACK};
    let root = std::env::temp_dir().join(format!("msi-partial-memory-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let files = vec![("app.dll".into(), b"payload".to_vec())];
    fs::FAIL_WRITES.with(|fail| fail.set(1));
    fs::FAIL_UNLINK.with(|fail| fail.set(true));
    let result = transaction_at(root.to_str().unwrap(), Some("cache"), &files, &[], false,
                                |_| true, || panic!("cannot publish"));
    assert_eq!(result, Err(ROLLBACK));
    assert_eq!(std::fs::read(root.join("app.dll")).unwrap(), b"pay");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn runtime_replacement_distinguishes_restored_from_missing_original() {
    use msi::transaction::{transaction_at, IO, ROLLBACK};
    let root = std::env::temp_dir().join(format!("msi-restore-memory-{}", std::process::id()));
    std::fs::create_dir_all(root.join("Windows/System32")).unwrap();
    let dll = "Windows/System32/runtime.dll";
    let files = vec![(dll.into(), b"native".to_vec())];
    let path = root.join(dll);
    std::fs::write(&path, b"generated").unwrap();
    for (failures, expected) in [(1, IO), (2, ROLLBACK)] {
        fs::FAIL_WRITES.with(|fail| fail.set(failures));
        let result = transaction_at(root.to_str().unwrap(), Some("cache"), &files, &[], false,
                                    |_| true, || panic!("cannot publish"));
        assert_eq!(result, Err(expected));
        if failures == 1 {
            assert_eq!(std::fs::read(&path).unwrap(), b"generated");
        } else {
            assert!(!path.exists());
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn staged_worker_cache_and_receipt_are_atomic() {
    use msi::transaction::{Input, Mode};
    let data = std::fs::read(std::env::var("WXE_TEST_MSI").unwrap()).unwrap();
    let expected = msi::parse(&data).unwrap();
    let read = |at: usize, buf: &mut [u8]| {
        buf.copy_from_slice(data.get(at..at + buf.len())?);
        Some(())
    };
    let scratch = std::cell::RefCell::new(Vec::new());
    let append = |buf: &[u8]| {
        scratch.borrow_mut().extend_from_slice(buf);
        Some(())
    };
    let staged = |at: usize, buf: &mut [u8]| {
        assert!(buf.len() <= 32768);
        buf.copy_from_slice(&scratch.borrow()[at..at + buf.len()]);
        true
    };
    let package = msi::stream::plan_default(data.len(), read, 65536, append, |size| {
        assert_eq!(size, scratch.borrow().len());
        Some(&staged)
    })
    .expect("strict staged plan");
    assert_eq!(package.code, expected.code);
    assert_eq!(package.directory, expected.directory);
    assert_eq!(package.files.len(), expected.files.len());
    let root = std::env::temp_dir().join(format!("wxe-staged-cache-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let base = root.join("Program Files (x86)");
    std::fs::create_dir(&base).unwrap();
    let dir = base.join(&package.directory);
    let fail = std::cell::Cell::new(None::<usize>);
    let source = |at: usize, buf: &mut [u8]| {
        if let Some(n) = fail.get() {
            if n == 0 {
                return false;
            }
            fail.set(Some(n - 1));
        }
        read(at, buf).is_some()
    };
    let apply = |mode, publish: bool| {
        msi::staged::apply(
            &package,
            root.to_str().unwrap(),
            "",
            Input::Staged {
                at: 0,
                len: data.len(),
                read_at: &source,
            },
            mode,
            || publish,
        )
    };
    // Fail while hashing the input, then again at actual publication.
    fail.set(Some(0));
    assert!(apply(Mode::Install, true).is_err());
    assert!(!dir.exists());
    fail.set(Some(data.len().div_ceil(32768)));
    assert!(apply(Mode::Install, true).is_err());
    assert!(!dir.exists());
    fail.set(None);
    assert!(apply(Mode::Install, false).is_err());
    assert!(!dir.exists());
    apply(Mode::Install, true).unwrap();
    assert_eq!(
        std::fs::read(dir.join(".wxe-msi")).unwrap(),
        msi::sha256::sha256(&data)
    );
    let cache = dir.join(format!(
        "wxe-{}.msi",
        package.code[1..37].to_ascii_lowercase()
    ));
    assert_eq!(std::fs::read(&cache).unwrap(), data);
    for (name, bytes) in expected.files {
        assert_eq!(std::fs::read(dir.join(name)).unwrap(), bytes);
    }
    apply(Mode::Verify, false).unwrap();
    std::fs::write(&cache, b"changed").unwrap();
    assert!(apply(Mode::Remove, true).is_err());
    assert!(dir.join(".wxe-msi").exists());
    std::fs::write(&cache, &data).unwrap();
    apply(Mode::Remove, true).unwrap();
    assert!(!dir.exists());
    std::fs::remove_dir(base).unwrap();
    std::fs::remove_dir(root).unwrap();
}

/// Generate WXE_LARGE_DEMO with wixl and windows_msi_payload.wxs, using
/// random bytes (>16 MiB) for hello.txt. Keep both inputs beside the MSI.
#[test]
#[ignore = "WXE_LARGE_DEMO requires a large wixl package and its original files"]
fn staged_worker_large_demo() {
    use msi::transaction::{Input, Mode};
    use std::{
        cell::RefCell,
        io::{Read, Seek, SeekFrom, Write},
    };
    let path = std::path::PathBuf::from(std::env::var("WXE_LARGE_DEMO").unwrap());
    let file = std::fs::File::open(&path).unwrap();
    let size = file.metadata().unwrap().len() as usize;
    assert!(size > 16 * 1024 * 1024);
    let load = |mut f: &std::fs::File, at: usize, buf: &mut [u8]| {
        assert!(buf.len() <= 256 * 1024);
        f.seek(SeekFrom::Start(at as u64)).is_ok() && f.read_exact(buf).is_ok()
    };
    let source = |at, buf: &mut [u8]| load(&file, at, buf);
    let root = std::env::temp_dir().join(format!("wxe-large-cache-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let base = root.join("Program Files (x86)");
    std::fs::create_dir(&base).unwrap();
    let scratch = root.join("payload");
    let writer = RefCell::new(std::fs::File::create_new(&scratch).unwrap());
    let reader = std::fs::File::open(&scratch).unwrap();
    std::fs::remove_file(scratch).unwrap();
    let staged = |at, buf: &mut [u8]| {
        assert!(buf.len() <= 32768);
        load(&reader, at, buf)
    };
    let package = msi::stream::plan_default(
        size,
        |at, buf| source(at, buf).then_some(()),
        128 * 1024 * 1024,
        |chunk| writer.borrow_mut().write_all(chunk).ok(),
        |n| {
            writer.borrow_mut().flush().ok()?;
            assert_eq!(reader.metadata().unwrap().len(), n as u64);
            Some(&staged)
        },
    )
    .expect("strict staged large MSI");
    drop(writer);
    let dir = base.join("MsiDemo");
    let apply = |mode| {
        msi::staged::apply(
            &package,
            root.to_str().unwrap(),
            "",
            Input::Staged {
                at: 0,
                len: size,
                read_at: &source,
            },
            mode,
            || true,
        )
    };
    apply(Mode::Install).unwrap();
    apply(Mode::Verify).unwrap();
    for file in ["hello.txt", "second.txt"] {
        let target = std::fs::read(dir.join(file)).unwrap();
        assert!(target == std::fs::read(path.parent().unwrap().join(file)).unwrap());
    }
    apply(Mode::Remove).unwrap();
    assert!(!dir.exists());
    std::fs::remove_dir(base).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
#[ignore = "WXE_STREAM_MSI must be the trial MSI requiring InstallShield actions"]
fn staged_worker_rejects_trial_requiring_actions() {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(std::env::var("WXE_STREAM_MSI").unwrap()).unwrap();
    let size = file.metadata().unwrap().len() as usize;
    assert_eq!(size, 439_024_128);
    let mut written = 0;
    let mut flushed = None;
    let rejected = msi::stream::plan_default(
        size,
        |at, buf| {
            assert!(buf.len() <= 256 * 1024);
            file.seek(SeekFrom::Start(at as u64)).ok()?;
            file.read_exact(buf).ok()
        },
        usize::MAX,
        |chunk| {
            written += chunk.len();
            Some(())
        },
        |size| {
            flushed = Some(size);
            Some(&|_, _| panic!("unavailable Binary actions must reject before scratch reads"))
        },
    );
    assert!(written > 0);
    assert_eq!(flushed, Some(written));
    assert!(rejected.is_none());
}

#[test]
fn staged_worker_rejects_bad_flush_and_changed_scratch() {
    let data = std::fs::read(std::env::var("WXE_TEST_MSI").unwrap()).unwrap();
    let scratch = std::cell::RefCell::new(Vec::new());
    let load = |at: usize, buf: &mut [u8]| {
        buf.copy_from_slice(&scratch.borrow()[at..at + buf.len()]);
        true
    };
    for flush in [false, true] {
        scratch.borrow_mut().clear();
        let package = msi::stream::plan_default(
            data.len(),
            |at, buf| {
                buf.copy_from_slice(data.get(at..at + buf.len())?);
                Some(())
            },
            65536,
            |buf| {
                scratch.borrow_mut().extend_from_slice(buf);
                Some(())
            },
            |_| {
                if !flush {
                    return None;
                }
                scratch.borrow_mut()[0] ^= 1;
                Some(&load)
            },
        );
        assert!(!scratch.borrow().is_empty());
        assert!(package.is_none());
    }
}

#[test]
fn worker_scratch_fails_closed_and_cleans_up() {
    use msi::scratch::{Scratch, MAX};
    let root = std::env::temp_dir().join(format!("wxe-scratch-{}", std::process::id()));
    let temp = root.join("Windows/Temp");
    std::fs::create_dir(&root).unwrap();
    let drive = root.to_str().unwrap();
    assert!(Scratch::new(drive).is_none());
    std::fs::create_dir(root.join("Windows")).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&root, &temp).unwrap();
        assert!(Scratch::new(drive).is_none());
        std::fs::remove_file(&temp).unwrap();
    }
    std::fs::create_dir(&temp).unwrap();
    assert!(Scratch::capture(drive, MAX + 1, |_| panic!()).is_none());
    let mut blocks = 0;
    assert!(Scratch::capture(drive, MAX, |buf| {
        assert_eq!(buf.len(), 65536);
        blocks += 1;
        blocks < 3
    })
    .is_none());
    assert_eq!(blocks, 3);
    assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);
    {
        let scratch = Scratch::new(drive).unwrap();
        scratch.append(b"hello").unwrap();
        let other = Scratch::new(drive).unwrap();
        assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 2);
        let mut buf = [0; 4];
        assert!(!scratch.read_at(0, &mut buf));
        assert!(scratch.seal(6).is_none());
        scratch.seal(5).unwrap();
        assert!(scratch.seal(5).is_none());
        assert!(scratch.append(b"x").is_none());
        assert!(scratch.read_at(1, &mut buf));
        assert_eq!(&buf, b"ello");
        assert!(!scratch.read_at(2, &mut buf));
        assert!(!scratch.read_at(usize::MAX, &mut buf));
        assert!(scratch.read_at(0, &mut buf));
        assert_eq!(&buf, b"hell");
        assert!(!other.read_at(0, &mut buf));
    }
    assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);
    std::fs::remove_dir(temp).unwrap();
    std::fs::remove_dir(root.join("Windows")).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
#[ignore = "WXE_LARGE_DEMO requires a large wixl package and its original files"]
fn worker_large_cache_reopen_and_rollback() {
    use msi::scratch::Scratch;
    use msi::transaction::{Input, Mode};
    use std::io::Read;
    let mut file = std::fs::File::open(std::env::var("WXE_LARGE_DEMO").unwrap()).unwrap();
    let size = file.metadata().unwrap().len() as usize;
    let root = std::env::temp_dir().join(format!("wxe-cached-{}", std::process::id()));
    let temp = root.join("Windows/Temp");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir_all(&temp).unwrap();
    let base = root.join("Program Files (x86)");
    std::fs::create_dir(&base).unwrap();
    let dir = base.join("MsiDemo");
    let drive = root.to_str().unwrap();
    let apply = |input: &Scratch, mode, publish| {
        let spool = Scratch::new(drive).unwrap();
        let staged = |at, buf: &mut [u8]| spool.read_at(at, buf);
        let read = |at, buf: &mut [u8]| input.read_at(at, buf);
        let package = msi::stream::plan_default(
            input.len().unwrap(),
            |at, buf| read(at, buf).then_some(()),
            msi::scratch::MAX,
            |chunk| spool.append(chunk),
            |n| {
                spool.seal(n)?;
                Some(&staged)
            },
        )
        .unwrap();
        let source = Input::Staged {
            at: 0,
            len: size,
            read_at: &read,
        };
        assert!(input.matches(source));
        msi::staged::apply(&package, drive, "", source, mode, || publish)
    };
    let mut count = 0;
    let upload = Scratch::capture(drive, size, |buf| {
        assert!(buf.len() <= 65536);
        count += 1;
        file.read_exact(buf).is_ok()
    })
    .unwrap();
    assert_eq!(count, size.div_ceil(65536));
    apply(&upload, Mode::Install, true).unwrap();
    drop(upload);
    assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);
    let path = dir.join("wxe-3bdb6920-8a74-46c9-bde8-ab876113adb1.msi");
    let cache = Scratch::reopen(drive, path.to_str().unwrap()).unwrap();
    apply(&cache, Mode::Verify, false).unwrap();
    assert!(apply(&cache, Mode::Remove, false).is_err());
    drop(cache);
    assert!(path.exists());
    let cache = Scratch::reopen(drive, path.to_str().unwrap()).unwrap();
    apply(&cache, Mode::Verify, false).unwrap();
    apply(&cache, Mode::Remove, true).unwrap();
    drop(cache);
    assert!(!dir.exists());
    assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);
    std::fs::remove_dir(temp).unwrap();
    std::fs::remove_dir(root.join("Windows")).unwrap();
    std::fs::remove_dir(base).unwrap();
    std::fs::remove_dir(root).unwrap();
}

fn worker_bytes(
    op: u16,
    size: u32,
    data: impl std::io::Read + 'static,
    properties: &str,
) -> Vec<u8> {
    worker_exchange(op, size, data, properties, Vec::new())
}

fn worker_exchange(
    op: u16,
    size: u32,
    data: impl std::io::Read + 'static,
    properties: &str,
    replies: Vec<u8>,
) -> Vec<u8> {
    use std::io::{Cursor, Read};
    let mut header = Vec::new();
    header.extend_from_slice(&op.to_le_bytes());
    header.extend_from_slice(&(properties.encode_utf16().count() as u16).to_le_bytes());
    header.extend_from_slice(&size.to_le_bytes());
    let tail: Vec<u8> = properties
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let input = Cursor::new(header)
        .chain(data)
        .chain(Cursor::new(tail))
        .chain(Cursor::new(replies));
    fs::INPUT.with(|pipe| *pipe.borrow_mut() = Some(Box::new(input)));
    msi::worker::run();
    fs::INPUT.with(|pipe| *pipe.borrow_mut() = None);
    fs::OUTPUT.with(|pipe| std::mem::take(&mut *pipe.borrow_mut()))
}

fn worker_pipe(
    op: u16,
    size: u32,
    data: impl std::io::Read + 'static,
    properties: &str,
) -> Vec<u32> {
    let response = worker_bytes(op, size, data, properties);
    assert_eq!(response.len() % 4, 0);
    response
        .chunks_exact(4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .collect()
}

fn run_wix_worker(path: &str, large: bool) {
    use std::io::Cursor;
    let size = std::fs::metadata(path).unwrap().len() as u32;
    assert_eq!(large, size > 16 * 1024 * 1024);
    let root = std::env::temp_dir().join(format!("wxe-worker-{large}-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let temp = root.join("Windows/Temp");
    std::fs::create_dir_all(&temp).unwrap();
    let base = root.join("Program Files (x86)");
    std::fs::create_dir(&base).unwrap();
    let dir = base.join("MsiDemo");
    fs::DRIVE.with(|drive| *drive.borrow_mut() = root.to_str().unwrap().into());
    let code = b"{3BDB6920-8A74-46C9-BDE8-AB876113ADB1}";
    let query = |op| worker_pipe(op, 38, Cursor::new(code), "");
    let cache = dir.join("wxe-3bdb6920-8a74-46c9-bde8-ab876113adb1.msi");
    if large {
        let partial = worker_pipe(8, size, Cursor::new(vec![0u8; 65536]), "");
        assert_eq!(partial, [0x52564737, 0x52564737, 1603]);
        assert!(!dir.exists());
        assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);
    }
    for _ in 0..2 {
        let reply = worker_pipe(
            if large { 10 } else { 1 },
            size,
            std::fs::File::open(path).unwrap(),
            "ADDLOCAL=ALL",
        );
        assert_eq!(reply.last(), Some(&0));
        assert_eq!(
            reply.len(),
            1 + if large {
                size.div_ceil(65536) as usize
            } else {
                0
            }
        );
        assert!(reply[..reply.len() - 1].iter().all(|n| *n == 0x52564737));
        assert_eq!(std::fs::metadata(&cache).unwrap().len(), size as u64);
        let location = query(3);
        assert_eq!(location.len(), 65);
        assert_eq!(location[0], 0);
        assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);
    }
    let record = dir.join(".wxe-msi");
    let mut proof = std::fs::read(&record).unwrap();
    proof[0] ^= 1;
    std::fs::write(&record, &proof).unwrap();
    assert_eq!(query(2), [1603]);
    assert!(dir.join("hello.txt").exists());
    proof[0] ^= 1;
    std::fs::write(&record, &proof).unwrap();
    assert_eq!(query(2), [0]);
    assert_eq!(query(3), [1605]);
    assert!(!dir.exists());
    assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);
    std::fs::remove_dir(temp).unwrap();
    std::fs::remove_dir(root.join("Windows")).unwrap();
    std::fs::remove_dir(base).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn memory_worker_round_trip() {
    run_wix_worker(&std::env::var("WXE_TEST_MSI").unwrap(), false);
}

#[test]
fn selected_destination_round_trip() {
    use std::io::Cursor;
    let path = std::env::var("WXE_TEST_MSI").unwrap();
    let size = std::fs::metadata(&path).unwrap().len() as u32;
    let root = std::env::temp_dir().join(format!("wxe-destination-{}", std::process::id()));
    let base = root.join("Program Files (x86)");
    std::fs::create_dir_all(&base).unwrap();
    fs::DRIVE.with(|drive| *drive.borrow_mut() = root.to_str().unwrap().into());
    let install = |line: &str| {
        worker_pipe(1, size, std::fs::File::open(&path).unwrap(), line)
    };
    let query = |op| {
        worker_pipe(op, 38, Cursor::new(b"{3BDB6920-8A74-46C9-BDE8-AB876113ADB1}"), "")
    };
    for bad in [r"C:\..\Demo", r"D:\Demo", "Demo", r"\\host\Demo", ""] {
        assert_eq!(install(&format!("INSTALLDIR=\"{bad}\"")), [1639], "{bad}");
    }
    assert_eq!(std::fs::read_dir(&base).unwrap().count(), 0);
    // Installers forward unrelated session properties with the destination.
    let line = r#"INSTALLDIR="C:\Program Files (x86)\My Games\Demo 2\" NOTE="any text; x=1" ALLUSERS=1"#;
    let target = base.join("My Games/Demo 2");
    for _ in 0..2 {
        assert_eq!(install(line), [0]);
        assert!(target.join("hello.txt").is_file() && target.join("second.txt").is_file());
        assert!(!base.join("MsiDemo").exists());
    }
    // A product has one destination. A repeat cannot silently move it.
    assert_eq!(install(r"INSTALLDIR=C:\Other"), [1638]);
    assert!(!root.join("Other").exists());
    assert_eq!(query(3)[0], 0);
    assert_eq!(query(2), [0]);
    assert_eq!(query(3), [1605]);
    assert!(!target.join("hello.txt").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "WXE_LARGE_DEMO requires a large wixl package"]
fn streamed_worker_round_trip() {
    run_wix_worker(&std::env::var("WXE_LARGE_DEMO").unwrap(), true);
}

#[test]
#[ignore = "WXE_STREAM_MSI must be the trial MSI requiring InstallShield actions"]
fn streamed_worker_denies_missing_binary_host() {
    let path = std::env::var("WXE_STREAM_MSI").unwrap();
    let file = std::fs::File::open(path).unwrap();
    let size = file.metadata().unwrap().len();
    assert_eq!(size, 439_024_128);
    let root = std::env::temp_dir().join(format!("wxe-worker-trial-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let temp = root.join("Windows/Temp");
    std::fs::create_dir_all(&temp).unwrap();
    let base = root.join("Program Files (x86)");
    std::fs::create_dir(&base).unwrap();
    fs::DRIVE.with(|drive| *drive.borrow_mut() = root.to_str().unwrap().into());
    let reply = worker_pipe(8, size as u32, file, "");
    assert_eq!(reply.len(), size.div_ceil(65536) as usize + 1);
    assert!(reply[..reply.len() - 1].iter().all(|n| *n == 0x52564737));
    assert_eq!(reply.last(), Some(&1620));
    std::fs::remove_dir(temp).unwrap();
    std::fs::remove_dir(root.join("Windows")).unwrap();
    std::fs::remove_dir(base).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
#[ignore = "WXE_LARGE_DEMO requires a large wixl package"]
fn streamed_worker_appsearch_metadata_only() {
    use std::io::{Read, Seek, SeekFrom};
    struct Ranges {
        file: std::fs::File,
        cursor: usize,
        remaining: usize,
    }
    impl Read for Ranges {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.remaining == 0 {
                let (at, length) = fs::OUTPUT.with(|pipe| {
                    let output = pipe.borrow();
                    let frame = &output[self.cursor..];
                    assert_eq!(frame.len(), 12);
                    let field = |i| u32::from_le_bytes(frame[i..i + 4].try_into().unwrap());
                    assert_eq!(field(0), 0x52564738);
                    (field(4), field(8))
                });
                self.cursor += 12;
                assert!((1..=65536).contains(&length));
                self.file.seek(SeekFrom::Start(at as u64))?;
                self.remaining = length as usize;
            }
            let n = self.remaining.min(buf.len());
            self.file.read_exact(&mut buf[..n])?;
            self.remaining -= n;
            Ok(n)
        }
    }
    let file = std::fs::File::open(std::env::var("WXE_LARGE_DEMO").unwrap()).unwrap();
    let size = file.metadata().unwrap().len() as u32;
    let props = "TEST\0Ä\0";
    let overrides: Vec<_> = props.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let input = std::io::Cursor::new(overrides.clone()).chain(Ranges {
        file,
        cursor: 0,
        remaining: 0,
    });
    let op = 9u32 | ((overrides.len() as u32 / 2) << 16);
    let mut header = op.to_le_bytes().to_vec();
    header.extend_from_slice(&size.to_le_bytes());
    fs::INPUT.with(|pipe| {
        *pipe.borrow_mut() = Some(Box::new(std::io::Cursor::new(header).chain(input)))
    });
    msi::worker::run();
    fs::INPUT.with(|pipe| *pipe.borrow_mut() = None);
    let reply = fs::OUTPUT.with(|pipe| std::mem::take(&mut *pipe.borrow_mut()));
    let mut result = vec![0u8; 4];
    result.extend_from_slice(&(overrides.len() as u32 / 2).to_le_bytes());
    result.extend_from_slice(&overrides);
    assert!(reply.ends_with(&result));
    let requests = &reply[..reply.len() - result.len()];
    let bytes: u32 = requests
        .chunks_exact(12)
        .map(|r| u32::from_le_bytes(r[8..].try_into().unwrap()))
        .sum();
    assert!(bytes > 0 && bytes < size / 10);
}

#[test]
#[ignore = "WXE_STREAM_MSI must be the trial MSI requiring InstallShield actions"]
fn streamed_worker_dispatches_trial_prefix_in_order() {
    trial_cancel(false);
    trial_cancel(true);
}

fn trial_cancel(generated: bool) {
    let path = std::env::var("WXE_STREAM_MSI").unwrap();
    let file = std::fs::File::open(path).unwrap();
    let size = file.metadata().unwrap().len();
    assert_eq!(size, 439_024_128);
    let root = std::env::temp_dir().join(format!("wxe-worker-action-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let temp = root.join("Windows/Temp");
    std::fs::create_dir_all(&temp).unwrap();
    let base = root.join("Program Files (x86)");
    std::fs::create_dir(&base).unwrap();
    fs::DRIVE.with(|drive| *drive.borrow_mut() = root.to_str().unwrap().into());
    // Supply synthetic callbacks instead of loading the package DLLs. Cancel
    // at the synchronous client and acknowledge its terminal cleanup.
    let props = "SETUPEXEDIR=C: ARPSYSTEMCOMPONENT=1 ARPNOMODIFY=1 ARPNOREMOVE=1 ISSETUPDRIVEN=1";
    let mut expected_calls = vec![
        "SystemFolder.21206420_6BA8_4CFB_A48C_C72A6BFE80C0",
        "ISMsiServerStartup",
        "ISStartup",
    ];
    if generated {
        expected_calls.extend([
            "ISSetupFilesExtract", "ISRollbackCleanup", "OnCheckSilentInstall",
            "AppSearch", "LaunchConditions", "ValidateProductID", "CostInitialize",
            "FileCost", "IsolateComponents", "CostFinalize", "SetARPINSTALLLOCATION",
            "OnGeneratingMSIScript", "OnGeneratedMSIScript",
        ]);
    }
    let mut results = vec![0u32; (expected_calls.len() - 1) * 2];
    results.extend([1602, 0, 0, 0]);
    expected_calls.push("ISCleanUpUserTerminate");
    let replies = results
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let reply = worker_exchange(10, size as u32, file, props, replies);
    let (pulls, mut calls) = reply.split_at(size.div_ceil(65536) as usize * 4);
    assert!(pulls
        .chunks_exact(4)
        .all(|n| n == 0x52564737u32.to_le_bytes()));
    for expected in expected_calls {
        assert_eq!(calls.get(..4), Some(0x52564735u32.to_le_bytes().as_slice()));
        let units = u32::from_le_bytes(calls[4..8].try_into().unwrap()) as usize;
        let values = u32::from_le_bytes(calls[8..12].try_into().unwrap()) as usize;
        assert_eq!(
            &calls[12..12 + 2 * units],
            expected
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>()
        );
        calls = &calls[12 + 2 * (units + values)..];
    }
    assert_eq!(calls, 1602u32.to_le_bytes());
    std::fs::remove_dir(temp).unwrap();
    std::fs::remove_dir(root.join("Windows")).unwrap();
    std::fs::remove_dir(base).unwrap();
    std::fs::remove_dir(root).unwrap();
}

/// Add an embedded DLL to the large WiX demo and schedule its checked,
/// immediate CancelInstall action as sequence number one. Emulate the
/// client's cancellation reply; host tests never load third-party DLLs.
#[test]
#[ignore = "WXE_LARGE_ACTION requires a large wixl package with CancelInstall"]
fn streamed_worker_forwards_binary_action_and_cancellation() {
    use std::io::{Cursor, Read};
    let file = std::fs::File::open(std::env::var("WXE_LARGE_ACTION").unwrap()).unwrap();
    let size = file.metadata().unwrap().len();
    assert!(size > 16 * 1024 * 1024);
    let root = std::env::temp_dir().join(format!("wxe-binary-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let temp = root.join("Windows/Temp");
    std::fs::create_dir_all(&temp).unwrap();
    let base = root.join("Program Files (x86)");
    std::fs::create_dir(&base).unwrap();
    fs::DRIVE.with(|drive| *drive.borrow_mut() = root.to_str().unwrap().into());
    let mut cancelled = 1602u32.to_le_bytes().to_vec();
    cancelled.extend_from_slice(&0u32.to_le_bytes());
    let data = file.chain(Cursor::new(cancelled));
    let reply = worker_bytes(10, size as u32, data, "");
    let (pulls, callback) = reply.split_at(size.div_ceil(65536) as usize * 4);
    assert!(pulls
        .chunks_exact(4)
        .all(|n| n == 0x52564737u32.to_le_bytes()));
    let name = "CancelInstall";
    let mut expected = 0x52564735u32.to_le_bytes().to_vec();
    expected.extend_from_slice(&(name.len() as u32).to_le_bytes());
    expected.extend_from_slice(&0u32.to_le_bytes());
    expected.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
    expected.extend_from_slice(&1602u32.to_le_bytes());
    assert_eq!(callback, expected);
    std::fs::remove_dir(temp).unwrap();
    std::fs::remove_dir(root.join("Windows")).unwrap();
    std::fs::remove_dir(base).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[path = "windows_msi_phases.rs"]
mod windows_msi_phases;

#[path = "windows_msi_media.rs"]
mod windows_msi_media;

#[path = "windows_msi_upgrade.rs"]
mod windows_msi_upgrade;
