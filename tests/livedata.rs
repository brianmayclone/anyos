//! rustc --edition=2021 --test tests/livedata.rs -o /tmp/livedata-test && /tmp/livedata-test
//! Run the actual create path against a disk model. A second creator can
//! claim the destination at the very moment the first one tries to publish.
#![allow(dead_code, unused_attributes)]
extern crate self as anyos_std;
use std::{format, println, string::String, vec};
use std::cell::RefCell;

#[path = "../bin/livedata/src/main.rs"]
mod livedata;

#[macro_export]
macro_rules! entry {
    ($main:ident) => {
        pub fn run() -> Result<(), String> { create("/", "64M") }
    };
}

mod args {
    pub fn tokenize(_: &str) -> Vec<String> { unreachable!() }
}

mod process {
    pub const ARGS_MAX: usize = 0;
    pub fn args(_: &mut [u8]) -> &'static str { unreachable!() }
    pub fn exit(_: u32) -> ! { unreachable!() }
    pub fn getuid() -> u16 { 0 }
    pub fn getpid() -> u32 { 42 }
}

const TARGET: &str = "/anyos-live.img";
const DIR: &str = "/.livedata-42";
const PART: &str = "/.livedata-42/anyos-live.img";

#[derive(Default)]
struct Disk {
    competitor: bool,
    target: Option<&'static str>,
    part: Option<&'static str>,
    written: usize,
}

thread_local! { static DISK: RefCell<Disk> = RefCell::default(); }

mod fs {
    use super::*;
    pub use std::io::Write;

    pub struct Space { pub free_bytes: u64 }
    pub struct Entry { pub name: String }
    pub struct File;
    impl File {
        pub fn create(path: &str) -> std::io::Result<Self> {
            assert_eq!(path, PART);
            DISK.with_borrow_mut(|d| d.part = Some("new"));
            Ok(Self)
        }
        pub fn fd(&self) -> u32 { 4 }
        pub fn finish(self) -> std::io::Result<()> { Ok(()) }
    }
    impl Write for File {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            DISK.with_borrow_mut(|d| d.written += data.len());
            Ok(data.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }

    pub fn list_mounts(buf: &mut [u8]) -> u32 {
        let mounts = b"/\texfat\n";
        buf[..mounts.len()].copy_from_slice(mounts);
        mounts.len() as u32
    }
    pub fn statfs(_: &str) -> Option<Space> { Some(Space { free_bytes: 1 << 30 }) }
    pub fn lstat(path: &str, _: &mut [u32; 7]) -> u32 {
        assert_eq!(path, TARGET);
        DISK.with_borrow(|d| if d.target.is_some() { 0 } else { u32::MAX })
    }
    pub fn mkdir(path: &str) -> u32 { assert_eq!(path, DIR); 0 }
    pub fn chmod_unix(_: &str, _: u16) -> u32 { 0 }
    pub fn read_dir(_: &str) -> Result<impl Iterator<Item = Entry>, ()> {
        Ok(DISK.with_borrow(|d| d.part.map(|_| Entry { name: "anyos-live.img".into() }).into_iter()))
    }
    pub fn fsync(_: i32) -> bool { true }
    pub fn sync() {}
    fn publish(from: &str, to: &str, replace: bool) -> Result<(), i32> {
        assert_eq!((from, to), (PART, TARGET));
        DISK.with_borrow_mut(|d| {
            assert_eq!(d.written, 64 << 20);
            if d.competitor { d.target = Some("foreign"); }
            if !replace && d.target.is_some() { return Err(17); }
            d.target = d.part.take();
            Ok(())
        })
    }
    pub fn rename(from: &str, to: &str) -> u32 {
        publish(from, to, true).map_or(u32::MAX, |_| 0)
    }
    pub fn rename_new(from: &str, to: &str) -> Result<(), i32> {
        publish(from, to, false)
    }
    pub fn unlink(path: &str) -> u32 {
        match path {
            PART => DISK.with_borrow_mut(|d| d.part = None),
            DIR => {}
            _ => panic!("unexpected removal {path}"),
        }
        0
    }
}

#[test]
fn free_name_gets_the_finished_image() {
    livedata::run().unwrap();
    DISK.with_borrow(|d| assert_eq!((d.target, d.part), (Some("new"), None)));
}

#[test]
fn a_concurrent_creator_keeps_its_file() {
    DISK.with_borrow_mut(|d| d.competitor = true);
    let result = livedata::run();
    DISK.with_borrow(|d| assert_eq!((d.target, d.part), (Some("foreign"), None)));
    assert!(result.is_err());
}

#[test]
fn occupied_staging_directory_keeps_its_file() {
    DISK.with_borrow_mut(|d| d.part = Some("foreign"));
    assert!(livedata::run().is_err());
    DISK.with_borrow(|d| assert_eq!((d.target, d.part, d.written), (None, Some("foreign"), 0)));
}

#[test]
fn existing_image_is_rejected_before_writing() {
    DISK.with_borrow_mut(|d| d.target = Some("foreign"));
    assert!(livedata::run().is_err());
    DISK.with_borrow(|d| assert_eq!((d.target, d.part, d.written), (Some("foreign"), None, 0)));
}
