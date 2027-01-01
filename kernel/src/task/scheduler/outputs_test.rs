//! A program gets the files its creator chose for standard streams, no other.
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

fn run() -> Result<[bool; 10], FsError> {
    let tty = [FdKind::Tty; 3];
    let (out, out_id) = open("out", CREATE)?;
    let (log, log_id) = open("log", APPEND)?;
    let (source, source_id) = open("out", READ)?;
    let (writer, _) = open("writer", FileFlags { read: false, ..CREATE })?;

    let given = |files: [Option<u32>; 3]| -> Option<[FdKind; 3]> {
        let held = InheritedFiles::stdio_files(files)?;
        let files = InheritedFiles::with_files(tty, held.file_ids());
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
    let two = is(given([None, Some(out), Some(log)]), [None, Some(out_id), Some(log_id)]);
    let one = is(given([None, None, Some(log)]), [None, None, Some(log_id)]);
    let same = is(given([None, Some(out), Some(out)]), [None, Some(out_id), Some(out_id)]);
    let reader = given([None, Some(source), None]).is_none() && given([None, Some(out), Some(source)]).is_none();
    let missing = given([None, Some(4000), None]).is_none();
    let input = is(given([Some(source), None, None]), [Some(source_id), None, None]);
    let writer_refused = given([Some(writer), None, None]).is_none() && given([Some(4000), None, None]).is_none();
    // A shell whose own errors go to a file starts `program > out`.
    let mut own = crate::task::loader::SpawnStdio {
        stdin_pipe: 42,
        files: [None, None, Some(log_id)],
        ..crate::task::loader::SpawnStdio::NONE
    };
    own.choose_files([None, Some(out_id), None]);
    let kept = own.files == [None, Some(out_id), Some(log_id)] && own.stdin_pipe == 42;
    own.choose_files([Some(source_id), None, None]);
    let replaced = own.files == [Some(source_id), Some(out_id), Some(log_id)] && own.stdin_pipe == 0;

    // Somebody closes the file after the check, before the program has it.
    let held = InheritedFiles::stdio_files([Some(source), Some(out), None]);
    for fd in [out, log, source, writer] {
        if let Some(FdKind::File { global_id }) = scheduler::current_fd_close(fd) {
            vfs::close(global_id)?;
        }
    }
    let program = held.as_ref().map(|held| InheritedFiles::with_files(tty, held.file_ids()));
    drop(held);
    let open_still = vfs::opened_for_writing(out_id)
        && program.as_ref().is_some_and(|files| files.file_ids() == [Some(source_id), Some(out_id), None]);
    drop(program);
    let closed = !vfs::opened_for_writing(out_id) && vfs::get_fd_flags(source_id).is_err();
    Ok([two, one, same, reader, missing, kept, input, writer_refused, replaced, open_still && closed])
}

pub(crate) fn test(ctx: &mut TestContext) {
    let names = [
        "output and errors go to their files, nothing else is passed on",
        "only the errors go to a file",
        "one file takes both",
        "a file that is open for reading is refused",
        "a descriptor that is not open is refused",
        "a file for the output leaves the errors where they went",
        "stdin alone can come from a file",
        "write-only and missing descriptors are refused for stdin",
        "file input replaces the pipe and keeps both output files",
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

/// A protocol worker must never write diagnostics to its first open file.
pub(crate) fn pipe_worker(ctx: &mut TestContext) {
    // Even a pipe-only inheritance snapshot needs the VFS reference table.
    if on_test_volume(|| check_pipe_worker(ctx)).is_none() {
        ctx.expect_true(false, "volume for the test");
    }
}

fn check_pipe_worker(ctx: &mut TestContext) {
    use crate::ipc::anon_pipe;

    let input = anon_pipe::create();
    let output = anon_pipe::create();
    if input != 0 && output != 0 {
        let reader = FdKind::PipeRead { pipe_id: input };
        let writer = FdKind::PipeWrite { pipe_id: output };
        let read_fd = scheduler::current_fd_alloc(reader);
        let write_fd = scheduler::current_fd_alloc(writer);
        let mut inherited = read_fd.zip(write_fd).and_then(|(r, w)| InheritedFiles::pipe_pair(r, w));
        for fd in [read_fd, write_fd].into_iter().flatten() {
            scheduler::current_fd_close(fd);
        }
        if let Some(table) = inherited.as_mut().and_then(|files| files.0.as_mut()) {
            ctx.expect_true(table.iter_open().count() == 3, "only standard descriptors");
            for (fd, kind) in [(0, reader), (1, writer), (2, FdKind::Tty)] {
                ctx.expect_true(table.get(fd).is_some_and(|entry| entry.kind == kind), "worker stream");
            }
            ctx.expect_true(table.alloc(FdKind::Tty) == Some(3), "next descriptor follows stderr");
        } else {
            ctx.expect_true(false, "inherit two anonymous pipe ends");
        }
    } else {
        ctx.expect_true(false, "create worker pipes");
    }
    for id in [input, output] {
        if id != 0 {
            anon_pipe::decref_duplex(id);
        }
    }
}
