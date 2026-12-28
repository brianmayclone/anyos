//! Unit tests for the capability / permission system.
//!
//! `parse_capabilities` and `required_cap` are pure table-lookup functions —
//! no hardware, heap, or scheduler needed.

use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::task::capabilities::{
    of_bundle, of_user, parse_capabilities, required_cap, Decision, CAP_ALL, CAP_AUDIO, CAP_AUTO_GRANTED, CAP_COMPOSITOR,
    CAP_DEBUG, CAP_DEFAULT, CAP_DEVICE, CAP_DISPLAY, CAP_DLL, CAP_EVENT, CAP_FILESYSTEM,
    CAP_HYPERVISOR, CAP_MANAGE_PERMS, CAP_NETWORK, CAP_PIPE, CAP_PROCESS, CAP_SHM, CAP_SYSTEM,
    CAP_CAMERA, CAP_PRINT, CAP_SENSITIVE, CAP_THREAD,
};
use crate::task::permissions::{parse_decision, system_bundle};

pub static SUITE: TestSuite = TestSuite {
    name: "task::capabilities",
    cases: &[
        TestCase {
            name: "parse_single_cap",
            run: test_parse_single,
        },
        TestCase {
            name: "parse_multiple_caps",
            run: test_parse_multiple,
        },
        TestCase {
            name: "parse_unknown_ignored",
            run: test_parse_unknown,
        },
        TestCase {
            name: "parse_empty_string",
            run: test_parse_empty,
        },
        TestCase {
            name: "cap_all_has_all_bits",
            run: test_cap_all,
        },
        TestCase {
            name: "raw_disk_reads",
            run: test_raw_disk_reads,
        },
        TestCase {
            name: "refusal_holds",
            run: test_refusal,
        },
        TestCase {
            name: "decision_file",
            run: test_decision_file,
        },
        TestCase {
            name: "app_identifier",
            run: crate::task::app_id::test,
        },
        #[cfg(target_arch = "x86_64")]
        TestCase {
            name: "mac_program_place",
            run: crate::task::loader::test_mac_program,
        },
        TestCase {
            name: "cap_default_subset",
            run: test_cap_default,
        },
        TestCase {
            name: "cap_auto_granted_subset",
            run: test_cap_auto_granted,
        },
        TestCase {
            name: "required_cap_basic_syscalls_zero",
            run: test_basic_syscalls,
        },
        TestCase {
            name: "required_cap_fs_requires_filesystem",
            run: test_fs_requires_filesystem,
        },
        TestCase {
            name: "required_cap_network",
            run: test_net_syscalls,
        },
        TestCase {
            name: "required_cap_audio",
            run: test_audio_syscalls,
        },
        TestCase {
            name: "required_cap_display",
            run: test_display_syscalls,
        },
        TestCase {
            name: "cap_check_logic",
            run: test_cap_check_logic,
        },
    ],
};

// ── parse_capabilities ────────────────────────────────────────────────────────

fn test_parse_single(ctx: &mut TestContext) {
    ctx.expect_eq(
        parse_capabilities("filesystem"),
        CAP_FILESYSTEM,
        "filesystem",
    );
    ctx.expect_eq(parse_capabilities("network"), CAP_NETWORK, "network");
    ctx.expect_eq(parse_capabilities("print"), CAP_PRINT, "print");
    ctx.expect_eq(required_cap(crate::syscall::SYS_PRINT_RPC), CAP_PRINT, "spooler");
    ctx.expect_eq(CAP_PRINT & CAP_AUTO_GRANTED, 0, "printing requires consent");
    ctx.expect_eq(parse_capabilities("audio"), CAP_AUDIO, "audio");
    ctx.expect_eq(parse_capabilities("device"), CAP_DEVICE, "device");
    ctx.expect_eq(parse_capabilities("process"), CAP_PROCESS, "process");
    ctx.expect_eq(parse_capabilities("pipe"), CAP_PIPE, "pipe");
    ctx.expect_eq(parse_capabilities("shm"), CAP_SHM, "shm");
    ctx.expect_eq(parse_capabilities("event"), CAP_EVENT, "event");
    ctx.expect_eq(
        parse_capabilities("compositor"),
        CAP_COMPOSITOR,
        "compositor",
    );
    ctx.expect_eq(parse_capabilities("system"), CAP_SYSTEM, "system");
    ctx.expect_eq(parse_capabilities("dll"), CAP_DLL, "dll");
    ctx.expect_eq(parse_capabilities("thread"), CAP_THREAD, "thread");
    ctx.expect_eq(
        parse_capabilities("manage_perms"),
        CAP_MANAGE_PERMS,
        "manage_perms",
    );
    ctx.expect_eq(parse_capabilities("debug"), CAP_DEBUG, "debug");
}

fn test_parse_multiple(ctx: &mut TestContext) {
    let caps = parse_capabilities("filesystem,network,audio");
    ctx.expect_eq(
        caps,
        CAP_FILESYSTEM | CAP_NETWORK | CAP_AUDIO,
        "filesystem+network+audio",
    );

    let all_str = "filesystem,network,audio,display,device,process,pipe,shm,event,\
                   compositor,system,dll,thread,manage_perms,debug,hypervisor,print,camera";
    ctx.expect_eq(
        parse_capabilities(all_str),
        CAP_ALL,
        "all caps string == CAP_ALL",
    );
}

fn test_parse_unknown(ctx: &mut TestContext) {
    // Unknown capability names are silently ignored.
    ctx.expect_eq(parse_capabilities("bogus"), 0u32, "unknown == 0");
    ctx.expect_eq(
        parse_capabilities("filesystem,bogus"),
        CAP_FILESYSTEM,
        "unknown ignored",
    );
    ctx.expect_eq(parse_capabilities("FILESYSTEM"), 0u32, "case-sensitive");
}

fn test_parse_empty(ctx: &mut TestContext) {
    ctx.expect_eq(parse_capabilities(""), 0u32, "empty string == 0");
    ctx.expect_eq(parse_capabilities(","), 0u32, "comma-only == 0");
}

// ── Capability constants ──────────────────────────────────────────────────────

fn test_cap_all(ctx: &mut TestContext) {
    ctx.expect_eq(CAP_ALL, (1u32 << 18) - 1, "all capability bits");
    // Every individual cap must be a subset of CAP_ALL.
    for (name, cap) in &[
        ("filesystem", CAP_FILESYSTEM),
        ("network", CAP_NETWORK),
        ("audio", CAP_AUDIO),
        ("display", CAP_DISPLAY),
        ("device", CAP_DEVICE),
        ("process", CAP_PROCESS),
        ("pipe", CAP_PIPE),
        ("shm", CAP_SHM),
        ("event", CAP_EVENT),
        ("compositor", CAP_COMPOSITOR),
        ("system", CAP_SYSTEM),
        ("dll", CAP_DLL),
        ("thread", CAP_THREAD),
        ("manage_perms", CAP_MANAGE_PERMS),
        ("debug", CAP_DEBUG),
        ("hypervisor", CAP_HYPERVISOR),
        ("print", CAP_PRINT),
        ("camera", CAP_CAMERA),
    ] {
        ctx.expect_eq(*cap & CAP_ALL, *cap, name);
    }
}

fn test_cap_default(ctx: &mut TestContext) {
    // CAP_DEFAULT must include at least filesystem and process.
    ctx.expect_eq(
        CAP_DEFAULT & CAP_FILESYSTEM,
        CAP_FILESYSTEM,
        "default includes filesystem",
    );
    ctx.expect_eq(
        CAP_DEFAULT & CAP_PROCESS,
        CAP_PROCESS,
        "default includes process",
    );
    // Default must not include privileged caps.
    ctx.expect_eq(CAP_DEFAULT & CAP_SYSTEM, 0u32, "default excludes system");
    ctx.expect_eq(CAP_DEFAULT & CAP_DEBUG, 0u32, "default excludes debug");
    ctx.expect_eq(
        CAP_DEFAULT & CAP_MANAGE_PERMS,
        0u32,
        "default excludes manage_perms",
    );
}

fn test_cap_auto_granted(ctx: &mut TestContext) {
    // Auto-granted caps must be a subset of ALL.
    ctx.expect_eq(
        CAP_AUTO_GRANTED & !CAP_ALL,
        0u32,
        "auto_granted subset of CAP_ALL",
    );
    // DLL + thread should always be auto-granted.
    ctx.expect_eq(CAP_AUTO_GRANTED & CAP_DLL, CAP_DLL, "dll auto-granted");
    ctx.expect_eq(
        CAP_AUTO_GRANTED & CAP_THREAD,
        CAP_THREAD,
        "thread auto-granted",
    );
}

// ── required_cap ─────────────────────────────────────────────────────────────

fn test_basic_syscalls(ctx: &mut TestContext) {
    use crate::syscall;
    // Basic process-lifecycle / info syscalls require no capability (return 0).
    // NOTE: syscall numbers are NOT 0..3 — those are filesystem syscalls in this
    // ABI; the always-allowed set is named explicitly in `required_cap`.
    for n in [
        syscall::SYS_EXIT,
        syscall::SYS_GETPID,
        syscall::SYS_YIELD,
        syscall::SYS_SLEEP,
    ] {
        ctx.expect_eq(required_cap(n), 0u32, "basic syscall requires no cap");
    }
}

fn test_fs_requires_filesystem(ctx: &mut TestContext) {
    // Filesystem syscalls (open/read/write/close/readdir/stat/…) now REQUIRE
    // CAP_FILESYSTEM. CAP_FILESYSTEM is part of CAP_DEFAULT, so ordinary CLI
    // programs still get filesystem access — but capability-restricted
    // processes (and foreign ABIs without the cap) are correctly gated out.
    use crate::syscall;
    for n in [
        syscall::SYS_OPEN,
        syscall::SYS_READ,
        syscall::SYS_WRITE,
        syscall::SYS_CLOSE,
        syscall::SYS_READDIR,
        syscall::SYS_STAT,
    ] {
        ctx.expect_eq(
            required_cap(n),
            CAP_FILESYSTEM,
            "fs syscall requires CAP_FILESYSTEM",
        );
    }
}

fn test_net_syscalls(ctx: &mut TestContext) {
    use crate::syscall::*;
    for call in [SYS_TCP_LISTEN, SYS_TCP_LISTEN_LOCAL, SYS_TCP_ACCEPT, SYS_TCP_ACCEPT_NOWAIT, SYS_TCP_ACCEPT_V6] {
        ctx.expect_eq(required_cap(call), CAP_NETWORK, "a server needs the network");
    }
    let mut found = false;
    for n in 0..200u32 {
        if required_cap(n) & CAP_NETWORK != 0 {
            found = true;
            break;
        }
    }
    ctx.expect_true(found, "at least one syscall requires CAP_NETWORK");
}

fn test_audio_syscalls(ctx: &mut TestContext) {
    let mut found = false;
    for n in 0..200u32 {
        if required_cap(n) & CAP_AUDIO != 0 {
            found = true;
            break;
        }
    }
    ctx.expect_true(found, "at least one syscall requires CAP_AUDIO");
}

fn test_display_syscalls(ctx: &mut TestContext) {
    // At least one syscall must require the display/compositor capability.
    let mut found = false;
    for n in 0..200u32 {
        if required_cap(n) & CAP_COMPOSITOR != 0 {
            found = true;
            break;
        }
    }
    ctx.expect_true(found, "at least one syscall requires CAP_COMPOSITOR");
}

fn test_cap_check_logic(ctx: &mut TestContext) {
    // Simulate the kernel's capability-check pattern:
    // (thread_caps & required) == required.
    let required = CAP_FILESYSTEM | CAP_NETWORK;

    // Thread with both caps: allowed.
    let thread_caps_ok = CAP_ALL;
    ctx.expect_true(
        (thread_caps_ok & required) == required,
        "thread with all caps passes check",
    );

    // Thread with only one cap: denied.
    let thread_caps_partial = CAP_FILESYSTEM;
    ctx.expect_false(
        (thread_caps_partial & required) == required,
        "thread with only filesystem cap fails network check",
    );

    // Thread with no caps: denied.
    ctx.expect_false((0u32 & required) == required, "thread with no caps denied");
}

fn test_refusal(ctx: &mut TestContext) {
    let app = CAP_FILESYSTEM | CAP_NETWORK | CAP_AUDIO | CAP_CAMERA | CAP_DLL;
    let refused = Some(Decision { granted: CAP_FILESYSTEM, asked: Some(CAP_FILESYSTEM | CAP_NETWORK | CAP_AUDIO) });
    for privileged in [true, false] {
        let caps = of_bundle(app, refused, privileged);
        ctx.expect_eq(caps & (CAP_NETWORK | CAP_AUDIO), 0, "refused");
        ctx.expect_eq(caps & (CAP_FILESYSTEM | CAP_CAMERA | CAP_DLL), CAP_FILESYSTEM | CAP_CAMERA | CAP_DLL, "kept");
        ctx.expect_eq(of_bundle(CAP_HYPERVISOR, None, privileged) & CAP_HYPERVISOR, 0, "virtualization needs a decision");
    }
    ctx.expect_eq(of_user(CAP_ALL) & (CAP_MANAGE_PERMS | CAP_DEBUG), 0, "a bundle in a home folder manages no rights");
    for (path, system) in [
        ("/Applications/Surf.app", true),
        ("/System/finder.app", true),
        ("/Users/a/Applications/Surf.app", false),
        ("/Applications/../Users/a/Surf.app", false),
    ] {
        ctx.expect_eq(system_bundle(path), system, path);
    }
    ctx.expect_eq(of_bundle(app, None, true), app, "started by the desktop, nobody was asked");
    ctx.expect_eq(of_bundle(app, None, false) & CAP_SENSITIVE, 0, "started by another app, nobody was asked");
}

fn test_decision_file(ctx: &mut TestContext) {
    let new = parse_decision("granted=0x1\nasked=0x3\n").unwrap();
    ctx.expect_true(new == Decision { granted: CAP_FILESYSTEM, asked: Some(CAP_FILESYSTEM | CAP_NETWORK) }, "read");
    ctx.expect_true(!new.leaves_open(CAP_FILESYSTEM | CAP_NETWORK | CAP_CAMERA | CAP_DLL), "a refusal is not asked again");
    ctx.expect_true(new.leaves_open(CAP_FILESYSTEM | CAP_AUDIO), "a new right is asked");
    let old = parse_decision("granted=0x1\n").unwrap();
    ctx.expect_true(old.asked.is_none() && !old.leaves_open(CAP_FILESYSTEM) && old.leaves_open(CAP_NETWORK), "file of an earlier version");
    ctx.expect_true(parse_decision("asked=0x3").is_none() && parse_decision("granted=x").is_none(), "damaged");
}

fn test_raw_disk_reads(ctx: &mut TestContext) {
    use crate::syscall::handlers::{disc_length, open_to_all};
    ctx.expect_true(open_to_all(0, 1, None), "the first sector names the format");
    ctx.expect_false(open_to_all(0, 2, None), "nothing behind it");
    ctx.expect_false(open_to_all(1, 1, None), "nor another sector");
    ctx.expect_false(open_to_all(0, 0, None), "nor an empty request");
    let mut head = [0u8; 512];
    ctx.expect_true(disc_length(&head).is_none(), "an empty sector is no disc");
    head[0] = 1;
    head[1..6].copy_from_slice(b"CD001");
    head[80] = 100;
    ctx.expect_true(disc_length(&head).is_none(), "blocks of another size");
    head[129] = 8;
    let disc = disc_length(&head);
    ctx.expect_true(disc == Some(400), "a hundred blocks");
    ctx.expect_true(open_to_all(396, 4, disc), "the end of the disc");
    ctx.expect_false(open_to_all(397, 4, disc), "not past it");
    ctx.expect_false(open_to_all(u32::MAX, u32::MAX, disc), "nor far away");
}
