// SPDX-License-Identifier: MIT
//! Programs of anyOS that Linux, Windows and macOS programs start with `aos`.
//!
//! The kernel decides who that is. It notes the account, the sign-in and the
//! program when a native program starts a foreign one, and all that descends from
//! that start carries the note. Nothing that the foreign program says counts.
//!
//! The user is asked for each program, and says whether the answer is for one
//! command, for as long as the program runs, or for good. A command then has the rights of an
//! ordinary user, also for an administrator, and never gets others by itself.
//! With root signed in it runs as the user of root's Linux programs: many places
//! only look for the number 0, and one that was forgotten must not be a way in.
use crate::fs::vfs;
use crate::syscall::handlers::authorization;
use crate::task::{app_id, capabilities, restriction::Limits, scheduler, users};
use capabilities::CapSet;
use alloc::{string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// What the user is asked for. No program gets it as a right of its own.
pub const CAP_COMMANDS: CapSet = 1 << 18;
/// After a no, the same program cannot ask again at once.
const QUIET_MS: u32 = 60_000;
const DEFAULT_PATH: &str = "/System/bin";
const SHELL: &str = "/System/bin/sh";
/// As `process::ARGS_MAX` in anyos_std, with the closing zero.
const LONGEST: usize = 4095;
const LINUX: &str = "/System/var/lxe/rootfs";

/// The start of a foreign program. All its processes share it.
#[derive(Debug)]
pub struct Starter {
    uid: u16,
    /// The sign-in at the desktop, 0 if the account had none
    session: u32,
    /// The file that was started, without links
    program: String,
    /// What a lasting answer is kept under. Other arguments are another
    /// program: a shell does whatever they say.
    key: String,
    /// Its arguments as the question shows them
    started: Arc<str>,
    /// The user can agree for good, see `lasting`.
    lasts: bool,
    /// Android apps
    never: bool,
    environment: Vec<(String, String)>,
    id: u64,
    /// The process that was started. Numbers do not come back, and only this
    /// one carries the number together with this note.
    main: u32,
    /// The user agreed for as long as `main` runs.
    running: AtomicBool,
    /// When the user said no. 0 is never.
    refused: AtomicU32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The question is on the screen. Ask again soon.
    Asking,
    Denied,
    NotFound,
    Failed,
    /// Too many wrong passwords
    Later,
    /// sudo does not run what others can change.
    OpenPlace,
}

/// The account that a command gets, and what comes with it.
pub(crate) struct Command<'a> {
    pub uid: u16,
    pub gid: u16,
    pub cwd: &'a str,
    pub environment: &'a [(String, String)],
}

/// A native program has loaded the foreign program `tid`, which does not run
/// yet. What `aos` started passes its own note on instead.
pub(crate) fn note(tid: u32, program: &str, args: &str) {
    note_shown(tid, program, args, args, None);
}

/// The same for a list of words
pub(crate) fn note_words(tid: u32, program: &str, words: &[String]) {
    let program = &app_id::real_path(program);
    let lasts = (lasting(program, words, fixed_file) && fixed_file(program)).then(|| {
        let files = words.iter().filter_map(|word| file_in(word));
        let root = root_of(program);
        core::iter::once(stamp(program)).chain(files.map(|file| stamp(&alloc::format!("{root}{file}")))).collect()
    });
    note_shown(tid, program, &words.join("\0"), &command_line(words), lasts);
}

/// `files`: the state of all files that make up a program that can be allowed for
/// good. After an update the user is asked again.
fn note_shown(tid: u32, program: &str, args: &str, shown: &str, files: Option<String>) {
    if scheduler::current_starter().is_some() || scheduler::current_thread_abi() != super::abi::AbiPersonality::AnyOs {
        return;
    }
    let uid = scheduler::current_thread_uid();
    let session = scheduler::current_sign_in();
    let program = app_id::real_path(program);
    let mut key = app_id::of_loaded(&program);
    let lasts = files.is_some();
    if !args.is_empty() || lasts {
        let whole = alloc::format!("{program}\0{}\0{args}", files.unwrap_or_default());
        let digest = crate::crypto::sha256::sha256_hex(whole.as_bytes());
        key = app_id::of_loaded(&alloc::format!("{program} {}", core::str::from_utf8(&digest).unwrap_or("")));
    }
    let environment = scheduler::current_thread_page_directory().map_or_else(Vec::new, |pd| super::env::entries(pd.as_u64()));
    let starter = Starter {
        started: beginning(shown).into(),
        uid,
        session,
        lasts,
        never: scheduler::current_system_image() == vfs::AXE_HOST,
        program,
        key,
        environment,
        id: super::launch::next(),
        main: tid,
        running: AtomicBool::new(false),
        refused: AtomicU32::new(0),
    };
    scheduler::set_starter(tid, Arc::new(starter));
}

/// The same for Linux, with the arguments behind the name of the program. What
/// the tools of LXE start on the way to a program is not that program.
pub(crate) fn note_linux(tid: u32, loaded: &str, args: &[String]) {
    let (program, args) = linux_program(loaded, args);
    note_words(tid, &program, args);
}

/// Size and time of a file that only administrators can change
fn stamp(path: &str) -> String {
    let path = app_id::real_path(path);
    let state = vfs::stat(&path).map_or((0, 0, 0), |file| (file.size, file.times.mtime, file.times.mtime_nsec));
    alloc::format!("{path} {state:?}\n")
}

/// The file that an argument names: `/FILE` or `--from=/FILE`
fn file_in(word: &str) -> Option<&str> {
    let file = if word.starts_with("--") { word.split_once('=')?.1 } else { word };
    file.starts_with('/').then_some(file)
}

fn root_of(program: &str) -> &'static str {
    if program.starts_with("/System/var/lxe/rootfs/") { LINUX } else { "" }
}

/// Only administrators can change this file, whatever links lead there.
fn fixed_file(path: &str) -> bool {
    let real = app_id::real_path(path);
    fixed(&real) && vfs::stat(&real).is_ok_and(|file| {
        // Windows programs of an account can put files of their own below /Applications.
        file.file_type == crate::fs::file::FileType::Regular && (file.uid == 0 || vfs::linux_software(&real))
    })
}

fn fixed(path: &str) -> bool {
    vfs::fixed_place(path) || vfs::linux_software(path)
}

/// Whether one answer can hold for all later starts: these have to do the same.
/// So nobody else may be able to change the program or a file that it is given,
/// and it must not be one that runs whatever is typed into it. An argument that
/// could mean anything else, such as a file in the current folder, rules it out.
fn lasting(program: &str, words: &[String], fixed_file: impl Fn(&str) -> bool) -> bool {
    let root = root_of(program);
    let harmless = |word: &String| {
        let option = |text: &str| {
            let name = text.trim_start_matches('-');
            let long = text.starts_with("--") && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
            long || text.len() == 2 && text.starts_with('-') && name.bytes().all(|b| b.is_ascii_alphanumeric())
        };
        let plain = word.split_once('=').is_none_or(|(name, _)| word.starts_with('/') || option(name));
        option(word) || plain && file_in(word).is_some_and(|file| fixed_file(&alloc::format!("{root}{file}")))
    };
    fixed(program) && !runs_anything(program) && words.iter().all(harmless)
}

/// Shells, interpreters and terminals
fn runs_anything(program: &str) -> bool {
    const NAMES: [&str; 65] = [
        "alacritty", "foot", "ghostty", "guake", "ipython", "kitty", "nvim", "pdksh", "ptyxis", "pypy", "r", "rscript", "scala", "sqlite",
        "tilix", "vi", "view", "vim", "xargs", "xonsh", "yakuake",
        "ash", "awk", "bash", "bun", "busybox", "csh", "dash", "deno", "elvish", "emacs", "env", "expect", "fish", "gawk", "gdb",
        "ghci", "guile", "irb", "java", "julia", "ksh", "lua", "luajit", "make", "mawk", "mksh", "mono", "node", "nodejs", "nu",
        "osascript", "perl", "php", "pwsh", "python", "rbash", "ruby", "screen", "sh", "tclsh", "tcsh", "tmux", "toybox", "zsh",
    ];
    let name = program.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
    // python3.13 is python.
    let end = name.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(name.len());
    NAMES.contains(&&name[..end]) || ["term", "konsole", "lxe-user", "ld-linux"].iter().any(|part| name.contains(part))
}

/// As much of the arguments as the question can take. The key counts them all.
fn beginning(args: &str) -> String {
    const MOST: usize = 3500;
    let clean = args.replace('\0', " ");
    if clean.len() <= MOST {
        return clean;
    }
    let end = (0..=MOST).rev().find(|&at| clean.is_char_boundary(at)).unwrap_or(0);
    alloc::format!("{} …", &clean[..end])
}

/// The launcher counts only where it really runs: as the loaded file, or behind
/// the variables of the loaded `env`. Anywhere else it is just a word.
fn linux_program<'a>(loaded: &str, args: &'a [String]) -> (String, &'a [String]) {
    const LAUNCHER: &str = "/usr/local/bin/lxe-user";
    let behind = match loaded.strip_prefix(LINUX) {
        Some(LAUNCHER) => Some(args),
        Some("/usr/bin/env") => {
            let variables = args.iter().take_while(|word| word.find('=').is_some_and(|at| at > 0) && !word.starts_with('-')).count();
            args[variables..].split_first().filter(|(word, _)| *word == LAUNCHER).map(|(_, rest)| rest)
        }
        _ => None,
    };
    match behind.and_then(|words| words.split_first()) {
        Some((program, rest)) if program.starts_with('/') => (alloc::format!("{LINUX}{program}"), rest),
        _ => (loaded.into(), args),
    }
}

/// The account whose sign-in started the calling foreign program.
pub fn account() -> Option<u16> {
    let starter = scheduler::current_starter()?;
    valid(&starter).then_some(starter.uid)
}

fn valid(starter: &Starter) -> bool {
    let (uid, _, limits) = scheduler::current_thread_credentials();
    let caller = Caller {
        uid,
        limited: !limits.is_none() || scheduler::thread_limits(scheduler::current_tid()).is_none_or(|l| !l.process.is_none() || l.command),
        locked: scheduler::current_linux_identity().locked_in(),
    };
    !starter.never && scheduler::current_sign_in() == starter.session && belongs(starter.uid, starter.session, crate::syscall::handlers::sys_desktop_session(0), &caller)
}

struct Caller {
    uid: u16,
    limited: bool,
    locked: bool,
}

/// Whether this program still works for the user at the desktop.
fn belongs(account: u16, noted: u32, session: u32, caller: &Caller) -> bool {
    let person = account == 0 || account >= 1000 && account != users::linux_admin::UID && account < 65534;
    let own = caller.uid == account || account == 0 && caller.uid == users::linux_admin::UID;
    session != 0 && noted == session && session as u16 == account && person && own && !caller.limited && !caller.locked
}

/// User and group for a command of this account. Never those of an administrator.
fn identity(account: u16, gid: u16) -> (u16, u16) {
    match (account, gid) {
        (0, _) => (users::linux_admin::UID, users::linux_admin::GID),
        (uid, 0) => (uid, uid),
        other => other,
    }
}

/// Asks the user if necessary.
fn allowed(starter: &Arc<Starter>) -> Result<(), Refusal> {
    // A lasting answer can be taken back in Settings at any time.
    if starter.running.load(Ordering::Acquire) && scheduler::runs_from(starter.main, starter)
        || starter.lasts && super::permissions::read_stored_perms(starter.uid, &starter.key).is_some_and(|caps| caps & CAP_COMMANDS != 0)
    {
        authorization::forget_commands(starter.uid, starter.session);
        return Ok(());
    }
    if starter.quiet() {
        authorization::forget_commands(starter.uid, starter.session);
        return Err(Refusal::Denied);
    }
    use authorization::Answer;
    match authorization::ask_commands(starter.id, starter.uid, starter.session, starter.lasts, &starter.question(), starter) {
        Answer::Waiting => Err(Refusal::Asking),
        // This command alone
        Answer::Once => Ok(()),
        Answer::Running => {
            starter.running.store(true, Ordering::Release);
            Ok(())
        }
        Answer::Always if starter.lasts => {
            // If that cannot be kept, the answer still holds for this start.
            if !super::permissions::allow_commands(starter.uid, &starter.key, &starter.label()) {
                starter.running.store(true, Ordering::Release);
            }
            Ok(())
        }
        _ => {
            starter.refuse();
            Err(Refusal::Denied)
        }
    }
}

impl Starter {
    /// The user has just said no. That holds for sudo as well.
    fn quiet(&self) -> bool {
        let refused = self.refused.load(Ordering::Relaxed);
        refused != 0 && crate::syscall::handlers::sys_uptime_ms().wrapping_sub(refused) < QUIET_MS
    }

    /// The desktop says it when the user does. The program may never ask how it
    /// went, or ask again from another process.
    pub(crate) fn refuse(&self) {
        self.refused.store(crate::syscall::handlers::sys_uptime_ms().max(1), Ordering::Relaxed);
    }

    pub(crate) fn question(&self) -> String {
        question(&self.program)
    }

    pub(crate) fn started(&self) -> &str {
        &self.started
    }

    /// For the list in Settings, in one line: "Linux /opt/tool --fast"
    fn label(&self) -> String {
        let (name, place) = crate::syscall::handlers::capture::asker::describe(&self.program);
        cut(&alloc::format!("{place}{name} {}", self.started), 200)
    }
}

/// The name of the program and where it is, in two lines. Neither can push the
/// other out or look like it. Without a place it is one that only administrators
/// change; the place of any other is `?` if nobody knows it.
fn question(program: &str) -> String {
    let (name, place) = crate::syscall::handlers::capture::asker::describe(program);
    let place = if place.is_empty() && !fixed(program) { "?".into() } else { place };
    alloc::format!("{}\n{}", cut(&name, 47), cut(&place, 79))
}

/// One line of at most `most` bytes. It shows where something is missing.
fn cut(text: &str, most: usize) -> String {
    let clean: String = text.trim_end().chars().map(|c| if c.is_control() { '\u{fffd}' } else { c }).collect();
    if clean.len() <= most {
        return clean;
    }
    let end = (0..=most - 3).rev().find(|&at| clean.is_char_boundary(at)).unwrap_or(0);
    alloc::format!("{}…", &clean[..end])
}

/// Starts `words` for the calling foreign program, as its child and with its
/// first three descriptors. Without words that is the shell.
///
/// `waiting`: the same call has said `Asking` before.
pub(crate) fn start(words: &[String], cwd: &str, waiting: bool) -> Result<u32, Refusal> {
    let starter = scheduler::current_starter().ok_or(Refusal::Denied)?;
    if !valid(&starter) || starter.uid == 0 && !users::linux_admin::available() {
        return Err(Refusal::Denied);
    }
    let cwd = if cwd.starts_with('/') && vfs::stat(cwd).is_ok() { cwd } else { "/" };
    if let Some((first, command)) = words.split_first().filter(|(first, rest)| *first == "sudo" && !rest.is_empty()) {
        return as_administrator(first, command, cwd, &starter, waiting);
    }
    allowed(&starter)?;
    let path = match words.first() {
        Some(name) => find(name, cwd, &starter.environment).ok_or(Refusal::NotFound)?,
        None => SHELL.into(),
    };
    let line = if words.is_empty() { "sh".into() } else { command_line(words) };
    if line.len() > LONGEST || path.ends_with(".app") {
        return Err(Refusal::Failed);
    }
    let (uid, gid) = identity(starter.uid, users::lookup_gid_for_uid(starter.uid));
    let files = scheduler::InheritedFiles::standard().ok_or(Refusal::Failed)?;
    let name = path.rsplit('/').next().unwrap_or("command");
    let command = Command { uid, gid, cwd, environment: &starter.environment };
    super::loader::load_command(&path, name, &line, files, command).map_err(|e| {
        crate::serial_verbose_println!("aos: {}: {}", path, e);
        Refusal::Failed
    })
}

/// `aos sudo`. The desktop shows the whole command and asks for the password of
/// an administrator, each time, and names the program that asks. That says more
/// than the question of `allowed`. After a no it cannot come up again at once.
fn as_administrator(sudo: &str, command: &[String], cwd: &str, starter: &Arc<Starter>, waiting: bool) -> Result<u32, Refusal> {
    use authorization::{elevation::*, ALLOWED, WAIT};
    if starter.quiet() {
        return Err(Refusal::Denied);
    }
    let state = if waiting {
        foreign_state()
    } else {
        let path = find(&command[0], cwd, &starter.environment).ok_or(Refusal::NotFound)?;
        let path = app_id::real_path(&path);
        let mut words: Vec<String> = [sudo.into(), path].into();
        words.extend_from_slice(&command[1..]);
        let line = command_line(&words);
        if line.len() > LONGEST {
            return Err(Refusal::Failed);
        }
        foreign_ask(alloc::format!("/System/bin/sudo\0{line}").as_bytes(), cwd, starter)
    };
    match state {
        ALLOWED => {
            let files = scheduler::InheritedFiles::standard().ok_or(Refusal::Failed)?;
            foreign_start(super::loader::SpawnStdio::with(&files), files).ok_or(Refusal::Failed)
        }
        WAIT => Err(Refusal::Asking),
        LATER => Err(Refusal::Later),
        OPEN_PLACE => Err(Refusal::OpenPlace),
        _ => Err(Refusal::Denied),
    }
}

/// The program that a shell of anyOS would start under this name.
fn find(name: &str, cwd: &str, environment: &[(String, String)]) -> Option<String> {
    let file = |path: String| {
        let path = vfs::path::normalize_path(&path);
        vfs::stat(&path).is_ok_and(|st| st.file_type == crate::fs::file::FileType::Regular).then_some(path)
    };
    if name.contains('/') {
        return file(if name.starts_with('/') { name.into() } else { alloc::format!("{cwd}/{name}") });
    }
    if name.is_empty() {
        return None;
    }
    let path = environment.iter().find(|(key, _)| key == "PATH").map_or(DEFAULT_PATH, |(_, value)| value);
    path.split(':').filter(|dir| dir.starts_with('/')).find_map(|dir| file(alloc::format!("{dir}/{name}")))
}

/// One text that `args::tokenize` of anyos_std takes apart into the same words.
fn command_line(words: &[String]) -> String {
    let mut line = String::new();
    for word in words {
        if !line.is_empty() {
            line.push(' ');
        }
        if !word.is_empty() && word.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_./:=,+@%".contains(&b) || b >= 0x80) {
            line.push_str(word);
            continue;
        }
        line.push('\'');
        line.push_str(&word.replace('\'', "'\"'\"'"));
        line.push('\'');
    }
    line
}

/// What a command may use of the capabilities of the program that starts it.
pub(crate) fn capabilities(caps: CapSet) -> CapSet {
    (caps | capabilities::CAP_AUTO_GRANTED) & !capabilities::CAP_OF_THE_SYSTEM
}

/// Calls for which others need `CAP_SYSTEM`. A command may ask about the computer
/// and has variables of its own, but changes nothing for others.
pub(crate) fn may_call(number: u32, limits: &Limits) -> bool {
    use crate::syscall::{SYS_DMESG, SYS_LISTENV, SYS_SETENV, SYS_SYSINFO};
    limits.command && !limits.current.is_locked() && matches!(number, SYS_SYSINFO | SYS_DMESG | SYS_LISTENV | SYS_SETENV)
}

/// Limits for a command and for all that it starts.
pub(crate) fn limits(own: Limits) -> Limits {
    use super::restriction::{Restriction, ADMINISTRATORS, FULL};
    let less = Restriction::new(ADMINISTRATORS, None, FULL);
    Limits { process: own.process.with(less), current: own.current.with(less), command: true, ..own }
}

#[cfg(feature = "kunit")]
#[path = "commands/test.rs"]
pub(crate) mod test;
