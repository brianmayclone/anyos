//! Native approval and VFS checks in a disposable guest. No credentials
//! travel through this program. The test drives the compositor separately.
#![no_std]
#![no_main]

use core::sync::atomic::{AtomicU32, Ordering};

use anyos_std::{
    authorization::{Action::*, Prompt},
    fs, println, process,
};
anyos_std::entry!(main);

const FILE: &str = "/System/var/lxe/rootfs/usr/approval-test";
const OTHER: &str = "/System/var/wxe/db/approval-test";
const WRITE: u32 = fs::O_CREATE | fs::O_WRITE;
const ERROR: u32 = u32::MAX;

fn main() {
    let uid = process::getuid();
    if process::args(&mut [0; 64]) == "child" {
        process::exit(if LinuxSetup.allowed() { 1 } else { 42 });
    }
    if uid == 0 {
        assert!(LinuxRuntime.allowed() && WindowsRuntime.allowed());
        let _right = LinuxRuntime.request().unwrap();
        println!("APPROVAL_EXISTING_OK");
        return;
    }
    assert!(Prompt::pending().is_none());
    assert!(!LinuxRuntime.allowed() && !WindowsRuntime.allowed());
    assert_eq!(fs::open(FILE, WRITE), ERROR);
    assert_eq!(fs::mkdir("/system/VAR/lxe/rootfs/usr/test"), ERROR);
    assert_eq!(
        fs::open("/system/var/lxe/rootfs/tmp/../usr/approval-test", WRITE),
        ERROR
    );
    assert_eq!(
        fs::symlink("/System/var/lxe/rootfs/usr", "/tmp/approval-alias"),
        0
    );
    assert_eq!(fs::open("/tmp/approval-alias/approval-test", WRITE), ERROR);
    assert_eq!(fs::unlink("/tmp/approval-alias"), 0);
    let temp = "/tmp/approval-data";
    let fd = fs::open(temp, WRITE);
    assert_ne!(fd, ERROR);
    fs::close(fd);
    assert_eq!(fs::rename(temp, FILE), ERROR);
    assert_eq!(fs::unlink(temp), 0);
    system_folders(temp);
    // An approved installation takes packages from there.
    for dir in ["/System/var/lxe/cache/approval-test", "/System/var/lxe/staging", "/System/var/lxe/staging/1"] {
        assert_eq!(fs::open(dir, WRITE), ERROR, "{}", dir);
        assert_eq!(fs::mkdir(dir), ERROR, "{}", dir);
        assert_eq!(fs::symlink("/tmp", dir), ERROR, "{}", dir);
    }
    println!("APPROVAL_DENY_READY");
    assert!(LinuxRuntime.request().is_err());
    assert_eq!(fs::open(FILE, WRITE), ERROR);
    println!("APPROVAL_GRANT_READY");
    let approval = LinuxRuntime.request().unwrap();
    assert_eq!(process::getuid(), uid);
    assert!(LinuxRuntime.allowed() && !WindowsRuntime.allowed());
    assert_eq!(fs::open(OTHER, WRITE), ERROR);
    // This program is not one of the LXE tools that publish applications.
    assert_eq!(fs::mkdir("/Applications/approval-test.app"), ERROR);
    let fd = fs::open(FILE, WRITE);
    assert_ne!(fd, ERROR);
    assert_eq!(fs::write(fd, b"abc"), 3);
    drop(approval);
    assert!(!LinuxRuntime.allowed());
    assert_eq!(fs::write(fd, b"def"), ERROR);
    assert_ne!(fs::ftruncate(fd, 0), 0);
    fs::close(fd);
    assert_eq!(fs::truncate(FILE), ERROR);
    assert_eq!(fs::chmod(FILE, 0x111), ERROR);
    assert_eq!(fs::rename(FILE, temp), ERROR);
    assert_eq!(fs::unlink(FILE), ERROR);
    assert_eq!(fs::read_to_vec(FILE).unwrap(), b"abc");
    println!("APPROVAL_SCOPED_OK");
    setup_and_program();
    println!("APPROVAL_SETUP_OK");
    one_place();
    println!("APPROVAL_PLACE_OK");
}

/// The answer about one application changes no other one.
fn one_place() {
    const APP: &str = "/Applications/approval-test.app";
    assert!(Applications.ask("/Applications/Terminal.app").is_err());
    assert!(Applications.ask("/System/bin/").is_err());
    println!("APPROVAL_PLACE_READY");
    let approval = Applications.ask(APP).unwrap();
    drop(Applications.ask(APP).unwrap());
    assert!(Applications.ask("/Applications/approval-other.app").is_err());
    assert!(Applications.ask("/Applications/").is_err());
    assert_eq!(fs::mkdir("/Applications/approval-other.app"), ERROR);
    assert_eq!(fs::mkdir("/Library/approval-other"), ERROR);
    assert_eq!(fs::mkdir(APP), 0);
    let file = "/applications/Approval-test.app/a";
    let fd = fs::open(file, WRITE);
    assert_ne!(fd, ERROR);
    assert_eq!(fs::write(fd, b"abc"), 3);
    assert_eq!(fs::rename(file, "/Applications/approval-other"), ERROR);
    fs::close(fd);
    assert_eq!(fs::unlink(file), 0);
    assert_eq!(fs::unlink(APP), 0);
    drop(approval);
    assert_eq!(fs::mkdir(APP), ERROR);
}

/// One answer for LXE and a program. It counts for this thread alone and is
/// no answer to any other question.
fn setup_and_program() {
    println!("APPROVAL_SETUP_READY");
    let approval = LinuxSetup.request().unwrap();
    assert!(LinuxSetup.allowed());
    assert!(!LinuxRuntime.allowed() && !LinuxPackages.allowed() && !WindowsRuntime.allowed());
    let fd = fs::open(FILE, WRITE);
    assert_ne!(fd, ERROR);
    fs::close(fd);
    let child = process::spawn("/System/bin/authtest", "authtest child");
    assert_eq!(process::waitpid(child), 42);
    process::Thread::spawn(other_thread, "other").unwrap().join();
    assert_eq!(OTHER_THREAD.load(Ordering::Acquire), 1);
    drop(approval);
    assert!(!LinuxSetup.allowed());
    assert_eq!(fs::open(FILE, WRITE), ERROR);
}

/// 1: refused, 2: allowed.
static OTHER_THREAD: AtomicU32 = AtomicU32::new(0);

fn other_thread() {
    let open = fs::open(FILE, WRITE) != ERROR;
    OTHER_THREAD.store(if open || LinuxSetup.allowed() { 2 } else { 1 }, Ordering::Release);
}

/// Everybody starts what is in `/Applications`, and `/` holds the system.
fn system_folders(temp: &str) {
    for dir in ["/approval-test", "/Applications/approval-test.app", "/applications/approval-test", "/Libraries/approval-test"] {
        assert_eq!(fs::open(dir, WRITE), ERROR, "{}", dir);
        assert_eq!(fs::mkdir(dir), ERROR, "{}", dir);
        assert_eq!(fs::symlink("/tmp", dir), ERROR, "{}", dir);
    }
    for path in ["/Applications/Calculator.app", "/Applications", "/tmp", "/Users", "/media"] {
        assert_eq!(fs::rename(path, "/tmp/approval-moved"), ERROR, "{}", path);
        assert_eq!(fs::chmod(path, 0xFFF), ERROR, "{}", path);
    }
    assert_eq!(fs::unlink("/Applications/Calculator.app/Info.conf"), ERROR);
    assert_eq!(fs::open("/Applications/Calculator.app/Info.conf", fs::O_WRITE), ERROR);
    // What belongs to users stays open.
    for dir in ["/tmp/approval-test", "/Users/Shared/approval-test"] {
        assert_eq!(fs::mkdir(dir), 0, "{}", dir);
        let file = anyos_std::format!("{}/a", dir);
        assert!(fs::write_bytes(&file, b"abc").is_ok());
        assert_eq!(fs::rename(&file, temp), 0);
        assert_eq!(fs::unlink(temp), 0);
        assert_eq!(fs::unlink(dir), 0);
    }
}
