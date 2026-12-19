// SPDX-License-Identifier: MIT
//! Disposable isolated guest only. Run twice, rebooting between the runs.
#![no_std]
#![no_main]
use anyos_std::{println, process, users};
anyos_std::entry!(main);

const PIN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const ALLOW: &str = "|allow=010100000000000100000000";
const DENY: &str = "|deny=010100000000000504000000";
macro_rules! check {
    ($v:expr) => {
        if !$v {
            println!("sync: FAIL {}", line!());
            process::exit(1);
        }
    };
}
fn apply(rights: &str) -> u32 {
    users::sync_directory_rights("lab.test", "LAB", "dc.lab.test", PIN, rights)
}
fn main() {
    let err = u32::MAX;
    if process::getuid() != 0 {
        check!(apply(ALLOW) == err);
        println!("sync: unprivileged refused");
        return;
    }
    let mut buf = [0; 4096];
    let profile = |n| {
        alloc::format!("ad|dc.lab.test|{PIN}|u{n}@lab.test|CN=User{n},DC=lab,DC=test|00112233445566778899aabbccddee0{n}|CN=Group,DC=lab,DC=test|logonHours")
    };
    if process::directory_profile(1002, &mut buf).is_some() {
        for n in 0..2 {
            check!(
                process::directory_profile(1002 + n, &mut buf)
                    == Some(alloc::format!("{}{ALLOW}{DENY}", profile(n)).as_str())
            );
        }
        check!(apply("|allow=") == 2);
        check!(apply("|allow=") == 0);
        check!(process::directory_profile(1002, &mut buf)
            .unwrap()
            .ends_with("|logonHours|deny=010100000000000504000000|allow="));
        println!("sync: restored and rotated");
        return;
    }
    for n in 0..3 {
        check!(users::configure_directory(0, "LAB", &profile(n)) == 1002 + n as u32);
    }
    check!(users::disable_directory(1004) == 0);
    check!(users::sync_directory_rights("example.test", "LAB", "dc.lab.test", PIN, ALLOW) == 0);
    check!(
        users::sync_directory_rights("lab.test", "LAB", "dc.lab.test", &"a".repeat(64), ALLOW) == 0
    );
    check!(apply("") == err);
    check!(apply("|allow=bad") == err);
    check!(apply("|logonHours") == err);
    // Force failure while staging the second profile. The first is staged
    // but its previous digest must still select its original file.
    let collision = "/System/users/directory/1003.policy.conf";
    check!(anyos_std::fs::mkdir(collision) == 0);
    check!(apply(ALLOW) == err);
    for n in 0..2 {
        check!(process::directory_profile(1002 + n, &mut buf) == Some(profile(n).as_str()));
    }
    check!(anyos_std::fs::unlink(collision) == 0);
    check!(apply(ALLOW) == 2);
    check!(apply(ALLOW) == 0);
    check!(apply(DENY) == 2);
    check!(apply("|allow=bad") == err);
    for n in 0..2 {
        check!(
            process::directory_profile(1002 + n, &mut buf)
                == Some(alloc::format!("{}{ALLOW}{DENY}", profile(n)).as_str())
        );
    }
    check!(users::disabled_directory_profile(1004, &mut buf) == Some(profile(2).as_str()));
    println!("sync: staged two, skipped disabled");
}
