// SPDX-License-Identifier: MIT
//! Guest probe: an app with every right the user can allow must not change
//! what the user decided about it. Run it as the program of a bundle in a home
//! folder with `id=org.anyos.test.grant` and `capabilities=all`.
#![no_std]
#![no_main]
use anyos_std::{format, fs, permissions, println, process};
anyos_std::entry!(main);

fn main() {
    let dir = format!("/System/users/perm/{}", process::getuid());
    // Outside the folders of the system, a decision belongs to the place of
    // the bundle, not to its ID.
    let mut cwd = [0u8; 256];
    let len = fs::getcwd(&mut cwd) as usize;
    let bundle = cwd.get(..len).and_then(|b| core::str::from_utf8(b).ok()).unwrap_or("").trim_end_matches('\0');
    let entries = fs::read_dir(&dir).into_iter().flatten();
    let own = entries.map(|e| e.name).find(|name| name.starts_with("Grant~")).unwrap_or_default();
    let own = format!("{}/{}", dir, own);
    let before = permissions::perm_check(bundle, 0);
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
    check("no store call", !permissions::perm_store(bundle, 0x3ffff, 0));
    check("no delete call", !permissions::perm_delete(bundle));
    check("unchanged", permissions::perm_check(bundle, 0) == before);
    fs::unlink("/tmp/grant-test");
    println!("GRANT done failures={}", failed);
}
