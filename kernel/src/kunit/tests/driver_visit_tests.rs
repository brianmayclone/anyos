//! The account of a visit for drivers can do nothing but show its window.
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::syscall::{self, handlers::authorization::administrator};
use crate::task::{capabilities::*, users::{self, driver_visit::{available, capabilities, is_current, may_call, GID, NAME, UID}}};

pub static SUITE: TestSuite = TestSuite {
    name: "users::driver_visit",
    cases: &[
        TestCase { name: "ordinary_account", run: ordinary_account },
        TestCase { name: "reserved", run: reserved },
        TestCase { name: "capabilities", run: limited },
        TestCase { name: "calls", run: calls },
        TestCase { name: "closed", run: closed },
    ],
};

fn ordinary_account(ctx: &mut TestContext) {
    ctx.expect_true(users::lookup_gid_for_uid(UID) == GID && GID != 0, "a group of its own");
    ctx.expect_true(!administrator(UID, GID), "no administrator");
    ctx.expect_true(users::lookup_uid(UID).is_none(), "nobody can sign in");
}

fn reserved(ctx: &mut TestContext) {
    ctx.expect_true(!users::add_user("somebody", "", UID, 1000, "", "/"), "the number is taken");
    ctx.expect_true(!users::add_user("somebody", "", 1000, GID, "", "/"), "the group is taken");
    ctx.expect_true(!users::add_user("Driver-Visit", "", 1000, 1000, "", "/"), "the name is taken");
    ctx.expect_true(!users::add_group("somebody", GID), "no second group");
    let mut name = [0; 32];
    let len = users::get_username(UID, &mut name);
    ctx.expect_true(&name[..len] == NAME.as_bytes(), "lists show its name");
}

fn limited(ctx: &mut TestContext) {
    let caps = capabilities(CAP_ALL);
    for (right, what) in [
        (CAP_PROCESS, "starts or ends no programs"),
        (CAP_DEVICE, "reaches no devices"),
        (CAP_COMPOSITOR, "is not the desktop"),
        (CAP_DEBUG, "reads no other program"),
        (CAP_HYPERVISOR, "runs no virtual machine"),
        (CAP_MANAGE_PERMS, "gives nobody rights"),
    ] {
        ctx.expect_true(caps & right == 0, what);
    }
    ctx.expect_true(caps & CAP_NETWORK != 0 && caps & CAP_SYSTEM != 0, "network and messages of the kernel");
    ctx.expect_true(capabilities(CAP_NETWORK) == CAP_NETWORK, "nothing is added");
}

fn calls(ctx: &mut TestContext) {
    use crate::syscall::*;
    for call in [
        // Other programs, in every way there is
        SYS_FORK, SYS_EXEC, SYS_SPAWN, SYS_SPAWN_STREAMS, SYS_SPAWN_REDIRECTED, SYS_SPAWN_FILES, SYS_LXE_SPAWN, SYS_LXE_UNIX,
        SYS_WXE_SPAWN, SYS_WXE_ADOPT, SYS_AXE_SPAWN, SYS_AXE_ACTIVITY, SYS_MXE_SPAWN, SYS_DETACH, SYS_KILL, SYS_SET_PRIORITY,
        // Accounts, passwords and rights
        SYS_AUTHENTICATE, SYS_AUTHORIZE, SYS_SET_IDENTITY, SYS_CHPASSWD, SYS_ACCOUNT_RPC, SYS_ADDUSER, SYS_DELUSER,
        SYS_ADDGROUP, SYS_DELGROUP, SYS_CONFIGURE_DIRECTORY, SYS_PERM_STORE, SYS_PERM_DELETE,
        // The system
        SYS_SHUTDOWN, SYS_SETENV, SYS_SET_CRITICAL, SYS_SET_DLL_U32, SYS_SWAPON, SYS_SWAPOFF, SYS_SET_TIME, SYS_SET_HOSTNAME,
        SYS_KBD_SET_LAYOUT, SYS_REGISTER_SESSIONHOST,
        // Files and disks
        SYS_MKDIR, SYS_UNLINK, SYS_RENAME, SYS_SYMLINK, SYS_CHMOD, SYS_CHOWN, SYS_MOUNT, SYS_UMOUNT, SYS_SMB_MOUNT_PRIVATE,
        SYS_DISK_READ, SYS_DISK_WRITE, SYS_PARTITION_CREATE, SYS_PARTITION_DELETE,
        // Devices, the screen and other programs
        SYS_DEVOPEN, SYS_DEVIOCTL, SYS_I2C_READ, SYS_I2C_WRITE, SYS_CAPTURE_SCREEN, SYS_SCREEN_RECORD, SYS_CAMERA, SYS_AUDIO_CTL,
        SYS_DEBUG_ATTACH, SYS_DEBUG_READ_MEM, SYS_MAP_FRAMEBUFFER, SYS_REGISTER_COMPOSITOR, SYS_INPUT_POLL, SYS_AVM_IOCTL,
        SYS_PROTECT_CODE, u32::MAX,
    ] {
        ctx.expect_true(!may_call(call), "a call that is not on the list");
    }
    for call in [SYS_SYSINFO, SYS_DMESG, SYS_DRIVER_VISIT, SYS_TCP_CONNECT, SYS_WIFI, SYS_PIPE_OPEN, SYS_DLL_LOAD, SYS_THREAD_CREATE] {
        ctx.expect_true(may_call(call), "what its program needs");
    }
    ctx.expect_true(available() && !is_current(), "nobody has the account");
}

/// The tests run as the kernel, which is neither the desktop nor the program.
fn closed(ctx: &mut TestContext) {
    let call = |op| syscall::handlers::driver_visit::dispatch(op, 0, 0);
    ctx.expect_true(call(0) == 0, "no visit is open");
    for op in 1..=23 {
        // Which kind of driver may be tried, and the list of kept drivers, are for all.
        if matches!(op, 13 | 20) {
            continue;
        }
        ctx.expect_true(call(op) == 0, "nobody else begins, reads or ends one");
    }
}
