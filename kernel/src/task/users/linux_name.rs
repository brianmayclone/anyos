// SPDX-License-Identifier: MIT
//! The name of an account in Linux programs: `USER`, the user and the group.
use alloc::{format, string::String};

/// `lxe-UID` if Linux programs could not use the name, or if Debian or a
/// program from its archives has a user or a group with that name.
pub(crate) fn of(rootfs: &str, uid: u16) -> String {
    if uid == 0 {
        return "root".into();
    }
    if uid == super::linux_admin::UID {
        return "lxe-0".into();
    }
    let mut name = [0; 32];
    let length = super::get_username(uid, &mut name);
    let own = core::str::from_utf8(&name[..length]).ok().filter(|name| usable(name));
    let free = |name: &&str| ["passwd", "group"].iter().all(|file| {
        crate::fs::vfs::read_file_to_vec(&format!("{rootfs}/etc/{file}")).is_ok_and(|text| !lists(&text, name))
    });
    own.filter(free).map_or_else(|| format!("lxe-{uid}"), String::from)
}

fn usable(name: &str) -> bool {
    let letter = |c: u8| c.is_ascii_alphabetic() || c == b'_';
    // Another account could have the number in such a name.
    name.bytes().next().is_some_and(letter) && !name.starts_with("lxe-")
        && name.bytes().all(|c| letter(c) || c.is_ascii_digit() || c == b'-' || c == b'.')
}

fn lists(text: &[u8], name: &str) -> bool {
    text.split(|&c| c == b'\n').any(|line| line.split(|&c| c == b':').next() == Some(name.as_bytes()))
}

pub(crate) fn check() -> bool {
    let list = b"root:x:0:0:root:/root:/bin/sh\ngames:x:5:60::/:/x\nlast:x:7:7::/:/x";
    ["brian", "Brian", "_a", "a-b.c1"].iter().all(|name| usable(name))
        && ["", "1a", "-a", "a b", "a:b", "a/b", "m\u{fc}ller", "a\n", "lxe-1001"].iter().all(|name| !usable(name))
        && ["root", "games", "last"].iter().all(|name| lists(list, name))
        && ["gam", "gamess", "x", "5", "/x"].iter().all(|name| !lists(list, name))
        && of("/nowhere", 0) == "root" && of("/nowhere", super::linux_admin::UID) == "lxe-0"
        && of("/nowhere", 1001) == "lxe-1001"
}
