//! Programs that belong to somebody else than their creator.
use super::*;
use crate::task::{abi::AbiPersonality, capabilities::CapSet, commands::Command, scheduler::{self, InheritedFiles}};

/// A program of the system for which an administrator has just agreed. It gets
/// nothing of the caller but its streams: variables or limits could change
/// what the program does.
pub(crate) fn load_as_root(path: &str, name: &str, args: &str, folder: &str, stdio: SpawnStdio, files: Option<InheritedFiles>) -> Result<u32, &'static str> {
    if !crate::fs::vfs::protected::fixed_place(path) || &*crate::task::app_id::real_path(path) != path {
        return Err("not a program of the system");
    }
    load_and_run_with_args_abi_stdio(
        path, name, args, AbiPersonality::AnyOs, stdio, files, Some(Account::Root { folder }),
    )
}

/// A program of anyOS for a foreign one, see `commands`.
pub(crate) fn load_command(path: &str, name: &str, args: &str, files: InheritedFiles, command: Command) -> Result<u32, &'static str> {
    let stdio = SpawnStdio::with(&files);
    load_and_run_with_args_abi_stdio(path, name, args, AbiPersonality::AnyOs, stdio, Some(files), Some(Account::Command(command)))
}

impl SpawnStdio {
    /// What `files` need beside them
    pub(crate) fn with(files: &InheritedFiles) -> Self {
        Self {
            stdout_pipe: scheduler::current_thread_stdout_pipe(),
            stdin_pipe: scheduler::current_thread_stdin_pipe(),
            pty_id: files.terminal(),
            ..Self::NONE
        }
    }
}

/// Whom a program belongs to if not to the account of its creator
pub(super) enum Account<'a> {
    #[cfg_attr(not(feature = "driver-visit"), allow(dead_code))]
    Visit,
    Root { folder: &'a str },
    /// For a foreign program, see `commands`
    Command(Command<'a>),
}

impl Account<'_> {
    /// Gives the new program its account and returns what is left of `caps`.
    pub(super) fn enter(account: &Option<Self>, tid: u32, caps: CapSet) -> CapSet {
        use crate::task::{capabilities::CAP_ALL, commands, users::driver_visit};
        let (caps, (uid, gid)) = match account {
            // Programs start with the identity of their creator.
            None => (caps, scheduler::current_process_identity()),
            Some(Self::Visit) => (driver_visit::capabilities(caps), (driver_visit::UID, driver_visit::GID)),
            Some(Self::Root { folder }) => {
                scheduler::set_thread_cwd(tid, folder);
                (CAP_ALL, (0, 0))
            }
            Some(Self::Command(command)) => {
                scheduler::set_thread_cwd(tid, command.cwd);
                (commands::capabilities(caps), (command.uid, command.gid))
            }
        };
        scheduler::set_thread_identity(tid, uid, gid);
        if let Some(Self::Command(_)) = account {
            let own = scheduler::thread_limits(tid).unwrap_or(crate::task::restriction::Limits::NONE);
            scheduler::install_limits(tid, commands::limits(own));
        }
        caps
    }

    pub(super) fn set_variables(account: &Option<Self>, child: crate::memory::address::PhysAddr) {
        match account {
            Some(Self::Root { .. }) => root_environment(child),
            Some(Self::Command(command)) => {
                command.environment.iter().for_each(|(name, value)| crate::task::env::set(child.as_u64(), name, value));
            }
            _ => inherit_environment(child),
        }
    }
}

/// The variables of a program that starts as root
fn root_environment(child: crate::memory::address::PhysAddr) {
    for (name, value) in [
        ("PATH", "/System/bin"), ("HOME", libuserdirs::ROOT_HOME), ("USER", "root"), ("LOGNAME", "root"),
    ] {
        crate::task::env::set(child.as_u64(), name, value);
    }
    let Some(parent) = crate::task::scheduler::current_thread_page_directory() else { return };
    // Only the language and the kind of terminal, and only as plain names
    for name in ["LANG", "TERM"] {
        let plain = |value: &str| (1..=32).contains(&value.len())
            && value.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b)) && !value.contains("..");
        if let Some(value) = crate::task::env::get(parent.as_u64(), name).filter(|value| plain(value)) {
            crate::task::env::set(child.as_u64(), name, &value);
        }
    }
}
