//! One program runs as root after an administrator has agreed.
//!
//! The asking program never gets these rights. It names a program of the
//! system and its arguments. The desktop shows both as the kernel has copied
//! them, and with the answer the kernel starts exactly that, once. The new
//! program gets the streams of the caller and nothing else: no variables, no
//! open files and no limits that somebody could have prepared.
use super::*;
use crate::task::{commands::Starter, loader::SpawnStdio};
use alloc::{string::String, sync::Arc, vec::Vec};

#[cfg(target_arch = "x86_64")]
pub(crate) mod windows;

/// Never an action of `SYS_AUTHORIZE`: only the calls here ask for it.
pub(super) const ELEVATE: u32 = 12;
/// Too many wrong passwords
pub(crate) const LATER: u32 = 5;
/// sudo is to run a program that others can change
pub(crate) const OPEN_PLACE: u32 = 6;
/// The program and its arguments
const MAX_TEXT: usize = 4096;

/// What may be started so. Each checks its own arguments, and only an
/// administrator can change these files.
const PROGRAMS: [&str; 3] = ["/System/bin/sudo", "/System/bin/sysupdate", "/System/bin/driverctl"];
/// A command names files in the folder of the caller. The desktop shows it.
const SUDO: &str = PROGRAMS[0];

struct Command {
    /// As the desktop shows it
    program: String,
    args: String,
    folder: String,
    /// The foreign program that asks
    asker: Option<Arc<Starter>>,
    /// Runs with the account of approved installations, not as root.
    #[cfg(target_arch = "x86_64")]
    windows: Option<windows::Program>,
}

/// The commands of open requests by their number
static COMMANDS: Spinlock<Vec<(u32, Arc<Command>)>> = Spinlock::new(Vec::new());

/// "PROGRAM\0ARGUMENTS". Arguments are one text, as every program gets them.
fn parse(text: &[u8]) -> Option<(&'static str, &str)> {
    let (program, args) = core::str::from_utf8(text).ok()?.split_once('\0')?;
    let program = PROGRAMS.into_iter().find(|known| *known == program)?;
    (!args.contains('\0')).then_some((program, args))
}

/// The program that sudo is to run, as an absolute path in front. The file has
/// to be one that only administrators change: any other could be exchanged
/// between the answer and the start.
fn target(args: &str) -> Option<&str> {
    let rest = args.strip_prefix("sudo ")?;
    let path = match rest.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"').filter(|(_, rest)| rest.is_empty() || rest.starts_with(' '))?.0,
        None => rest.split(' ').next()?,
    };
    let plain = path.starts_with('/') && !path.contains(['"', '\'', '\\']) && !path.chars().any(char::is_control);
    plain.then_some(path)
}

/// No link on the way, and a file of root in a place that only administrators
/// change. The modes do not count there: files of the system are writable for
/// all by their mode, and the place alone protects them. WXE adds the start
/// menu of an account to `/Applications`. Those files belong to the account.
fn target_fixed(args: &str) -> bool {
    use crate::fs::vfs;
    target(args).is_some_and(|path| {
        vfs::fixed_place(path) && &*crate::task::app_id::real_path(path) == path
            && vfs::stat(path).is_ok_and(|file| file.uid == 0)
    })
}

/// Whose password counts. An administrator confirms as itself, anybody else
/// needs one.
fn accepts(asks: u16, asks_is_administrator: bool, answers: u16) -> bool {
    !asks_is_administrator || asks == answers
}

fn is_administrator(uid: u16) -> bool {
    users::lookup_uid(uid).is_some_and(|user| administrator(uid, user.gid))
}

pub(super) fn accepted(owner: u16, answers: u16) -> bool {
    accepts(owner, is_administrator(owner), answers)
}

/// Wrong passwords of an account in a row, over all of its requests
struct Wrong {
    uid: u16,
    count: u32,
    since: u64,
}

static WRONG: Spinlock<Vec<Wrong>> = Spinlock::new(Vec::new());

/// How long nobody may try again: after three wrong ones 30 seconds, and twice
/// as long after each further three, up to 16 minutes.
fn pause(count: u32) -> u64 {
    match count / 3 {
        0 => 0,
        rounds => 30_000 << (rounds - 1).min(5),
    }
}

pub(super) fn paused(uid: u16, now: u64) -> bool {
    WRONG.lock().iter().any(|w| w.uid == uid && now.wrapping_sub(w.since) < pause(w.count))
}

pub(super) fn answered(uid: u16, right: bool) {
    let mut wrong = WRONG.lock();
    if right {
        wrong.retain(|w| w.uid != uid);
        return;
    }
    let since = monotonic_ms();
    match wrong.iter_mut().find(|w| w.uid == uid) {
        Some(w) => (w.count, w.since) = (w.count.saturating_add(1), since),
        None => wrong.push(Wrong { uid, count: 1, since }),
    }
}

/// Somebody who sits at this computer. A sign-in from elsewhere with the same
/// account does not count, and neither does a program with fewer rights.
fn local() -> Option<Owner> {
    let (uid, _, limits) = scheduler::current_thread_credentials();
    let here = scheduler::current_sign_in();
    Owner::current().filter(|owner| {
        limits.is_none() && owner.uid == uid && here == owner.session
            && scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::AnyOs
    })
}

/// SYS_RUN_AS_ADMIN: 1 asks, 2 tells the state, 3 starts the program and
/// returns its TID, 4 withdraws the request. A thread has one at a time. For
/// Windows programs 5 asks and 6 tells whether one needs an administrator.
pub fn sys_run_as_admin(op: u32, ptr: u64, len: u32) -> u32 {
    let Some(owner) = local() else { return if op == 3 { 0 } else { DENIED } };
    match op {
        1 => {
            let Some(text) = copy_user_bytes(ptr, len as usize, MAX_TEXT) else { return DENIED };
            let mut buf = [0u8; 512];
            let n = scheduler::current_thread_cwd(&mut buf);
            // Whoever is root already agrees by asking.
            ask(owner, owner.uid == 0, &text, core::str::from_utf8(&buf[..n]).unwrap_or(""), None)
        }
        2 => state(owner),
        #[cfg(target_arch = "x86_64")]
        5 | 6 => {
            let Some(text) = copy_user_bytes(ptr, len as usize, MAX_TEXT) else { return DENIED };
            let Some((path, args)) = core::str::from_utf8(&text).ok().and_then(|text| text.split_once('\0')) else { return DENIED };
            if op == 5 { windows::request(path, args, "", None) } else { u32::from(windows::needed(path)) }
        }
        3 => start(owner, crate::task::loader::SpawnStdio::of_caller, None).unwrap_or(0),
        4 => {
            take(owner, |_| true);
            0
        }
        _ => DENIED,
    }
}

/// The same person, but the caller belongs to a layer for foreign programs.
/// Those of root run as its Linux user there. That one is not root, so a
/// password is always necessary.
fn foreign() -> Option<Owner> {
    use crate::task::users::linux_admin;
    let session = sys_desktop_session(0);
    let (uid, ..) = scheduler::current_thread_credentials();
    let account = session as u16;
    let same = uid == account || account == 0 && uid == linux_admin::UID;
    if session == 0 || scheduler::current_sign_in() != session || !same || users::windows_setup::is_current() {
        return None;
    }
    Some(Owner {
        tid: scheduler::current_tid(),
        address_space: scheduler::current_thread_page_directory()?.as_u64(),
        uid: account,
        session,
    })
}

/// For `aos sudo`. `folder` is the one of the caller as anyOS names it.
pub(crate) fn foreign_ask(text: &[u8], folder: &str, asker: &Arc<Starter>) -> u32 {
    foreign().map_or(DENIED, |owner| ask(owner, false, text, folder, Some(asker)))
}

pub(crate) fn foreign_state() -> u32 {
    foreign().map_or(DENIED, state)
}

pub(crate) fn foreign_withdraw() {
    if let Some(owner) = foreign() {
        take(owner, |_| true);
    }
}

/// `files` are the input, output and errors of the caller.
pub(crate) fn foreign_start(stdio: SpawnStdio, files: scheduler::InheritedFiles) -> Option<u32> {
    start(foreign()?, || (stdio, None::<()>), Some(files))
}

fn ask(owner: Owner, agreed: bool, text: &[u8], cwd: &str, asker: Option<&Arc<Starter>>) -> u32 {
    if text.len() > MAX_TEXT {
        return DENIED;
    }
    let Some((program, args)) = parse(text) else { return DENIED };
    if paused(owner.uid, monotonic_ms()) {
        return LATER;
    }
    let mut folder = String::from("/");
    if program == SUDO {
        if !target_fixed(args) {
            return OPEN_PLACE;
        }
        if !cwd.starts_with('/') || cwd.len() > 512 {
            return DENIED;
        }
        folder = cwd.into();
    }
    enter(owner, agreed, Command {
        program: program.into(), args: args.into(), folder, asker: asker.cloned(),
        #[cfg(target_arch = "x86_64")]
        windows: None,
    })
}

/// Put the question of `owner` into the queue, in place of an older one.
fn enter(owner: Owner, agreed: bool, command: Command) -> u32 {
    let command = Arc::new(command);
    take(owner, |_| true);
    let mut q = QUEUE.lock();
    let (session, now) = (owner.session, monotonic_ms());
    q.slots.iter_mut().filter(|slot| slot.is_some_and(|r| !r.live(session, now))).for_each(|slot| *slot = None);
    let state = enqueue(&mut q, owner, ELEVATE, 0, NO_SUBJECT, [0; 32]);
    let Some(r) = q.slots.iter_mut().flatten().find(|r| r.owner == owner && r.action == ELEVATE) else { return state };
    if agreed { r.state = ALLOWED; }
    let (id, state) = (r.id, r.state);
    let open: [u32; 8] = q.slots.map(|slot| slot.map_or(0, |r| r.id));
    // While the queue is locked, so that the desktop never sees one without the other
    let mut commands = COMMANDS.lock();
    commands.retain(|(id, _)| open.contains(id));
    commands.push((id, command));
    state
}

fn state(owner: Owner) -> u32 {
    let now = monotonic_ms();
    QUEUE.lock().slots.iter().flatten()
        .find(|r| r.owner == owner && r.action == ELEVATE && r.live(owner.session, now))
        .map_or(DENIED, |r| r.state)
}

/// Remove the request of the caller and return its command.
fn take(owner: Owner, wanted: impl Fn(&Request) -> bool) -> Option<Arc<Command>> {
    let mut q = QUEUE.lock();
    let slot = q.slots.iter_mut().find(|slot| slot.is_some_and(|r| r.owner == owner && r.action == ELEVATE && wanted(&r)))?;
    let id = slot.take()?.id;
    let mut commands = COMMANDS.lock();
    let at = commands.iter().position(|(other, _)| *other == id)?;
    Some(commands.swap_remove(at).1)
}

/// An answer is good for one start, whether it works or not.
fn start<H>(owner: Owner, streams: impl FnOnce() -> (SpawnStdio, H), files: Option<scheduler::InheritedFiles>) -> Option<u32> {
    let now = monotonic_ms();
    let command = take(owner, |r| r.state == ALLOWED && r.live(owner.session, now))?;
    #[cfg(target_arch = "x86_64")]
    if command.windows.is_some() {
        return windows::launch(&command).map(|(tid, _)| tid);
    }
    let (stdio, _held) = streams();
    let name = command.program.rsplit('/').next()?;
    match crate::task::loader::load_as_root(&command.program, name, &command.args, &command.folder, stdio, files) {
        Ok(tid) => Some(tid),
        Err(e) => {
            crate::serial_println!("run as administrator: {} does not start: {}", command.program, e);
            None
        }
    }
}

/// For the desktop: "PROGRAM\0ARGUMENTS\0FOLDER\0ACCOUNT\0ASKER\0", or 0 if it does
/// not fit. Only that account can confirm. It is empty if any administrator can.
pub(super) fn shown(id: u32, owner: u16, ptr: u64) -> u32 {
    let mut name = [0u8; 32];
    let n = if is_administrator(owner) { users::get_username(owner, &mut name) as usize } else { 0 };
    let account = core::str::from_utf8(name.get(..n).unwrap_or(&[])).unwrap_or("");
    let Some(command) = COMMANDS.lock().iter().find(|(other, _)| *other == id).map(|(_, c)| Arc::clone(c)) else { return 0 };
    // Name and place in two lines
    let asker = command.asker.as_ref().map(|starter| starter.question()).unwrap_or_default();
    let mut text = Vec::new();
    let folder = command.folder.clone();
    // The program is a Windows path then, so the folder is shown as one too.
    #[cfg(target_arch = "x86_64")]
    let folder = if command.windows.is_some() { crate::syscall::windows::native_to_dos_path(&folder) } else { folder };
    for part in [command.program.as_str(), &command.args, &folder, account, &asker] {
        text.extend_from_slice(part.as_bytes());
        text.push(0);
    }
    if copy_to_user_bytes(ptr, &text, SHOWN) { text.len() as u32 } else { 0 }
}

/// The foreign program behind a request
pub(super) fn starter(id: u32) -> Option<Arc<Starter>> {
    COMMANDS.lock().iter().find(|(other, _)| *other == id)?.1.asker.clone()
}

/// The room that the desktop has for it
pub(super) const SHOWN: usize = MAX_TEXT + 1024;

#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    ctx.expect_true(parse(b"/System/bin/sudo\0sudo ls -l") == Some((SUDO, "sudo ls -l")), "a program of the list");
    for (text, why) in [
        (&b"/System/bin/sh\0sh"[..], "any other program"), (b"/System/bin/../bin/sudo\0", "another spelling"),
        (b"/system/bin/sudo\0sudo", "another case"), (b"/System/bin/sudo", "no arguments"),
        (b"/System/bin/sudo\0sudo ls\0-l", "text after the end"), (b"/System/bin/sudo\0\xff", "no text"),
    ] {
        ctx.expect_true(parse(text).is_none(), why);
    }
    ctx.expect_true(target("sudo /System/bin/rm -r a") == Some("/System/bin/rm")
        && target("sudo \"/Applications/A B.app/A\" x") == Some("/Applications/A B.app/A"), "the program behind sudo");
    for args in ["sudo rm a", "sudo", "sudo  /System/bin/rm", "sudo \"/System/bin/rm\"x", "sudo /System/bin/r'm'", "rm /System/bin/rm"] {
        ctx.expect_true(target(args).is_none(), args);
    }
    // The tests of this group run without the files of the system.
    ctx.expect_true(!target_fixed("sudo /System/bin/missing") && !target_fixed("sudo /Users/a/rm") && !target_fixed("sudo /System/bin/../../Users/a/rm"),
        "only programs that administrators change");
    ctx.expect_true(accepts(1000, true, 1000) && !accepts(1000, true, 1001) && !accepts(1000, true, 0),
        "an administrator confirms as itself");
    ctx.expect_true(accepts(1001, false, 1000), "for an ordinary account an administrator confirms");
    ctx.expect_true(pause(2) == 0 && pause(3) == 30_000 && pause(5) == 30_000 && pause(6) == 60_000 && pause(u32::MAX) == 960_000,
        "wrong passwords make the pause longer");
    let nobody = 64_999;
    let now = monotonic_ms();
    (0..2).for_each(|_| answered(nobody, false));
    let two = paused(nobody, now);
    answered(nobody, false);
    let three = paused(nobody, monotonic_ms());
    let other = paused(nobody - 1, monotonic_ms());
    answered(nobody, true);
    ctx.expect_true(!two && three && !other && !paused(nobody, monotonic_ms()), "the pause is that of one account and ends with the right one");
    ctx.expect_true(scope(ELEVATE) == 0 && dispatch(1, ELEVATE, 0) == 0, "the other calls do not know the action");
    ctx.expect_true(sys_run_as_admin(1, 0, 10) == DENIED && sys_run_as_admin(3, 0, 0) == 0, "nobody at the computer, no request");
    #[cfg(target_arch = "x86_64")]
    windows::test(ctx);
    ctx.expect_true(foreign().is_none() && foreign_state() == DENIED, "the same for foreign programs");
}
