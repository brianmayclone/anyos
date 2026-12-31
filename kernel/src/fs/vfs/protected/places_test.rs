//! Who changes the folders of the system: root, and the kernel for its own work.
use super::{change, mount, new_folder, replace};
use crate::task::scheduler;

const SYSTEM: [&str; 15] = [
    "/Libraries", "/boot", "/Applications", "/System/sbin/fdisk", "/System/env", "/System/users/group",
    "/System/bin/ls", "/system/BIN/new", "/System/users/passwd", "/System/etc/svc/logd", "/System/settings/introduction",
    "/System/settings/../bin/ls", "/Libraries/libfont.so", "/boot/System/kernel.bin", "/Applications/Terminal.app/Terminal",
];

pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    let tid = scheduler::current_tid();
    let (uid, gid, _) = scheduler::current_thread_credentials();
    let open = |path: &str| [change(path).is_ok(), replace(path).is_ok(), new_folder(path).is_ok(), mount(path).is_ok()];
    for (user, group, who) in [(0, 0, "root"), (1000, 0, "an administrator"), (1000, 1000, "an ordinary account")] {
        scheduler::set_thread_identity(tid, user, group);
        let root = user == 0;
        let system = SYSTEM.iter().all(|path| open(path) == [root; 4]);
        // Nobody moves the folder around the registry, not even root.
        let system = system && open("/System") == [false, false, root, root];
        let inside = {
            let _internal = super::super::enter::Internal::begin();
            change("/System/users/passwd").is_ok() == (group == 0)
        };
        let manages = ["/System/settings/language.conf", "/System/settings/timezone.conf", "/System/settings/network-time.conf"]
            .iter().all(|path| change(path).is_ok() == (group == 0));
        let applications = ["/Applications/Paint.app/Info.conf", "/Applications/A.app", "/Library/Fonts/a"]
            .iter().all(|path| change(path).is_ok() == root && replace(path).is_ok() == root);
        let drive = |path: &str| change(&alloc::format!("/System/var/wxe/drive_c/{path}")).is_ok();
        let shared = ["Windows/explorer.exe", "Windows/Fonts/a", "Windows/new", "ProgramData", "Users/Default"].iter().all(|path| drive(path) == (group == 0))
            && change("/System/var/new").is_ok() == root && change("/System/var/wxe/new").is_ok() == (group == 0);
        let open_drive = ["Tools", "Windows/Temp/a", "ProgramData/Maker/a", "Program Files/Game/a", "Users/Public/Documents/a"].iter().all(|path| drive(path));
        let own = change("/Users/a/x").is_ok() && change("/tmp/x").is_ok() && change("/System/shared/x").is_ok();
        scheduler::set_thread_identity(tid, uid, gid);
        ctx.expect_true(system, who);
        ctx.expect_true(inside, "the kernel for its own work");
        ctx.expect_true(manages, "what an administrator changes without a question");
        ctx.expect_true(applications, "applications of all accounts");
        ctx.expect_true(shared, "folders of Windows that all accounts share");
        ctx.expect_true(open_drive, "what every account may add to drive C:");
        ctx.expect_true(own, "places of the users");
    }
}
