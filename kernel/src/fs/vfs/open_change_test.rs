//! A file that is open for writing can be cut and dated by everybody who has
//! it, also without any right to its name. Another file under that name can not.
use super::*;
use super::extent_test::on_test_root;
use crate::kunit::TestContext;
use crate::task::{restriction::Restriction, scheduler};

const CREATE: FileFlags = FileFlags { write: true, create: true, truncate: true, ..FileFlags::READ_ONLY };
const WRITE: FileFlags = FileFlags { write: true, ..FileFlags::READ_ONLY };
const TIME: TimeUpdate = TimeUpdate { atime: None, mtime: Some((1_600_000_000, 0)) };

fn put(path: &str, text: &[u8]) -> Result<(), FsError> {
    let fd = open_posix(path, CREATE, None)?;
    write_back(fd, text)?;
    close(fd)
}

fn has(path: &str, text: &[u8]) -> bool {
    read_file_to_vec(path).is_ok_and(|found| found == text)
}

fn dated(path: &str) -> bool {
    stat(path).is_ok_and(|st| st.times.mtime == 1_600_000_000)
}

fn run() -> Result<[bool; 6], FsError> {
    let tid = scheduler::current_tid();
    mkdir("/closed")?;
    put("/closed/a", b"0123456789")?;
    put("/closed/b", b"0123456789")?;
    set_mode("/closed/a", 0xF00)?;
    set_mode("/closed", 0xF00)?;
    let (writes, reads) = (open("/closed/a", WRITE)?, open("/closed/a", FileFlags::READ_ONLY)?);

    // Every path is checked for a program with limits, also for root.
    scheduler::set_thread_identity(tid, 42, 42);
    scheduler::set_thread_limits(tid, Some(Restriction::NOTHING), 0);
    let by_name = matches!(truncate_to("/closed/a", 1), Err(FsError::PermissionDenied));
    let cut = ftruncate_to(writes, 4);
    let date = set_open_times(writes, TIME);
    let only_reads = ftruncate_to(reads, 1).is_err() && matches!(set_open_times(reads, TIME), Err(FsError::PermissionDenied));
    scheduler::set_thread_limits(tid, None, 0);
    scheduler::set_thread_identity(tid, 0, 0);
    let cut = cut.is_ok() && has("/closed/a", b"0123");
    let date = date.is_ok() && dated("/closed/a");

    // Somebody has read the name, then the files change places.
    rename("/closed/a", "/closed/c")?;
    rename("/closed/b", "/closed/a")?;
    let old = Some(Opened { slot: writes, name: "/closed/a" });
    let other = matches!(truncate_backing("/closed/a", 2, old), Err(FsError::NotFound))
        && matches!(set_stored_times("/closed/a", TIME, None, old), Err(FsError::NotFound))
        && has("/closed/a", b"0123456789") && !dated("/closed/a");
    let follows = ftruncate_to(writes, 2).is_ok() && has("/closed/c", b"01") && has("/closed/a", b"0123456789")
        && set_open_times(writes, TIME).is_ok() && dated("/closed/c") && !dated("/closed/a");
    close(writes)?;
    close(reads)?;
    Ok([by_name, cut, date, only_reads, other, follows])
}

pub(crate) fn test(ctx: &mut TestContext) {
    let result = on_test_root(run);
    scheduler::set_thread_identity(scheduler::current_tid(), 0, 0);
    let names = [
        "no right to the name",
        "an open file can be cut",
        "an open file gets a date",
        "one that is open for reading stays as it is",
        "another file with the old name stays as it is",
        "the file is changed under its new name",
    ];
    match result {
        Some(Ok(checks)) => for (ok, name) in checks.into_iter().zip(names) { ctx.expect_true(ok, name); },
        Some(Err(e)) => {
            crate::serial_println!("    {e:?}");
            ctx.expect_true(false, "files for the test");
        }
        None => ctx.expect_true(false, "volume for the test"),
    }
}
