//! Opening a document or a folder for a Windows program, like the Finder does.
//!
//! The program that shows it starts in the session of the signed-in user, with
//! the rights of that user. A Windows program with fewer rights must not get
//! code of its own started that way, so it can only have plain documents and
//! folders opened.
use crate::syscall;
use crate::task::restriction::Limits;
use crate::task::scheduler;
use alloc::string::String;

/// Kinds that hold no code and start nothing. A kind that is missing here is
/// refused, so new kinds are safe until somebody looks at them.
const PLAIN_KINDS: &[&str] = &[
    "txt", "log", "md", "csv", "ini", "json", "xml", "pdf", "rtf", //
    "png", "jpg", "jpeg", "gif", "bmp", "webp", "ico", "tif", "tiff", //
    "inf", // Device Manager checks the package and asks
    "mp3", "wav", "flac", "ogg", "m4a", "mp4", "mkv", "avi", "mov", "webm",
];

/// Length of a command line with its terminator, `ARGS_MAX` of anyos_std. A
/// longer one is refused, since a cut path would name another file.
const ARGS_MAX: usize = 4096;

/// Does the caller have all rights of the signed-in user? Only if that is
/// certain: the same account, and no limit of any kind.
pub(crate) fn has_all_rights(uid: u16, signed_in: Option<u16>, limits: Option<Limits>) -> bool {
    signed_in == Some(uid)
        && limits.is_some_and(|l| {
            l.process.is_none() && l.current.is_none() && l.acting == 0 && l.job == 0 && l.home.is_none() && l.loan == 0 && !l.lent
        })
}

/// The command line of `open`, None if the caller may not have this opened.
pub(crate) fn command(path: &str, folder: bool, all_rights: bool) -> Option<String> {
    // The rest of the line is the name. A quote or a control character in it
    // is no name of Windows.
    if !path.starts_with('/') || path.chars().any(|c| c < ' ' || c == '"') {
        return None;
    }
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let kind = name.rsplit_once('.').map_or("", |(_, kind)| kind);
    let bundle = folder && kind.eq_ignore_ascii_case("app");
    if !all_rights && (bundle || !folder && !PLAIN_KINDS.iter().any(|plain| kind.eq_ignore_ascii_case(plain))) {
        return None;
    }
    // `open` looks at the path again. The option tells it what was checked
    // here, so a program cannot take the place of a folder in the meantime.
    // Known limit: a plain document can still be replaced by another file of
    // the same name. Its ending stays, so it opens as a document.
    let option = if folder && !bundle { "--folder" } else { "--choose" };
    let line = alloc::format!("open {option} {path}");
    (line.len() < ARGS_MAX).then_some(line)
}

pub(super) fn open(path: u64) -> u64 {
    if !syscall::syscall_capability_allowed(syscall::SYS_SPAWN) || super::restrict::spawn_forbidden() {
        return 0;
    }
    let Some(native) = super::read_wxe_string(path, true).and_then(|name| super::dos_path_to_native(&name)) else {
        return 0;
    };
    // The caller may only show what it can see.
    let Ok(info) = super::files::query_stat(&native) else { return 0 };
    let folder = match crate::fs::vfs::stat(&native) {
        Ok(target) => target.file_type == crate::fs::file::FileType::Directory,
        Err(_) => info.file_type == crate::fs::file::FileType::Directory,
    };
    let all_rights = has_all_rights(
        scheduler::current_thread_uid(),
        syscall::handlers::sessionhost_uid(),
        scheduler::thread_limits(scheduler::current_tid()),
    );
    let Some(line) = command(&native, folder, all_rights) else { return 0 };
    let Ok(helper) = crate::task::loader::load_and_run_with_args("/System/bin/open", "open", &line) else {
        return 0;
    };
    // Programs often end right after this call. The helper has to survive them.
    scheduler::detach_child(scheduler::current_tid(), helper);
    helper as u64
}
