// SPDX-License-Identifier: MIT
//! Host fixture for the Win64 driver path and image directory APIs.
use super::{field, memory, set, Text, INVALID, NOT_FOUND, NO_MEMORY, OK, UNSUPPORTED};
use std::ptr::{null, null_mut};
use std::sync::Arc;

#[path = "../../../drivers/nt/system/files.rs"]
mod files;

const BAD_HANDLE: u32 = 0xc000_0008;
const DENIED: u32 = 0xc000_0022;
const TOO_SMALL: u32 = 0xc000_0004;
const DRIVER: u64 = 0xabcd_0000_1234_5678;
const OTHER: u64 = 0xdcba_0000_1234_5678;
const IMAGE: &str = "/System/Drivers/nt/pack/Tést.sys";
const SAMPLE: &[u8] = b"\x00firmware\xff";

fn package_file(name: &str) -> Option<Vec<u8>> {
    match name {
        "sample.bin" => Some(SAMPLE.to_vec()),
        "Tést.sys" => Some(b"image".to_vec()),
        _ => None,
    }
}

// This fixture has no display driver. wddm_events.rs exercises the event table.
mod events {
    pub struct Event;
    impl Event {
        pub fn ptr(&self) -> *mut u8 { unreachable!() }
    }
    pub fn get(_: u64, _: u32) -> Result<Event, u32> { unreachable!() }
}

mod kernel {
    pub fn set_event(_: *mut u8) {
        panic!("no event requested");
    }
}

mod context {
    use super::files::Table;
    use std::cell::{Cell, RefCell};
    use std::sync::{Arc, Mutex, MutexGuard};

    #[derive(Default)]
    pub struct Files(Mutex<Table>);
    impl Files {
        pub fn lock(&self) -> MutexGuard<'_, Table> {
            self.0.lock().unwrap()
        }
    }

    #[derive(Default)]
    pub struct Domain {
        pub files: Files,
        pub apart: std::sync::atomic::AtomicBool,
    }
    impl Domain {
        pub fn dead(&self) -> bool {
            false
        }
    }

    thread_local! {
        pub static CURRENT: RefCell<Option<Arc<Domain>>> = const { RefCell::new(None) };
        pub static LEVEL: Cell<u8> = const { Cell::new(0) };
    }
    pub fn domain() -> Option<Arc<Domain>> {
        CURRENT.with_borrow(Clone::clone)
    }
    pub fn irql() -> u8 {
        LEVEL.get()
    }
}

fn enter(driver: u64, native: &str) -> Arc<context::Domain> {
    let domain = Arc::new(context::Domain::default());
    context::CURRENT.set(Some(domain.clone()));
    files::bind(&domain, driver, native);
    domain
}

fn folder(driver: u64) -> u64 {
    let mut handle = 0;
    assert_eq!(unsafe { files::driver_folder(driver, 0, 0, &mut handle) }, OK);
    assert_ne!(handle, 0);
    handle
}

fn open(root: u64, path: &str, disposition: Option<u32>) -> Result<u64, u32> {
    let mut units: Vec<_> = path.encode_utf16().collect();
    let bytes = (units.len() * 2) as u16;
    let text = Text {
        bytes,
        capacity: bytes,
        data: units.as_mut_ptr(),
    };
    // OBJECT_ATTRIBUTES with OBJ_KERNEL_HANDLE and OBJ_CASE_INSENSITIVE.
    let object = [48u64, root, text.ptr() as u64, 0x240, 0, 0];
    let attrs = object.as_ptr().cast();
    let mut status = [u64::MAX; 2];
    let mut handle = 0;
    let code = unsafe {
        if let Some(how) = disposition {
            files::create_file(&mut handle, 1, attrs, status.as_mut_ptr(), 0, 0, 1, how, 0, 0, 0)
        } else {
            files::open_file(&mut handle, 1, attrs, status.as_mut_ptr(), 1, 0)
        }
    };
    if code != OK {
        return Err(code);
    }
    assert_eq!(status, [0, 1]);
    assert_ne!(handle, 0);
    Ok(handle)
}

fn read(handle: u64) -> Result<Vec<u8>, u32> {
    let mut data = [0xaa; 32];
    let mut status = [u64::MAX; 2];
    let code = unsafe {
        files::read_file(
            handle,
            null_mut(),
            0,
            0,
            status.as_mut_ptr(),
            data.as_mut_ptr(),
            data.len() as u32,
            null(),
            0,
        )
    };
    if code != OK {
        return Err(code);
    }
    assert_eq!(status[0], 0);
    Ok(data[..status[1] as usize].to_vec())
}

#[test]
fn the_counted_image_path_matches_the_package_and_opens_its_binary() {
    enter(DRIVER, IMAGE);
    let mut text = Text::default();
    let out = std::ptr::from_mut(&mut text).cast();
    unsafe {
        assert_eq!(files::driver_path(DRIVER, out), OK);
        let path = r"\SystemRoot\System32\DriverStore\FileRepository\pack\Tést.sys";
        let expected = path.encode_utf16().chain([0]).collect::<Vec<_>>();
        assert_eq!(text.value(), expected);
        let image = open(0, path, None).unwrap();
        assert_eq!(read(image).unwrap(), b"image");
        assert_eq!(files::close(image), OK);
        memory::free(text.data.cast());
    }
}

#[test]
fn reject_invalid_parameters_and_unsupported_directory_types() {
    enter(DRIVER, IMAGE);
    let mut text = Text::default();
    let out = std::ptr::from_mut(&mut text).cast();
    unsafe {
        assert_ne!(files::driver_path(0, out), OK);
        assert_ne!(files::driver_path(OTHER, out), OK);
        assert_ne!(files::driver_path(DRIVER, null_mut()), OK);
        assert_eq!(files::driver_folder(0, 0, 0, &mut 0), INVALID);
        assert_ne!(files::driver_folder(OTHER, 0, 0, &mut 0), OK);
        assert_eq!(files::driver_folder(DRIVER, 0, 1, &mut 0), INVALID);
        assert_eq!(files::driver_folder(DRIVER, 0, 0, null_mut()), INVALID);
        assert_eq!(files::driver_folder(DRIVER, 3, 0, &mut 0), INVALID);
        for kind in [1, 2] {
            assert_eq!(files::driver_folder(DRIVER, kind, 0, &mut 0), UNSUPPORTED);
        }
        context::LEVEL.set(1);
        assert_ne!(files::driver_folder(DRIVER, 0, 0, &mut 0), OK);
        context::LEVEL.set(2);
        assert_ne!(files::driver_path(DRIVER, out), OK);
    }
}

#[test]
fn image_directory_is_a_read_only_root_for_both_open_calls() {
    enter(DRIVER, IMAGE);
    let root = folder(DRIVER);
    let mut standard = [0u8; 24];
    let mut status = [0; 2];
    unsafe {
        assert_eq!(
            files::query_file(root, status.as_mut_ptr(), standard.as_mut_ptr(), 24, 5),
            OK
        );
        assert_eq!(standard[0x15], 1);
    }
    assert!(read(root).is_err());
    for how in [None, Some(1)] {
        let handle = open(root, "sample.bin", how).unwrap();
        assert_eq!(read(handle).unwrap(), SAMPLE);
        assert!(open(handle, "sample.bin", how).is_err());
        assert_eq!(unsafe { files::close(handle) }, OK);
        for path in [
            r"..\sample.bin",
            "../sample.bin",
            r"\sample.bin",
            r"C:\sample.bin",
            r"sibling\sample.bin",
        ] {
            assert!(open(root, path, how).is_err(), "{path:?}");
        }
    }
    for how in [0, 2, 4, 5] {
        assert!(open(root, "sample.bin", Some(how)).is_err());
    }
    assert_eq!(unsafe { files::close(root) }, OK);
    let replacement = folder(DRIVER);
    assert!(open(root, "sample.bin", None).is_err());
    assert_eq!(unsafe { files::close(replacement) }, OK);
}

#[test]
fn handles_belong_to_one_live_domain() {
    let first = enter(DRIVER, IMAGE);
    let root = folder(DRIVER);
    let file = open(root, "sample.bin", None).unwrap();
    let second = enter(OTHER, "/System/Drivers/nt/another/gpu.sys");
    let other = folder(OTHER);
    assert!(open(root, "sample.bin", None).is_err());
    assert!(read(file).is_err());
    unsafe {
        files::close(root);
    }
    context::CURRENT.set(Some(first.clone()));
    assert!(open(other, "sample.bin", None).is_err());
    assert!(open(root, "sample.bin", None).is_ok());
    files::end(&first);
    assert!(open(root, "sample.bin", None).is_err());
    assert!(read(file).is_err());
    assert_ne!(unsafe { files::driver_folder(DRIVER, 0, 0, &mut 0) }, OK);
    context::CURRENT.set(Some(second));
    assert!(open(other, "sample.bin", None).is_ok());
}

#[test]
fn repository_paths_do_not_alias_other_folders() {
    enter(DRIVER, IMAGE);
    let absolute = r"\SystemRoot\System32\DriverStore\FileRepository";
    for relative in [
        r"sibling\sample.bin",
        r"pack\../sibling/sample.bin",
        r"pack\..\sample.bin",
    ] {
        let path = format!(r"{absolute}\{relative}");
        assert!(open(0, &path, None).is_err(), "{relative}");
    }
    let valid = format!(r"{absolute}\pack\sample.bin");
    assert_eq!(read(open(0, &valid, Some(1)).unwrap()).unwrap(), SAMPLE);
}

#[test]
fn folders_below_the_own_package_lead_to_its_flat_files() {
    enter(DRIVER, IMAGE);
    let base = r"\SystemRoot\System32\DriverStore\FileRepository";
    let file = open(0, &format!(r"{base}\PACK\x64\Tést.sys"), None).unwrap();
    assert_eq!(read(file).unwrap(), b"image");
    assert_eq!(open(0, &format!(r"{base}\pack2\Tést.sys"), None), Err(NOT_FOUND));
}

#[test]
fn a_file_tells_its_size_without_being_opened() {
    let domain = enter(DRIVER, IMAGE);
    let ask = |path: &str| {
        let mut units: Vec<_> = path.encode_utf16().collect();
        let bytes = (units.len() * 2) as u16;
        let text = Text { bytes, capacity: bytes, data: units.as_mut_ptr() };
        let object = [48u64, 0, text.ptr() as u64, 0x240, 0, 0];
        let mut out = [9u64; 8];
        (unsafe { files::file_facts(object.as_ptr().cast(), out.as_mut_ptr().cast()) }, out)
    };
    let name = r"\SystemRoot\System32\DriverStore\FileRepository\pack\sample.bin";
    assert_eq!(ask(name), (OK, [0, 0, 0, 0, 4096, SAMPLE.len() as u64, 0x80, 9]));
    for path in [r"\SystemRoot\none.bin", r"\SystemRoot\..\sample.bin", r"\SystemRoot\System32\DriverStore\FileRepository\other\sample.bin"] {
        assert_eq!(ask(path), (NOT_FOUND, [9; 8]));
    }
    drop(domain);
}

fn flush(handle: u64, expected: u32) {
    let mut status = [u64::MAX; 4];
    let code = unsafe { files::flush_file(handle, status.as_mut_ptr().add(1)) };
    assert_eq!(code, expected);
    assert_eq!(status, [u64::MAX, u64::from(expected), 0, u64::MAX]);
}

#[test]
fn flushing_read_only_package_handles_does_not_consume_data() {
    enter(DRIVER, IMAGE);
    let root = folder(DRIVER);
    flush(root, DENIED);
    for disposition in [None, Some(1)] {
        let handle = open(root, "sample.bin", disposition).unwrap();
        flush(handle, DENIED);
        assert_eq!(read(handle).unwrap(), SAMPLE);
        assert_eq!(unsafe { files::close(handle) }, OK);
        flush(handle, BAD_HANDLE);
    }
    assert_eq!(unsafe { files::close(root) }, OK);
}

#[test]
fn flush_requires_a_live_local_handle_and_a_passive_caller() {
    let first = enter(DRIVER, IMAGE);
    let handle = open(0, "sample.bin", None).unwrap();
    assert_eq!(unsafe { files::flush_file(handle, null_mut()) }, INVALID);
    let mut untouched = [u64::MAX; 2];
    context::LEVEL.set(1);
    assert_eq!(unsafe { files::flush_file(handle, untouched.as_mut_ptr()) }, 0xc000_0184);
    context::LEVEL.set(0);
    assert_eq!(untouched, [u64::MAX; 2]);
    flush(0, BAD_HANDLE);
    enter(OTHER, "/System/Drivers/nt/another/gpu.sys");
    flush(handle, BAD_HANDLE);
    context::CURRENT.set(Some(first.clone()));
    flush(handle, DENIED);
    files::end(&first);
    flush(handle, BAD_HANDLE);
    context::CURRENT.set(None);
    flush(handle, BAD_HANDLE);
}
