//! Build via rustc --edition 2021 --test tests/compat/windows_msi_engine.rs.
//! Set WXE_TEST_MSI to the package generated from windows_msi_payload.wxs.
extern crate alloc;
extern crate self as anyos_std;
#[path = "../../libs/stdlib/src/crypto.rs"]
pub mod crypto;
#[path = "../../libs/stdlib/src/host/fs.rs"]
mod host;
mod fs {
    pub use super::host::{close, lstat, mkdir, open, read, O_CREATE, O_WRITE};
    pub use std::fs::read_dir;

    thread_local! {
        pub static FAIL_WRITES: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
        pub static FAIL_UNLINK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    pub fn write(fd: u32, bytes: &[u8]) -> u32 {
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
#[path = "../../libs/libwxecore/src/automation_abi.rs"]
mod automation_abi;

// Host fixture for the generated WXE DLL. The production resolver verifies
// the architecture and file format of the replacement as well.
mod rootfs {
    pub fn redistributable_fallback(path: &str, data: &[u8]) -> Option<Vec<u8>> {
        (path == "Windows/System32/runtime.dll" && data == b"native")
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
