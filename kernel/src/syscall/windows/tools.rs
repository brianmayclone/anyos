//! Windows system programs that are commands of `wxe`.
use super::read_user_utf16_z;

/// schtasks.exe supplies only its UTF-16 argument tail. Keep task storage,
/// scheduling and command parsing in the calling user's WXE process.
pub(super) fn scheduled_tasks(tail: u64) -> u64 {
    let Some(line) = read_user_utf16_z(tail, 256) else { return 87 };
    let args = alloc::format!("wxe --schtasks {}", line);
    if line.contains(['\r', '\n']) {
        return 87;
    }
    run(&args)
}

/// Run a command of wxe with the output of the caller and wait for its status.
pub(super) fn run(args: &str) -> u64 {
    use crate::{syscall, task::{loader, scheduler}};
    if !syscall::syscall_capability_allowed(syscall::SYS_SPAWN)
        || !syscall::syscall_capability_allowed(syscall::SYS_PIPE2)
    {
        return 5;
    }
    let streams = loader::SpawnStdio {
        stdout_pipe: scheduler::current_thread_stdout_pipe(),
        stdin_pipe: 0,
        pty_id: scheduler::current_thread_pty_id(),
        ..loader::SpawnStdio::NONE
    };
    match loader::load_and_run_with_args_stdio("/System/bin/wxe", "wxe", args, streams) {
        Ok(tid) => scheduler::waitpid(tid) as u64,
        Err(_) => 1,
    }
}
