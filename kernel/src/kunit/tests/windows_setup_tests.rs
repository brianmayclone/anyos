//! The account of approved Windows installations is no administrator.
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::syscall::handlers::authorization::administrator;
use crate::task::restriction::{Caller, Restriction, ADMINISTRATORS, EVERYONE, FULL, Limits, LOW, USER};
use crate::task::users::{self, windows_setup::{available, beside_administrator, keeps, lent, may_act_for, may_name, own_private, unlimited, GID, NAME, NOBODY, UID}};

pub static SUITE: TestSuite = TestSuite {
    name: "users::windows_setup",
    cases: &[
        TestCase { name: "ordinary_account", run: ordinary_account },
        TestCase { name: "reserved", run: reserved },
        TestCase { name: "passes_on_folders", run: passes_on_folders },
        TestCase { name: "sandbox", run: sandbox },
        TestCase { name: "acts_for_callers", run: acts_for_callers },
        TestCase { name: "unknown_account", run: unknown_account },
        #[cfg(target_arch = "x86_64")]
        TestCase { name: "volatile_keys", run: volatile_keys },
        TestCase { name: "own_private_folder", run: own_private_folder },
        TestCase { name: "reads_for_asker", run: reads_for_asker },
        #[cfg(target_arch = "x86_64")]
        TestCase { name: "windows_of_asker", run: windows_of_asker },
        #[cfg(target_arch = "x86_64")]
        TestCase { name: "helper_handles", run: helper_handles },
        #[cfg(target_arch = "x86_64")]
        TestCase { name: "execution_level", run: execution_level },
    ],
};

fn ordinary_account(ctx: &mut TestContext) {
    ctx.expect_true(available(), "nobody else has the number");
    ctx.expect_true(users::lookup_gid_for_uid(UID) == GID && GID != 0, "a group of its own");
    ctx.expect_true(!users::is_member(UID, 0), "not in the group of administrators");
    ctx.expect_true(!administrator(UID, users::lookup_gid_for_uid(UID)), "no administrator");
    ctx.expect_true(administrator(0, 0), "root is one");
}

fn reserved(ctx: &mut TestContext) {
    ctx.expect_true(!users::add_user("somebody", "", UID, 1000, "", "/"), "the number is taken");
    ctx.expect_true(!users::add_user("somebody", "", 1000, GID, "", "/"), "the group is taken");
    ctx.expect_true(!users::add_user("Windows-Setup", "", 1000, 1000, "", "/"), "the name is taken");
    ctx.expect_true(!users::add_group("somebody", GID), "no second group");
    ctx.expect_true(!users::add_user("somebody", "", NOBODY, 1000, "", "/"), "nobody stays nobody");
    ctx.expect_true(!users::add_group("somebody", NOBODY), "and has no group");
    ctx.expect_true(users::lookup_uid(UID).is_none(), "nobody can sign in");
    ctx.expect_true(users::next_uid() >= 1000, "people start at 1000");
    let mut name = [0; 32];
    let len = users::get_username(UID, &mut name);
    ctx.expect_true(&name[..len] == NAME.as_bytes(), "lists show its name");
}

fn passes_on_folders(ctx: &mut TestContext) {
    ctx.expect_true(keeps(UID, 0xF11) && keeps(UID, 0xF00), "closed folders of the account");
    let shared = crate::fs::permissions::posix::encode(0o1777, true);
    ctx.expect_true(keeps(UID, shared) && !keeps(0, shared), "folders that all accounts share");
    ctx.expect_true(!keeps(UID, 0xFFF), "not an open folder");
    ctx.expect_true(!keeps(0, 0xF11) && !keeps(1000, 0xF11), "not the folders of others");
}

fn sandbox(ctx: &mut TestContext) {
    ctx.expect_true(unlimited(UID, Restriction::NONE), "the installation itself");
    ctx.expect_true(!unlimited(0, Restriction::NONE) && !unlimited(1000, Restriction::NONE), "no other account");
    for fewer in [
        // A token without the administrator is what most programs use.
        Restriction::new(ADMINISTRATORS, None, FULL),
        Restriction::new(ADMINISTRATORS | USER, None, FULL),
        Restriction::new(ADMINISTRATORS, Some(EVERYONE), FULL),
        Restriction::new(ADMINISTRATORS, None, LOW),
    ] {
        ctx.expect_true(!unlimited(UID, fewer), "a sandbox is no installer");
    }
    ctx.expect_true(lent(Restriction::NONE) == Restriction::new(ADMINISTRATORS, None, FULL), "no administrator is lent");
    let acting = Limits { current: lent(Restriction::NONE), lent: true, ..Limits::NONE };
    ctx.expect_true(acting.shown().is_none() && !acting.current.is_none(), "the token of an ordinary caller shows no limit, the kernel keeps it");
    let boxed = Limits { current: lent(Restriction::new(USER, None, LOW)), lent: true, ..Limits::NONE };
    ctx.expect_true(boxed.shown() == Restriction::new(USER, None, LOW), "that of a sandbox shows its own");
    let own = Caller { uid: UID, member: true };
    ctx.expect_true(Restriction::NONE.permits_file(own, UID, 0xF00, 15), "its own files");
    ctx.expect_true(!Restriction::NONE.permits_file(own, 0, 0xF00, 1), "not those of root");
}

fn reads_for_asker(ctx: &mut TestContext) {
    use crate::fs::permissions::reads_for_asker as reads;
    ctx.expect_true(reads(UID, 1000, || 1000), "the setup program in a private folder of whoever has asked");
    ctx.expect_true(!reads(UID, 1001, || 1000), "not the files of another user");
    ctx.expect_true(!reads(UID, 0, || 0) && !reads(UID, 1000, || 0), "a service has nobody who asked");
    ctx.expect_true(!reads(1001, 1000, || 1000), "no other account");
    let asked = Limits { asker: 1000, ..Limits::NONE };
    ctx.expect_true(asked.inherited().asker == 1000, "what the installation starts belongs to it");
    ctx.expect_true(crate::task::scheduler::current_asker() == 0, "the kernel itself has none");
}

#[cfg(target_arch = "x86_64")]
fn windows_of_asker(ctx: &mut TestContext) {
    use crate::syscall::windows::window_reached as reached; // owner of the window, caller, who has asked
    ctx.expect_true(reached(1000, 1000, 0) && reached(UID, UID, 1000), "windows of the own account");
    ctx.expect_true(reached(1000, UID, 1000), "an approved setup talks to the program that asked for it");
    ctx.expect_true(!reached(1001, UID, 1000), "not to another user");
    ctx.expect_true(!reached(1000, UID, 0) && !reached(0, UID, 0), "not without an approval");
    ctx.expect_true(!reached(UID, 1000, 0), "and nobody talks to the setup");
}

/// Handles of windows without pixels, also when all are in use.
#[cfg(target_arch = "x86_64")]
fn helper_handles(ctx: &mut TestContext) {
    use crate::syscall::windows::HelperHandles;
    let Some(mut taken) = HelperHandles::new() else { return ctx.expect_true(false, "memory for the map") };
    ctx.expect_true(taken.free_from(0) == Some(0) && taken.free_from(70) == Some(70), "the next one while it is free");
    (70..200).for_each(|n| taken.mark(n));
    ctx.expect_true(taken.free_from(70) == Some(200), "past those in use");
    ctx.expect_true(taken.free_from(0x1_0000) == Some(0), "from the start again after the last one");
    (0..0x1_0000).filter(|n| *n != 65).for_each(|n| taken.mark(n));
    ctx.expect_true([0, 64, 65, 66, 127, 0xffff].iter().all(|n| taken.free_from(*n) == Some(65)), "the only free one from everywhere");
    taken.mark(65);
    let begin = crate::syscall::handlers::sys_uptime_ms();
    ctx.expect_true((0..1000).all(|n| taken.free_from(n * 61).is_none()), "none when all are in use");
    let took = crate::syscall::handlers::sys_uptime_ms().wrapping_sub(begin);
    ctx.expect_true(took < 1000, "1000 searches of a full map in less than a second");
}

#[cfg(target_arch = "x86_64")]
fn execution_level(ctx: &mut TestContext) {
    use crate::task::loader::windows::approval::{level, setup_name, Level};
    for (xml, wanted) in [
        (r#"<requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>"#, Level::Administrator),
        ("<ms:requestedExecutionLevel\r\n uiAccess='false' level = 'highestAvailable' />", Level::Highest),
        (r#"<requestedExecutionLevel level="asInvoker"/>"#, Level::Invoker),
        (r#"<!-- <requestedExecutionLevel level="requireAdministrator"/> --><requestedExecutionLevel level="asInvoker"/>"#, Level::Invoker),
        (r#"<!-- <requestedExecutionLevel level="requireAdministrator"/> -->"#, Level::Unknown),
        (r#"<requestedExecutionLevel uiAccess="false"/><a level="requireAdministrator"/>"#, Level::Unknown),
        ("<!-- requestedExecutionLevel", Level::Unknown),
        ("requestedExecutionLevel level=", Level::Unknown),
        ("", Level::Unknown),
    ] {
        ctx.expect_true(level(xml) == wanted, xml);
    }
    ctx.expect_true(setup_name("/Users/a/Downloads/MySetup.exe") && setup_name("/Users/a/INSTALL.EXE"), "old setup programs");
    ctx.expect_true(!setup_name("/Users/a/Setup/game.exe"), "only the name of the file counts");
    ctx.expect_true(!setup_name("/System/var/wxe/drive_c/Windows/System32/update.exe"), "none of the system");
}

fn acts_for_callers(ctx: &mut TestContext) {
    ctx.expect_true(may_act_for(1000, 1000, 1), "a user who called");
    ctx.expect_true(!may_act_for(1000, 1000, 0), "nobody without a call");
    ctx.expect_true(!may_act_for(0, 0, 1) && !may_act_for(0, 1000, 1), "not root");
    ctx.expect_true(!may_act_for(1000, 0, 1), "not the group of root");
    ctx.expect_true(!may_act_for(UID, GID, 1) && !may_act_for(NOBODY, NOBODY, 1), "no account of the system");
    ctx.expect_true(may_name(0, 0, 1) && may_name(1000, 0, 1), "an administrator is only named");
    ctx.expect_true(!may_name(0, 0, 0) && !may_name(1000, 1000, 1) && !may_name(UID, GID, 1), "no other caller is");
    let service = Caller { uid: UID, member: true };
    let whole = beside_administrator(0, Restriction::NONE);
    ctx.expect_true(whole.permits_file(service, UID, 0xF00, 15) && !whole.permits_file(service, 0, 0xF00, 1), "for root those of the service");
    let low = Restriction::new(0, None, LOW);
    ctx.expect_true(!beside_administrator(0, low).permits_file(service, UID, 0xF00, 1), "not for a sandbox of root");
    let named = beside_administrator(1000, Restriction::NONE);
    ctx.expect_true(!named.permits_file(service, 0, 0xF00, 1) && !named.permits_file(service, UID, 0xF00, 1), "neither root nor the service");
    ctx.expect_true(!named.permits_file(service, UID, 0xF11, 2), "nothing of the service to change");
    // What is left to a thread whose call is over
    let own = Caller { uid: 1000, member: true };
    for right in [1, 2, 4, 8] {
        ctx.expect_true(!Restriction::NOTHING.permits_file(own, 1000, 0xFFF, right), "no right is left");
    }
    ctx.expect_true(Restriction::NOTHING.with(Restriction::NONE) == Restriction::NOTHING, "and none comes back");
}

/// Root opens its own settings first. The keys of the machine still belong to
/// installations, and nobody finds those of somebody else.
#[cfg(target_arch = "x86_64")]
fn volatile_keys(ctx: &mut TestContext) {
    use crate::syscall::windows::registry::hive;
    let mut hives = alloc::vec::Vec::new();
    let owner = |volume: &alloc::sync::Arc<crate::fs::vfs::tmpfs::Volume>| volume.node("").map(|node| node.stat().uid).ok();
    ctx.expect_true(hive(&mut hives, true, (1000, 1000), false).is_none(), "a user makes none for the machine");
    let root = hive(&mut hives, false, (0, 0), true);
    let machine = hive(&mut hives, true, (0, 0), true);
    ctx.expect_true(root.as_ref().and_then(owner) == Some(0), "the settings of root are its own");
    ctx.expect_true(machine.as_ref().and_then(owner) == Some(UID), "the machine's belong to installations");
    let again = hive(&mut hives, true, (UID, GID), true);
    let own = hive(&mut hives, false, (UID, GID), true);
    let same = |a: &Option<_>, b: &Option<_>| matches!((a, b), (Some(a), Some(b)) if alloc::sync::Arc::ptr_eq(a, b));
    ctx.expect_true(same(&machine, &again) && !same(&machine, &own) && hives.len() == 3, "one for the machine and one for each user");
}

fn unknown_account(ctx: &mut TestContext) {
    // An account that was removed must not end up in group 0.
    ctx.expect_true(users::lookup_uid(64000).is_none(), "unknown");
    ctx.expect_true(users::lookup_gid_for_uid(64000) == 64000, "a group of its own");
    ctx.expect_true(!administrator(64000, users::lookup_gid_for_uid(64000)), "no administrator");
}

fn own_private_folder(ctx: &mut TestContext) {
    ctx.expect_true(own_private(1000, true, 0xf00, false), "a private folder of the user");
    ctx.expect_true(!own_private(1000, true, 0xf00, true), "but no existing one");
    ctx.expect_true(!own_private(1000, true, 0xf11, false) && !own_private(1000, true, 0xfff, false), "and none for others");
    ctx.expect_true(!own_private(1000, false, 0xf00, false), "not from a sandbox");
    ctx.expect_true(!own_private(UID, true, 0xf00, false), "the installer has its own rule");
}
