//! A program gets the files its creator chose for output and errors, no other.
use super::InheritedFiles;
use crate::fs::fd_table::FdKind;
use crate::fs::file::FileFlags;
use crate::fs::vfs::{self, extent_test::{on_test_volume, MOUNT}, FsError};
use crate::kunit::TestContext;
use crate::task::scheduler;
use alloc::format;

const READ: FileFlags = FileFlags::READ_ONLY;
const CREATE: FileFlags = FileFlags { write: true, create: true, truncate: true, ..READ };
const APPEND: FileFlags = FileFlags { append: true, truncate: false, ..CREATE };

fn open(name: &str, flags: FileFlags) -> Result<(u32, u32), FsError> {
    let id = vfs::open_posix(&format!("{MOUNT}/{name}"), flags, None)?;
    let fd = scheduler::current_fd_alloc(FdKind::File { global_id: id }).ok_or(FsError::TooManyOpenFiles)?;
    Ok((fd, id))
}

fn run() -> Result<[bool; 7], FsError> {
    let tty = [FdKind::Tty; 3];
    let (out, out_id) = open("out", CREATE)?;
    let (log, log_id) = open("log", APPEND)?;
    let (source, _) = open("out", READ)?;

    let given = |files: [Option<u32>; 2]| -> Option<[FdKind; 3]> {
        let held = InheritedFiles::outputs(files)?;
        let files = InheritedFiles::with_outputs(tty, held.output_files());
        let table = files.0.as_ref()?;
        (table.iter_open().count() == 3).then(|| [0, 1, 2].map(|fd| table.get(fd).map_or(FdKind::None, |entry| entry.kind)))
    };
    let is = |found: Option<[FdKind; 3]>, wanted: [Option<u32>; 3]| found.is_some_and(|kinds| {
        kinds.iter().zip(wanted).all(|(kind, id)| match (kind, id) {
            (FdKind::File { global_id }, Some(id)) => *global_id == id,
            (FdKind::Tty, None) => true,
            _ => false,
        })
    });
    let two = is(given([Some(out), Some(log)]), [None, Some(out_id), Some(log_id)]);
    let one = is(given([None, Some(log)]), [None, None, Some(log_id)]);
    let same = is(given([Some(out), Some(out)]), [None, Some(out_id), Some(out_id)]);
    let reader = given([Some(source), None]).is_none() && given([Some(out), Some(source)]).is_none();
    let missing = given([Some(4000), None]).is_none();
    // A shell whose own errors go to a file starts `program > out`.
    let mut own = crate::task::loader::SpawnStdio { files: [None, Some(log_id)], ..crate::task::loader::SpawnStdio::NONE };
    own.choose_files([Some(out_id), None]);
    let kept = own.files == [Some(out_id), Some(log_id)];

    // Somebody closes the file after the check, before the program has it.
    let held = InheritedFiles::outputs([Some(out), None]);
    for fd in [out, log, source] {
        if let Some(FdKind::File { global_id }) = scheduler::current_fd_close(fd) {
            vfs::close(global_id)?;
        }
    }
    let program = held.as_ref().map(|held| InheritedFiles::with_outputs(tty, held.output_files()));
    drop(held);
    let open_still = vfs::opened_for_writing(out_id)
        && program.as_ref().is_some_and(|files| files.output_files() == [Some(out_id), None]);
    drop(program);
    Ok([two, one, same, reader, missing, kept, open_still && !vfs::opened_for_writing(out_id)])
}

pub(crate) fn test(ctx: &mut TestContext) {
    let names = [
        "output and errors go to their files, nothing else is passed on",
        "only the errors go to a file",
        "one file takes both",
        "a file that is open for reading is refused",
        "a descriptor that is not open is refused",
        "a file for the output leaves the errors where they went",
        "a file closed after the check still reaches the program, and closes with it",
    ];
    match on_test_volume(run) {
        Some(Ok(checks)) => for (ok, name) in checks.into_iter().zip(names) { ctx.expect_true(ok, name); },
        Some(Err(e)) => {
            crate::serial_println!("    {e:?}");
            ctx.expect_true(false, "files for the test");
        }
        None => ctx.expect_true(false, "volume for the test"),
    }
}
