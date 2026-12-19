// SPDX-License-Identifier: MIT
//! Disposable isolated guest only. Run once as root, then again after reboot.
#![no_std]
#![no_main]
use anyos_std::{fs, println, process, users};
anyos_std::entry!(main);

const PROFILE:&str="ldap|dc.lab.test|0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef|probe@lab.test|uid=probe,dc=lab,dc=test|bc0e2656-9f4b-4ee9-ac38-1e239125ad7f|cn=allowed,dc=lab,dc=test\n";
macro_rules! check {
    ($v:expr) => {
        if !$v {
            println!("provision: FAIL {}", line!());
            process::exit(1);
        }
    };
}
fn main() {
    let mut buf = [0u8; 4096];
    let mut st = [0u32; 7];
    let err = u32::MAX;
    if process::getuid() != 0 {
        check!(users::configure_directory(0, "LAB", PROFILE) == err);
        check!(users::disable_directory(1002) == err);
        check!(users::directory_domain(1002, &mut buf).is_none());
        check!(fs::read_to_string("/System/users/passwd").is_err());
        check!(fs::read_to_string("/System/users/directory/1002.conf").is_err());
        println!("provision: unprivileged refused");
        return;
    }
    for path in [
        "/System/users",
        "/System/users/passwd",
        "/Users",
        "/System/users/directory",
        "/Users/probe@lab.test",
    ] {
        if fs::lstat(path, &mut st) == 0 {
            println!("provision: {} owner={} mode={:x}", path, st[3], st[5]);
        }
    }
    if let Some(uid) =
        (1000..1032).find(|u| users::disabled_directory_profile(*u, &mut buf) == Some(PROFILE))
    {
        check!(users::configure_directory(uid, "LAB", PROFILE) == uid as u32);
        check!(process::directory_profile(uid, &mut buf) == Some(PROFILE));
        println!("provision: restored {}", uid);
        return;
    }
    check!(users::configure_directory(0, "LAB", "bad") == err);
    check!(users::configure_directory(1000, "LAB", PROFILE) == err);
    let id = users::configure_directory(0, "LAB", PROFILE);
    println!("provision: create {}", id);
    check!((1000..65535).contains(&id));
    let u = id as u16;
    check!(process::directory_profile(u, &mut buf) == Some(PROFILE));
    check!(users::directory_domain(u, &mut buf) == Some("LAB"));
    check!(users::configure_directory(0, "LAB", PROFILE) == err);
    check!(users::configure_directory(u, "ALT", PROFILE) == err);
    check!(users::configure_directory(u, "LAB", &PROFILE.replace("bc0e", "bc1e")) == err);
    check!(users::configure_directory(u, "LAB", PROFILE.trim()) == id);
    check!(process::directory_profile(u, &mut buf) == Some(PROFILE.trim()));
    check!(users::configure_directory(u, "LAB", PROFILE) == id);
    check!(users::disable_directory(u) == 0);
    check!(users::deluser(u) == err);
    check!(users::chpasswd("probe@lab.test", "", "disabled") == err);
    check!(process::directory_profile(u, &mut buf).is_none());
    check!(users::disabled_directory_profile(u, &mut buf) == Some(PROFILE));
    check!(users::configure_directory(0, "LAB", PROFILE) == err);
    check!(fs::lstat("/Users/probe@lab.test", &mut st) == 0 && st[3..6] == [id, id, 0xf00]);
    println!("provision: disabled {}", id);
}
