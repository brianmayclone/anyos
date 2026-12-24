//! `open_readable`: links count as the file they lead to, and the rights of
//! that file hold for every kind of mode.
use super::*;
use super::extent_test::{on_test_volume, MOUNT};
use crate::kunit::TestContext;
use crate::task::scheduler;
use alloc::format;

const OWNER: u16 = 41;
const CALLER: u16 = 42;

fn make(name: &str, owner: u16, mode: u16) -> Result<String, FsError> {
    let path = format!("{MOUNT}/{name}");
    let fd = open(&path, FileFlags { write: true, create: true, ..FileFlags::READ_ONLY })?;
    write_back(fd, name.as_bytes())?;
    close(fd)?;
    set_owner(&path, owner, owner)?;
    set_mode(&path, mode)?;
    create_symlink(&format!("{MOUNT}/{name}.link"), name)?;
    Ok(path)
}

fn first_bytes(path: &str) -> Result<[u8; 4], FsError> {
    let fd = open_readable(path)?;
    let mut data = [0; 4];
    let result = read_at(fd, 0, &mut data);
    close(fd)?;
    result.map(|_| data)
}

fn run() -> Result<[bool; 7], FsError> {
    // Native modes hold four bits each for the owner, the group and others.
    let (shared, secret) = (make("open", OWNER, 0xF11)?, make("lock", OWNER, 0xF00)?);
    let one = format!("{MOUNT}/one");
    create_symlink(&one, "two")?;
    create_symlink(&format!("{MOUNT}/two"), "one")?;
    create_symlink(&format!("{MOUNT}/none.link"), "none")?;

    let tid = scheduler::current_tid();
    scheduler::set_thread_identity(tid, CALLER, CALLER);
    let [a, b, c, d, e, f] = [
        matches!(first_bytes(&shared), Ok(data) if data == *b"open"),
        matches!(first_bytes(&format!("{shared}.link")), Ok(data) if data == *b"open"),
        matches!(first_bytes(&secret), Err(FsError::PermissionDenied)),
        matches!(first_bytes(&format!("{secret}.link")), Err(FsError::PermissionDenied)),
        matches!(first_bytes(&format!("{MOUNT}/none.link")), Err(FsError::NotFound)),
        !matches!(first_bytes(&one), Ok(_) | Err(FsError::NotFound)),
    ];
    scheduler::set_thread_identity(tid, OWNER, OWNER);
    let own = matches!(first_bytes(&format!("{secret}.link")), Ok(data) if data == *b"lock");
    scheduler::set_thread_identity(tid, 0, 0);
    Ok([a, b, c, d, e, f, own])
}

pub(crate) fn test(ctx: &mut TestContext) {
    let names = [
        "a file that others may read",
        "a link to it",
        "a file of its owner only",
        "a link does not open it either",
        "a link to nothing",
        "a circle of links ends",
        "the owner reads through a link",
    ];
    match on_test_volume(run) {
        Some(Ok(checks)) => for (ok, name) in checks.into_iter().zip(names) { ctx.expect_true(ok, name); },
        Some(Err(e)) => ctx.expect_true(false, match e {
            FsError::PermissionDenied => "files for the test: permission denied",
            FsError::NotFound => "files for the test: not found",
            FsError::AlreadyExists => "files for the test: already exists",
            FsError::NotSupported => "files for the test: not supported",
            _ => "files for the test",
        }),
        None => ctx.expect_true(false, "the test volume is mounted"),
    }
}
