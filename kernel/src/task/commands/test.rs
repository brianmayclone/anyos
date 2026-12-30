// SPDX-License-Identifier: MIT
use super::*;
use crate::kunit::TestContext;
use crate::task::restriction::{Restriction, ADMINISTRATORS, EVERYONE, LOW};

pub(crate) fn who(ctx: &mut TestContext) {
    let caller = |uid| Caller { uid, limited: false, locked: false };
    let session = |uid: u16| 7 << 16 | uid as u32;
    let fine = |account, uid| belongs(account, session(account), session(account), &caller(uid));
    ctx.expect_true(fine(1001, 1001), "an account");
    ctx.expect_true(fine(0, 0) && fine(0, users::linux_admin::UID), "root and its Linux programs");
    ctx.expect_false(fine(1001, 1002), "a program that became another user");
    ctx.expect_false(fine(1001, 0), "a program that became root");
    ctx.expect_false(fine(1001, users::linux_admin::UID), "the Linux programs of root under another account");
    ctx.expect_false(fine(900, 900) || fine(users::linux_admin::UID, users::linux_admin::UID), "numbers that are no person");
    ctx.expect_false(belongs(1001, session(1001), session(1002), &caller(1001)), "another user is at the desktop");
    ctx.expect_false(belongs(1001, session(1001), 8 << 16 | 1001, &caller(1001)), "a later sign-in");
    ctx.expect_false(belongs(1001, 0, 0, &caller(1001)) || belongs(1001, 0, session(1001), &caller(1001)), "nobody was signed in");
    for (limited, locked) in [(true, false), (false, true)] {
        let caller = Caller { uid: 1001, limited, locked };
        ctx.expect_false(belongs(1001, session(1001), session(1001), &caller), "a sandbox");
    }

    ctx.expect_true(users::linux_name::check(), "the name in Linux programs");
    ctx.expect_true(identity(0, 0) == (users::linux_admin::UID, users::linux_admin::GID), "never root");
    ctx.expect_true(identity(1001, 0) == (1001, 1001), "not in the group of the administrators");
    ctx.expect_true(identity(1002, 1002) == (1002, 1002), "an ordinary account stays as it is");
}

pub(crate) fn rights(ctx: &mut TestContext) {
    use crate::fs::permissions::{PERM_MODIFY, PERM_READ};
    use crate::task::{capabilities::*, restriction::Caller};
    let own = limits(Limits::NONE);
    ctx.expect_true(own.command && own.process.denies(ADMINISTRATORS) && own.current.denies(ADMINISTRATORS), "an ordinary user");
    ctx.expect_true(own.inherited().command, "for all that it starts");
    let mut kept = own;
    kept.replace(Limits::NONE);
    ctx.expect_true(kept.command, "and for good");
    let low = Limits { process: Restriction::new(0, None, LOW), ..Limits::NONE };
    ctx.expect_true(limits(low).process == low.process.with(own.process), "never more than before");

    ctx.expect_true(capabilities(CAP_ALL) & CAP_OF_THE_SYSTEM == 0, "no rights over the computer");
    ctx.expect_true(capabilities(0) & CAP_AUTO_GRANTED == CAP_AUTO_GRANTED, "those that every program has");
    use crate::syscall::*;
    for call in [SYS_SYSINFO, SYS_DMESG, SYS_LISTENV, SYS_SETENV] {
        ctx.expect_true(may_call(call, &own) && may_call(call, &own.inherited()), "may ask about the computer");
        ctx.expect_false(may_call(call, &Limits::NONE), "only for commands");
        let sandbox = Limits { current: Restriction::new(EVERYONE, None, LOW), ..own };
        ctx.expect_false(may_call(call, &sandbox), "a sandbox stays one");
    }
    for call in [SYS_SHUTDOWN, SYS_SWAPON, SYS_SWAPOFF, SYS_SET_CRITICAL, SYS_SET_DLL_U32, SYS_KBD_SET_LAYOUT, SYS_ADDUSER, SYS_DELUSER] {
        ctx.expect_false(may_call(call, &own), "changes nothing for others");
        ctx.expect_true(required_cap(call) & capabilities(CAP_ALL) == 0, "and the capability is gone too");
    }

    let user = Caller { uid: 1001, member: false };
    let may = |owner, mode, needed| own.current.permits_file(user, owner, mode, needed);
    ctx.expect_true(may(1001, 0xF00, PERM_MODIFY) && may(0, 0xF11, PERM_READ), "own files, and what all may read");
    ctx.expect_false(may(0, 0xF11, PERM_MODIFY) || may(1002, 0xF00, PERM_READ), "nothing else");
    let root = Caller { uid: 0, member: false };
    ctx.expect_false(own.current.permits_file(root, 1002, 0xF00, PERM_READ), "the number 0 alone is worth nothing");
}

pub(crate) fn words(ctx: &mut TestContext) {
    let line = |words: &[&str]| command_line(&words.iter().map(|word| String::from(*word)).collect::<Vec<_>>());
    ctx.expect_true(line(&["sysinfo", "--power"]) == "sysinfo --power", "plain words");
    ctx.expect_true(line(&["echo", "a b", "", "$HOME;x"]) == "echo 'a b' '' '$HOME;x'", "nothing is for a shell");
    ctx.expect_true(line(&["echo", "it's"]) == "echo 'it'\"'\"'s'", "a quote");
    ctx.expect_true(line(&["echo", "\\", "ü\n"]) == "echo '\\' 'ü\n'", "a backslash and a new line");

    let is = |loaded: &str, args: &[&str], name: &str, rest: &[&str]| {
        let args: Vec<String> = args.iter().map(|word| String::from(*word)).collect();
        let (program, left) = linux_program(&alloc::format!("{LINUX}{loaded}"), &args);
        program == alloc::format!("{LINUX}{name}") && left.iter().map(|word| word.as_str()).eq(rest.iter().copied())
    };
    const USER: &str = "/usr/local/bin/lxe-user";
    const ENV: &str = "/usr/bin/env";
    const EVIL: &str = "/home/lxe-1001/x";
    ctx.expect_true(is(USER, &["/bin/bash"], "/bin/bash", &[]), "behind the launcher");
    ctx.expect_true(is(USER, &["/bin/bash", "-c", "evil x"], "/bin/bash", &["-c", "evil x"]), "its arguments count");
    ctx.expect_true(is(USER, &["bash"], USER, &["bash"]), "no path, no program");
    ctx.expect_true(is(ENV, &["A=1", "B=", USER, "/usr/bin/gimp", "a"], "/usr/bin/gimp", &["a"]), "a program with a window");
    ctx.expect_true(is("/bin/bash", &["evil"], "/bin/bash", &["evil"]), "the first argument counts as well");
    for (loaded, args) in [
        (EVIL, &[USER, "/bin/bash"][..]),
        (EVIL, &["A=1", USER, "/bin/bash"]),
        ("/home/lxe-1001/usr/bin/env", &[USER, "/bin/bash"]),
        (ENV, &[EVIL, USER, "/bin/bash"]),
        (ENV, &["-S", USER, "/bin/bash"]),
        (ENV, &["--chdir=/home", USER, "/bin/bash"]),
        (ENV, &["=1", USER, "/bin/bash"]),
        (ENV, &["/home/lxe-1001/usr/local/bin/lxe-user", "/bin/bash"]),
    ] {
        ctx.expect_true(is(loaded, args, loaded, args), "the launcher is only a word there");
    }

    let lasting = |program: &str, words: &[&str]| {
        let words: Vec<String> = words.iter().map(|word| String::from(*word)).collect();
        super::lasting(program, &words, |path| path == "/System/var/lxe/rootfs/usr/share/a" || path == "/System/share/a")
    };
    const TOOL: &str = "/System/var/lxe/rootfs/usr/bin/tool";
    ctx.expect_true(lasting(TOOL, &[]) && lasting(TOOL, &["-v", "--no-color", "/usr/share/a", "--from=/usr/share/a"]), "always the same");
    ctx.expect_true(lasting("/Applications/Tool.app/Contents/MacOS/Tool", &["/System/share/a"]), "the same for macOS");
    for word in ["/home/lxe-1001/x.sh", "main.py", "-fx.py", "-I/tmp", "--from=x", "--from=/tmp/x", "from=/usr/share/a", "", "word", "--a/b", "/usr/share/../../tmp/x"] {
        ctx.expect_false(lasting(TOOL, &[word]), word);
    }
    for name in ["bash", "sh", "python3.13", "perl5.38-x86_64-linux-gnu", "node", "lua5.4", "busybox", "xterm", "gnome-terminal", "zsh-static", "kitty", "foot", "vim.basic", "ipython3", "pypy3.11", "Rscript"] {
        ctx.expect_false(lasting(&alloc::format!("{LINUX}/usr/bin/{name}"), &[]), name);
    }
    ctx.expect_false(lasting("/System/var/lxe/rootfs/home/lxe-1001/tool", &[]), "a program that others can change");

    ctx.expect_true(file_in("/a") == Some("/a") && file_in("--b=/a") == Some("/a") && file_in("--b").is_none() && file_in("-b").is_none(), "files among the arguments");

    let long = "n".repeat(200);
    let asked = question(&alloc::format!("/Users/a/{long}"));
    ctx.expect_true(asked.ends_with("…\n/Users/a/") && asked.len() < 127, "a long name does not hide the place");
    let asked = question(&alloc::format!("/Users/{long}/tool"));
    ctx.expect_true(asked.starts_with("tool\n/Users/n") && asked.ends_with('…') && asked.len() < 127, "a long place says so");
    ctx.expect_true(question("/Users/a/Firefox\nLinux /usr/bin") .matches('\n').count() == 1, "a new line in a name is none");
    ctx.expect_true(question("/System/bin/ls") == "ls\n", "no place for what administrators have installed");

    let lasts = |path: &str| vfs::linux_software(&alloc::format!("{LINUX}{path}"));
    ctx.expect_true(lasts("/bin/bash") && lasts("/usr/bin/node") && lasts("/opt/tool/run"), "only administrators change it");
    ctx.expect_false(lasts("/home/lxe-1001/.local/bin/claude") || lasts("/tmp/bash") || lasts("/usr/../home/a"), "a user could change it");
}

extern "C" fn wait_long() {
    loop {
        scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(60_000));
    }
}

/// Ctrl+C has to end a command that waits, not only one that runs.
pub(crate) fn signals(ctx: &mut TestContext) {
    let call = |op, a, b| crate::syscall::handlers::commands::dispatch(op, a, b, || String::from("/"));
    ctx.expect_true(call(0, 0, 0) == Err(13) && call(7, 0, 0) == Err(22) && call(4, 0, 32).is_err(), "no foreign program, and no such operation");
    let tid = scheduler::spawn(wait_long, 100, "kunit/command");
    scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(50));
    ctx.expect_true(call(1, tid as u64, 2) == Err(3) && call(3, tid as u64, 0) == Err(3), "not a command of this program");
    ctx.expect_false(scheduler::end_by_signal(tid, 17), "the end of a child ends nobody");
    ctx.expect_true(scheduler::end_by_signal(tid, 2), "Ctrl+C");
    let code = scheduler::waitpid(tid);
    ctx.expect_true(code == 130, "the shell sees which signal it was");
}
