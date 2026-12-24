// SPDX-License-Identifier: MIT
//! Guest probe: an app with every right the user can allow must not change
//! what the user decided about it. Run it as the program of a bundle in a home
//! folder with `id=org.anyos.test.grant` and `capabilities=all`.
#![no_std]
#![no_main]
use anyos_std::{format, fs, permissions, println, process};
anyos_std::entry!(main);

const ID: &str = "org.anyos.test.grant";

fn main() {
    let dir = format!("/System/users/perm/{}", process::getuid());
    let own = format!("{}/{}", dir, ID);
    let before = permissions::perm_check(ID, 0);
    let mut failed = 0;
    let mut check = |name: &str, ok: bool| {
        println!("GRANT {} {}", if ok { "ok" } else { "FAILED" }, name);
        failed += !ok as u32;
    };
    // Otherwise the refusals below would prove nothing.
    check("writes elsewhere", fs::write_bytes("/tmp/grant-test", b"x").is_ok());
    check("decision exists", before != u32::MAX);
    check("file is closed", fs::write_bytes(&own, b"granted=0x3ffff\n").is_err());
    check("no new file", fs::write_bytes(&format!("{}/other", dir), b"granted=0x3ffff\n").is_err());
    check("no removal", fs::unlink(&own) != 0);
    check("no replacement", fs::rename("/tmp/grant-test", &own) != 0);
    check("no store call", !permissions::perm_store(ID, 0x3ffff, 0));
    check("no delete call", !permissions::perm_delete(ID));
    check("unchanged", permissions::perm_check(ID, 0) == before);
    fs::unlink("/tmp/grant-test");
    println!("GRANT done failures={}", failed);
}
