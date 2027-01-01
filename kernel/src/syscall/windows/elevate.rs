//! Starting a program with the rights of an administrator, for ShellExecute
//! with "runas". The question and all checks are in
//! `handlers::authorization::elevation::windows`. This only carries them.
use super::{last_error_address, read_command_line, read_user_u64, read_wxe_string, write_user_u32, dos_path_to_native};
use crate::syscall::handlers::authorization::{elevation::{windows, LATER}, ALLOWED, BUSY, WAIT};

pub(super) const CALL: u32 = 0x0341;
const ASK: u64 = 1;
const STATE: u64 = 2;
const START: u64 = 3;
const WITHDRAW: u64 = 4;

const FILE_NOT_FOUND: u32 = 2;
const ACCESS_DENIED: u32 = 5;
const CANCELLED: u32 = 1223;

fn fail(error: u32) -> u64 {
    write_user_u32(last_error_address(), error);
    0
}

/// ASK takes the addresses of file, arguments and folder and the flags of a
/// start (bit 0 for UTF-16, bit 9 with the state of the window in bits 10 to
/// 13). It and STATE return 1 while the question waits and 2 after a yes.
/// START returns the process and its handle as `spawn_child` does. 0 is an
/// error, and any answer but a yes is ERROR_CANCELLED.
pub(super) fn dispatch(op: u64, packet: u64, flags: u32) -> u64 {
    if !crate::syscall::syscall_capability_allowed(crate::syscall::SYS_SPAWN) || super::restrict::spawn_forbidden() {
        return fail(ACCESS_DENIED);
    }
    match op {
        ASK => match ask(packet, flags) {
            Ok(state) => told(state),
            Err(error) => fail(error),
        },
        STATE => told(windows::answer()),
        START => match windows::start() {
            Some((tid, handle)) => u64::from(tid) | handle << 32,
            None => fail(ACCESS_DENIED),
        },
        WITHDRAW => {
            windows::withdraw();
            1
        }
        _ => fail(87),
    }
}

fn told(state: u32) -> u64 {
    match state {
        WAIT => 1,
        ALLOWED => 2,
        windows::NO_PROGRAM => fail(FILE_NOT_FOUND),
        BUSY | LATER => {
            crate::serial_println!("wxe: too many questions or wrong passwords, nobody is asked for an administrator now");
            fail(CANCELLED)
        }
        _ => fail(CANCELLED),
    }
}

fn ask(packet: u64, flags: u32) -> Result<u32, u32> {
    // Without a desktop nobody could answer.
    if super::background::refuses_question() {
        return Err(1459);
    }
    // A sandbox gets no question, which is something else than a no.
    if !windows::allowed() {
        return Err(ACCESS_DENIED);
    }
    let wide = flags & 1 != 0;
    let field = |at: u64| packet.checked_add(at * 8).and_then(read_user_u64).ok_or(87u32);
    let (file, args, folder) = (field(0)?, field(1)?, field(2)?);
    let path = read_wxe_string(file, wide).and_then(|s| dos_path_to_native(&s)).ok_or(FILE_NOT_FOUND)?;
    let args = if args == 0 { Default::default() } else { read_command_line(args, wide).ok_or(87u32)? };
    let folder = if folder == 0 {
        Default::default()
    } else {
        read_wxe_string(folder, wide).and_then(|s| dos_path_to_native(&s))
            .filter(|dir| dir.len() < 512 && matches!(crate::fs::vfs::stat(dir), Ok(st) if st.file_type == crate::fs::file::FileType::Directory))
            .ok_or(267u32)? // ERROR_DIRECTORY
    };
    Ok(windows::request(&path, &args, &folder, (flags & 512 != 0).then_some((flags >> 10 & 15) as u8)))
}

/// Whether this is a program of the user at the computer with all rights of
/// this user, and not a sandbox or a service
pub(super) fn may_ask() -> bool { windows::allowed() }

/// The variables of an approved installation: those of the machine.
pub(crate) fn environment() -> Option<alloc::vec::Vec<alloc::string::String>> {
    use crate::task::loader;
    let own = core::str::from_utf8(&super::variables_of(crate::task::scheduler::current_thread_page_directory()?.as_u64())).ok()?
        .split_terminator('\0').filter(|entry| entry.contains('=')).map(alloc::string::String::from).collect();
    let mut entries = loader::service_environment(own);
    loader::windows_temp::ExecutionTemp::default().apply(&mut entries);
    Some(entries)
}
