//! Windows programs that need an administrator, as with "runas".
//!
//! The question and the answers are those of `SYS_RUN_AS_ADMIN`. The program
//! may be any file of the user. So the kernel remembers a digest of its image
//! with the question, and the loader compares the bytes that it has read. The
//! program then runs with the account of approved installations, never as root.
//! Its creator can wait for it, but not control it.
use super::*;
use crate::syscall::windows::native_to_dos_path;
use crate::task::loader::windows::approval::{candidate, Approved};

/// What `Command` has for such a program
pub(super) struct Program {
    /// Where the file is
    path: String,
    approved: Approved,
    /// How its first window appears
    show: Option<u8>,
}

/// This file cannot be started so.
pub(crate) const NO_PROGRAM: u32 = 7;

/// A program of the user at this computer, with all rights of this user.
/// Sandboxes, services and threads that act for somebody do not even ask.
fn asker() -> Option<Owner> {
    let owner = Owner::current()?;
    let limits = scheduler::thread_limits(owner.tid)?;
    may_ask(&limits, owner.uid, scheduler::current_sign_in(), owner.session).then_some(owner)
}

fn may_ask(limits: &crate::task::restriction::Limits, uid: u16, sign_in: u32, session: u32) -> bool {
    uid >= 1000 && session != 0 && sign_in == session
        && limits.process.is_none() && limits.current.is_none() && limits.home.is_none()
        && limits.acting == 0 && limits.loan == 0 && limits.job == 0 && !limits.lent && !limits.command
}

/// Whether the caller can ask at all
pub(crate) fn allowed() -> bool {
    asker().is_some()
}

/// `path` as anyOS names it, `folder` empty for the one of the program.
pub(crate) fn request(path: &str, args: &str, folder: &str, show: Option<u8>) -> u32 {
    let Some(owner) = asker() else { return DENIED };
    if path.len() + args.len() + folder.len() > MAX_TEXT || args.contains('\0') {
        return NO_PROGRAM;
    }
    if paused(owner.uid, monotonic_ms()) {
        return LATER;
    }
    let found = match candidate(path) {
        Ok(found) => found,
        Err(why) => {
            crate::serial_println!("run as administrator: {}: {}", path, why);
            return NO_PROGRAM;
        }
    };
    let own = found.path.rsplit_once('/').map_or("/", |(folder, _)| folder);
    let folder = if folder.is_empty() { own } else { folder };
    let command = Command {
        program: native_to_dos_path(&found.path),
        args: args.into(),
        folder: folder.into(),
        asker: None,
        windows: Some(Program { path: found.path, approved: Approved { asker: owner.session, image: found.image }, show }),
    };
    // Asking is never an agreement, for nobody.
    enter(owner, false, command)
}

/// Whether this program does not start without an administrator
pub(super) fn needed(path: &str) -> bool {
    asker().is_some() && candidate(path).is_ok_and(|found| found.needed)
}

pub(crate) fn answer() -> u32 {
    asker().map_or(DENIED, super::state)
}

pub(crate) fn withdraw() {
    if let Some(owner) = asker() {
        take(owner, |_| true);
    }
}

/// The number of the process and, for a Windows program, a handle to it. An
/// answer is good for one start, whether it works or not.
pub(crate) fn start() -> Option<(u32, u64)> {
    let owner = asker()?;
    let now = monotonic_ms();
    let command = take(owner, |r| r.state == ALLOWED && r.live(owner.session, now))?;
    launch(&command)
}

pub(super) fn launch(command: &Command) -> Option<(u32, u64)> {
    let program = command.windows.as_ref()?;
    let started = crate::task::loader::windows::approval::start(
        &program.path, &command.args, &command.folder, program.approved, program.show,
    );
    if let Err(why) = started {
        crate::serial_println!("run as administrator: {} does not start: {}", program.path, why);
    }
    started.ok()
}

#[cfg(feature = "kunit")]
pub(super) fn test(ctx: &mut crate::kunit::TestContext) {
    use crate::task::restriction::{Limits, Restriction, ADMINISTRATORS, FULL, JOB_CHILDLESS};
    let session = 7 << 16 | 1000;
    ctx.expect_true(may_ask(&Limits::NONE, 1000, session, session), "a program of the user at the computer");
    let less = Restriction::new(ADMINISTRATORS, None, FULL);
    for (limits, why) in [
        (Limits { process: less, current: less, ..Limits::NONE }, "a sandbox"),
        (Limits { current: less, ..Limits::NONE }, "a thread with fewer rights"),
        (Limits { home: Some((900, 900)), ..Limits::NONE }, "a service that acts for the user"),
        (Limits { loan: 1, ..Limits::NONE }, "a thread during a call"),
        (Limits { acting: 2, ..Limits::NONE }, "a thread with a token"),
        (Limits { job: JOB_CHILDLESS, ..Limits::NONE }, "a program that starts no others"),
        (Limits { command: true, ..Limits::NONE }, "a program for a foreign one"),
    ] {
        ctx.expect_true(!may_ask(&limits, 1000, session, session), why);
    }
    ctx.expect_true(!may_ask(&Limits::NONE, 1000, 0, session), "a sign-in from elsewhere");
    ctx.expect_true(!may_ask(&Limits::NONE, 1000, 6 << 16 | 1000, session), "an earlier sign-in");
    ctx.expect_true(!may_ask(&Limits::NONE, 1000, 0, 0), "nobody signed in");
    ctx.expect_true(!may_ask(&Limits::NONE, 900, session, session), "the approved installation itself");
    ctx.expect_true(request("/System/bin/ls", "", "", None) == DENIED && start().is_none() && answer() == DENIED,
        "nobody at the computer, no request");

    // An answer counts once, and only for whoever has asked.
    let owner = Owner { tid: 64_001, address_space: 1, uid: 1000, session };
    let command = || Command {
        program: "C:\\a.exe".into(), args: String::new(), folder: "/".into(), asker: None,
        windows: Some(Program { path: "/missing.exe".into(), approved: Approved { asker: session, image: [0; 32] }, show: None }),
    };
    ctx.expect_true(enter(owner, false, command()) == WAIT, "it waits for an answer");
    let allowed = |r: &Request| r.state == ALLOWED;
    ctx.expect_true(take(owner, allowed).is_none(), "nothing starts before it");
    ctx.expect_true(enter(owner, true, command()) == ALLOWED, "somebody agreed");
    for other in [Owner { tid: 64_002, ..owner }, Owner { address_space: 2, ..owner }, Owner { uid: 1001, ..owner }, Owner { session: 8 << 16 | 1000, ..owner }] {
        ctx.expect_true(take(other, allowed).is_none(), "not for somebody else");
    }
    let taken = take(owner, allowed);
    ctx.expect_true(taken.as_ref().is_some_and(|c| launch(c).is_none()), "a file that is gone does not start");
    ctx.expect_true(take(owner, allowed).is_none(), "and the answer is used up");
}
