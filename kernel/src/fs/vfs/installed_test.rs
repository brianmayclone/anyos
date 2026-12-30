//! What waits for the start of the system is only moved if nobody else can have
//! written it, and never through a link.
use super::extent_test::{on_test_volume, MOUNT};
use super::*;
use crate::kunit::TestContext;
use crate::task::users::windows_setup::UID;
use alloc::format;

const USER: u16 = 1000;
const NEW: FileFlags = FileFlags { write: true, truncate: true, create: true, ..FileFlags::READ_ONLY };

fn at(name: &str) -> String {
    format!("{MOUNT}/{name}")
}

fn put(name: &str, owner: u16, mode: u16) -> Result<(), FsError> {
    let fd = open_posix(&at(name), NEW, None)?;
    write_back(fd, name.as_bytes())?;
    close(fd)?;
    set_owner(&at(name), owner, owner)?;
    set_mode(&at(name), mode)
}

/// The content is the first name of a file.
fn has(name: &str, first: &str) -> bool {
    read_file_to_vec(&at(name)).is_ok_and(|found| found == first.as_bytes())
}

fn wait(name: &str, to: &str, replace: bool) -> Result<(), FsError> {
    installed::rename(&at(name), &at(to), replace)
}

fn stays(name: &str, to: &str) -> bool {
    wait(name, to, false).is_err() && lstat(&at(name)).is_ok() && lstat(&at(to)).is_err()
}

fn cases() -> Result<[(&'static str, bool); 10], FsError> {
    for folder in ["temp", "program", "real"] {
        mkdir(&at(folder))?;
    }
    put("temp/good", UID, 0xF11)?;
    put("temp/root", 0, 0xF00)?;
    put("temp/foreign", USER, 0xF11)?;
    put("temp/open", UID, 0xFFF)?;
    put("temp/group", UID, posix_mode(0o664))?;
    put("temp/second", UID, 0xF11)?;
    links::create(&at("temp/second"), &at("temp/name"))?;
    put("real/file", UID, 0xF11)?;
    create_symlink(&at("temp/way"), "../real")?;
    create_symlink(&at("temp/link"), "good")?;
    put("program/kept", UID, 0xF11)?;
    put("program/spelling", UID, 0xF11)?;
    let open = open_posix(&at("program/spelling"), FileFlags { write: true, ..FileFlags::READ_ONLY }, None)?;
    let respelled = wait("program/spelling", "program/SPELLING", true).is_ok()
        && write_back(open, b"program/changed!").is_ok() && has("program/spelling", "program/changed!");
    close(open)?;
    Ok([
        ("an open file with another spelling", respelled),
        ("a file that others can change", stays("temp/open", "program/a")),
        ("a file that a group can change", stays("temp/group", "program/a")),
        ("a file of a user", stays("temp/foreign", "program/a")),
        ("a file with a second name", stays("temp/name", "program/a")),
        ("a file behind a link", stays("temp/way/file", "program/a")),
        ("a target behind a link", stays("temp/good", "temp/way/a") && lstat(&at("real/a")).is_err()),
        ("a link", stays("temp/link", "program/a")),
        ("a taken name", wait("temp/good", "program/kept", false).is_err() && has("program/kept", "program/kept")),
        ("files of an installation and of root", wait("temp/good", "program/kept", true).is_ok()
            && has("program/kept", "temp/good") && lstat(&at("temp/good")).is_err()
            && wait("temp/root", "program/new", false).is_ok() && has("program/new", "temp/root")),
    ])
}

fn posix_mode(bits: u16) -> u16 {
    crate::fs::permissions::posix::encode(bits, false)
}

pub(crate) fn test(ctx: &mut TestContext) {
    match on_test_volume(cases) {
        Some(Ok(cases)) => cases.into_iter().for_each(|(name, right)| ctx.expect_true(right, name)),
        Some(Err(_)) => ctx.expect_true(false, "files for the test"),
        None => ctx.expect_true(false, "volume for the test"),
    }
}
