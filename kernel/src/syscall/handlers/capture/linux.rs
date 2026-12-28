// SPDX-License-Identifier: MIT
//! Linux programs that root starts on the desktop run as an ordinary user, so
//! their user is not the one of the desktop. The number of that user is not
//! enough: a real account can have it. The kernel therefore notes the sign-in
//! when it starts such a program. The user is still asked every time.
use super::sys_desktop_session;
use crate::task::{linux_identity::DESKTOP_USER, scheduler};

/// See `protected::system_image`.
const LXE: u32 = 4;
const LXEGUI: u32 = 21;
/// Also LXE while the App Store runs it
const STORE: u32 = 2;
/// Takes the rights of root away, see bin/lxe/linux/user.c.
const LAUNCHER: &str = "/usr/local/bin/lxe-user";
const ROOT: &str = "/System/var/lxe/rootfs";

/// The caller starts a Linux program that does not run yet.
pub(crate) fn started(tid: u32, path: &str, args: &str) {
    let session = sys_desktop_session(0);
    let (uid, image) = (scheduler::current_thread_uid(), scheduler::current_system_image());
    if launches(uid, image, path, args) {
        scheduler::set_for_administrator(tid);
    }
    if starts_for(session, uid, image, path, args) {
        scheduler::set_desktop_session(tid, session);
    }
}

fn starts_for(session: u32, uid: u16, image: u32, path: &str, args: &str) -> bool {
    session != 0 && session as u16 == 0 && image != STORE && launches(uid, image, path, args)
}

/// Whether the tools of LXE start a program of root without its rights.
fn launches(uid: u16, image: u32, path: &str, args: &str) -> bool {
    // A program with a window starts through /usr/bin/env.
    let launcher = path.strip_prefix(ROOT) == Some(LAUNCHER) || args.split(' ').any(|word| word == LAUNCHER);
    uid == 0 && matches!(image, LXE | LXEGUI | STORE) && launcher
}

/// Whether the user of this desktop can be asked for the calling thread.
pub(super) fn may_ask(session: u32) -> bool {
    belongs(session, scheduler::current_thread_uid(), scheduler::current_desktop_session())
}

fn belongs(session: u32, uid: u16, noted: u32) -> bool {
    session != 0 && (session as u16 == uid || (session as u16 == 0 && uid == DESKTOP_USER && noted == session))
}

/// What the Linux programs of root can ask for: microphone, camera and the
/// sound of the system. The screen is not one of these.
pub(super) fn for_root(cmd: u32) -> bool {
    matches!(cmd, 11..=13 | 18..=22 | super::SOUND_ASK..=super::SOUND_END)
}

/// The rules alone, no test can open a desktop or a microphone.
#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    use crate::task::linux_identity::LinuxIdentity;
    const FIRST: u32 = 7 << 16; // root has signed in
    const NEXT: u32 = 8 << 16; // and once more
    for cmd in 0..64 {
        let expected = matches!(cmd, 11..=13 | 18..=22 | 29..=31);
        ctx.expect_true(for_root(cmd) == expected, "root may ask for microphone, camera and sound, not for the screen");
    }
    let gui = "DISPLAY=127.0.0.1:1 /usr/local/bin/lxe-user /usr/bin/obs";
    let direct = "/System/var/lxe/rootfs/usr/local/bin/lxe-user";
    let env = "/System/var/lxe/rootfs/usr/bin/env";
    for (right, session, uid, image, path, args, name) in [
        (true, FIRST, 0, LXEGUI, env, gui, "a program with a window"),
        (true, FIRST, 0, LXE, direct, "/usr/bin/arecord", "a command"),
        (false, FIRST, 0, 0, direct, "/usr/bin/arecord", "not from another program of root"),
        (false, FIRST, 0, LXE, env, "/usr/bin/arecord", "not without the launcher"),
        (false, FIRST, 0, LXE, env, "/tmp/usr/local/bin/lxe-user", "not another file of that name"),
        (false, FIRST, 1000, LXE, direct, "", "not from an account"),
        (false, FIRST | 1000, 0, LXE, direct, "", "not while an account is signed in"),
        (false, 0, 0, LXE, direct, "", "not without a desktop"),
    ] {
        ctx.expect_true(starts_for(session, uid, image, path, args) == right, name);
    }
    for (right, session, uid, noted, name) in [
        (true, FIRST, DESKTOP_USER, FIRST, "the program of root is asked for"),
        (false, FIRST, DESKTOP_USER, 0, "not without the note"),
        (false, FIRST, 1000, FIRST, "a real account 1000 is not"),
        (false, NEXT, DESKTOP_USER, FIRST, "not after signing in again"),
        (false, 0, DESKTOP_USER, 0, "not without a desktop"),
        (false, FIRST, 1001, FIRST, "not as another user"),
        (false, FIRST | 1001, DESKTOP_USER, FIRST, "not on the desktop of an account"),
        (true, FIRST | 1001, 1001, 0, "programs of the account itself"),
        (true, FIRST, 0, 0, "programs of root itself"),
    ] {
        ctx.expect_true(belongs(session, uid, noted) == right, name);
    }
    let mut program = LinuxIdentity::initial();
    program.set_desktop_session(FIRST);
    program.uid_transition([0; 3], [DESKTOP_USER; 3]);
    program.exec();
    ctx.expect_true(program.forked().desktop_session() == FIRST, "kept without the rights of root, by exec and children");
    ctx.expect_true(program.nest(DESKTOP_USER, DESKTOP_USER).is_some_and(|c| c.desktop_session() == 0), "not in a container");
    program.uid_transition([DESKTOP_USER; 3], [DESKTOP_USER, 1001, DESKTOP_USER]);
    ctx.expect_true(program.desktop_session() == 0, "gone with another user");
    program.uid_transition([DESKTOP_USER, 1001, DESKTOP_USER], [DESKTOP_USER; 3]);
    ctx.expect_true(program.desktop_session() == 0, "and does not return");
}
