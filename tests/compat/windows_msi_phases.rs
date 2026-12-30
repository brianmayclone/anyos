// SPDX-License-Identifier: MIT
//! Host-side observation of the deferred-action pipe at each install phase.
use super::{fs, worker_exchange};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

const KEY: &str = r"Software\anyOSPhaseProbe";

#[derive(Clone, Copy)]
enum Guard {
    None,
    Early,
    Pair,
    Tied,
    Ordered,
    RemovalFirst,
    SelfGuard(Option<bool>),
    RemovalLast,
    Triple,
    TripleAssigned,
}

fn package(root: &Path, guard: Guard) -> Vec<u8> {
    let run = |program: &str, args: &[&str]| {
        let output = std::process::Command::new(program)
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{program}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout
    };
    let source = include_str!("windows_msi_payload.wxs")
        .replace("<Media ", r#"<Binary Id="Probe" SourceFile="probe.dll"/><Media "#)
        .replace("</Component>", &format!(
            r#"<RegistryValue Root="HKCU" Key="{KEY}" Name="Phase" Type="integer" Value="7"/></Component>"#
        ));
    for (name, data) in [
        ("probe.wxs", source.as_str()),
        ("hello.txt", "first"),
        ("second.txt", "second"),
        // The simulated PE host answers the worker. No DLL is executed.
        ("probe.dll", "host callback"),
    ] {
        std::fs::write(root.join(name), data).unwrap();
    }
    run("wixl", &["-o", "probe.msi", "probe.wxs"]);
    let mut sequence = run(
        "msiinfo",
        &["export", "probe.msi", "InstallExecuteSequence"],
    );
    if !sequence
        .split(|&b| b == b'\n')
        .any(|row| row.starts_with(b"CreateFolders\t"))
    {
        sequence.extend_from_slice(b"CreateFolders\t\t3700\r\n");
    }
    let mut actions = String::from(
        "Action\tType\tSource\tTarget\tExtendedType\r\ns72\ti2\tS72\tS255\tI4\r\nCustomAction\tAction\r\n",
    );
    if matches!(guard, Guard::Pair) {
        sequence.extend_from_slice(b"Prepare\t\t1002\r\nAmend\t\t1002\r\n");
        actions.push_str("Prepare\t65\tProbe\tPrepare\t\r\nAmend\t65\tProbe\tAmend\t\r\n");
    }
    if !matches!(guard, Guard::None | Guard::Pair) {
        sequence.extend_from_slice(b"Prepare\t\t31\r\n");
        actions.push_str("Prepare\t1\tProbe\tPrepare\t\r\n");
    }
    let triple = matches!(guard, Guard::Triple | Guard::TripleAssigned);
    if matches!(guard, Guard::TripleAssigned) {
        sequence.extend_from_slice(b"ClearFlag\t\t39\r\n");
        actions.push_str("ClearFlag\t51\tPrivateFlag\t[REMOVE]\t\r\n");
    }
    if !matches!(guard, Guard::None) {
        let mut add = |name: &str, condition: &str| {
            sequence.extend_from_slice(format!("{name}\t{condition}\t1501\r\n").as_bytes());
            actions.push_str(&format!("{name}\t3137\tProbe\t{name}\t\r\n"));
        };
        let removal = r#"(&Main=3 Or (!Main=3 And &Main=-1)) And REMOVE="ALL""#;
        if matches!(guard, Guard::RemovalFirst | Guard::SelfGuard(_)) {
            add("RemoveOnly", removal);
        }
        let selected = r#"(&Main=3 Or (!Main=3 And &Main=-1)) And Not REMOVE="ALL""#;
        if triple {
            add("Selected", selected);
        }
        add("Optional", if matches!(guard, Guard::SelfGuard(_)) { "Optional" } else { "PrivateFlag" });
        if triple {
            add("Unselected", &format!("Not {selected}"));
        }
        if matches!(guard, Guard::RemovalLast) {
            add("RemoveOnly", removal);
        }
    }
    if matches!(guard, Guard::Tied | Guard::Ordered) {
        let position = if matches!(guard, Guard::Tied) { 1501 } else { 1502 };
        sequence.extend_from_slice(format!("Alternate\tOtherFlag\t{position}\r\n").as_bytes());
        actions.push_str("Alternate\t3137\tProbe\tAlternate\t\r\n");
    }
    for (name, order) in [
        ("BeforeFolders", 1503),
        ("BeforeFiles", 3999),
        ("AfterFiles", 4001),
        ("AfterRegistry", 5001),
    ] {
        sequence.extend_from_slice(format!("{name}\t\t{order}\r\n").as_bytes());
        actions.push_str(&format!("{name}\t3073\tProbe\t{name}\t\r\n"));
    }
    std::fs::write(root.join("InstallExecuteSequence.idt"), sequence).unwrap();
    std::fs::write(root.join("CustomAction.idt"), actions).unwrap();
    run(
        "msibuild",
        &[
            "probe.msi",
            "-i",
            "CustomAction.idt",
            "-i",
            "InstallExecuteSequence.idt",
        ],
    );
    if triple || matches!(guard, Guard::RemovalFirst | Guard::RemovalLast | Guard::SelfGuard(_)) {
        // Import can reorder rows by string ID. Check the resulting database.
        let table = run("msiinfo", &["export", "probe.msi", "InstallExecuteSequence"]);
        let peers = std::str::from_utf8(&table).unwrap().lines()
            .filter(|line| line.ends_with("\t1501"))
            .map(|line| line.split_once('\t').unwrap().0)
            .collect::<Vec<_>>();
        let expected: &[&str] = match guard {
            Guard::RemovalFirst | Guard::SelfGuard(_) => &["RemoveOnly", "Optional"],
            Guard::RemovalLast => &["Optional", "RemoveOnly"],
            _ => &["Selected", "Optional", "Unselected"],
        };
        assert_eq!(peers, expected);
    }
    std::fs::read(root.join("probe.msi")).unwrap()
}

fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn action(name: &str) -> Vec<u8> {
    let mut packet = words(&[0x52564736, 3073, name.len() as u32, 0]);
    packet.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
    packet
}

fn publish() -> Vec<u8> {
    let mut packet = words(&[0x52564732, 1, KEY.len() as u32, 5]);
    packet.extend(
        KEY.encode_utf16()
            .chain("Phase".encode_utf16())
            .flat_map(u16::to_le_bytes),
    );
    packet.extend(words(&[4, 4, 7])); // REG_DWORD, four bytes
    packet
}

// The worker reads these replies only after consuming the entire MSI. Observe
// files before each reply so a script run entirely after staging cannot pass.
struct Host {
    dir: PathBuf,
    cancel: bool,
    step: std::rc::Rc<std::cell::Cell<usize>>,
}

impl Read for Host {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let i = self.step.get();
        let (expected, reply) = match i {
            0 => (action("BeforeFolders"), words(&[0, 1])),
            1 => (action("BeforeFiles"), words(&[0, 1])),
            2 => (
                action("AfterFiles"),
                words(&[if self.cancel { 1602 } else { 0 }, 1]),
            ),
            3 if !self.cancel => (publish(), words(&[0, 0, 0])),
            4 if !self.cancel => (action("AfterRegistry"), words(&[0, 1])),
            _ => panic!("unexpected worker request at step {i}"),
        };
        assert_eq!(fs::OUTPUT.take(), expected, "worker request {i}");
        assert_eq!(self.dir.is_dir(), i > 0);
        for (file, contents) in [("hello.txt", "first"), ("second.txt", "second")] {
            let path = self.dir.join(file);
            if i < 2 {
                assert!(!path.try_exists()?);
            } else {
                assert_eq!(std::fs::read_to_string(path)?, contents);
            }
        }
        buf.copy_from_slice(&reply);
        self.step.set(i + 1);
        Ok(reply.len())
    }
}

#[test]
#[ignore = "requires wixl, msiinfo and msibuild on PATH"]
fn deferred_actions_observe_file_and_registry_phases() {
    let root = std::env::temp_dir().join(format!("wxe-worker-phases-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let data = package(&root, Guard::None);
    let drive = root.join("drive");
    let base = drive.join("Program Files (x86)");
    let dir = base.join("MsiDemo");
    std::fs::create_dir_all(&base).unwrap();
    let previous = fs::DRIVE.replace(drive.to_str().unwrap().into());
    for cancel in [true, false] {
        let step = std::rc::Rc::new(std::cell::Cell::new(0));
        let host = Host {
            dir: dir.clone(),
            cancel,
            step: step.clone(),
        };
        let input = Cursor::new(data.clone()).chain(host);
        let status = worker_exchange(1, data.len() as u32, input, "", Vec::new());
        assert_eq!(status, words(&[if cancel { 1602 } else { 0 }]));
        assert_eq!(step.get(), if cancel { 3 } else { 5 });
        if cancel {
            assert_eq!(std::fs::read_dir(&base).unwrap().count(), 0);
        } else {
            assert!(dir.join(".wxe-msi").is_file());
            assert_eq!(
                std::fs::read_to_string(dir.join("hello.txt")).unwrap(),
                "first"
            );
        }
    }
    fs::DRIVE.set(previous);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires wixl, msiinfo and msibuild on PATH"]
fn deferred_private_guard_uses_the_immediate_snapshot() {
    check_snapshot(Guard::Early, "early");
}

#[test]
#[ignore = "requires wixl, msiinfo and msibuild on PATH"]
fn deferred_private_guard_uses_the_last_post_cost_reply() {
    check_snapshot(Guard::Pair, "pair");
}

#[test]
#[ignore = "requires wixl, msiinfo and msibuild on PATH"]
fn deferred_private_guards_keep_table_slots_but_need_distinct_positions() {
    check_snapshot(Guard::Tied, "tied");
    check_snapshot(Guard::Ordered, "ordered");
}

#[test]
#[ignore = "requires wixl, msiinfo and msibuild on PATH"]
fn deferred_removal_peer_preserves_private_guard_in_both_orders() {
    check_snapshot(Guard::RemovalFirst, "removal-first");
    check_snapshot(Guard::RemovalLast, "removal-last");
}

#[test]
#[ignore = "requires wixl, msiinfo and msibuild on PATH"]
fn deferred_triple_distinguishes_session_clear_from_replayed_assignment() {
    check_snapshot(Guard::Triple, "triple");
    check_snapshot(Guard::TripleAssigned, "assigned");
}

#[test]
#[ignore = "requires wixl, msiinfo and msibuild on PATH"]
fn deferred_self_guard_requires_a_negative_live_reply() {
    for live in [Some(false), Some(true), None] {
        check_snapshot(Guard::SelfGuard(live), "self");
    }
}

// Only the self-referencing guard uses the live reply for planning.
fn live_reply(guard: Guard) -> (u32, &'static str) {
    match guard {
        Guard::Early | Guard::RemovalFirst | Guard::Triple | Guard::SelfGuard(Some(false)) => (0, "false"),
        Guard::Pair | Guard::Tied | Guard::TripleAssigned | Guard::SelfGuard(Some(true)) => (1, "true"),
        Guard::Ordered | Guard::RemovalLast | Guard::SelfGuard(None) => (3, "unknown"),
        Guard::None => unreachable!(),
    }
}

// Check this invocation independently of the test runner's output order.
fn check_trace(guard: Guard, reply: &str, log: &[u8]) {
    let mut expected = String::new();
    if cfg!(feature = "msi-snapshot-trace") {
        let replies = if matches!(guard, Guard::Pair) { 6 } else { 1 };
        let (first, second) = match reply {
            "" => ("missing", "missing"),
            "PrivateFlag\0\0" => ("empty", "missing"),
            "PrivateFlag\0yes\0" => ("set", "missing"),
            "PrivateFlag\0yes\0OtherFlag\0\0" => ("set", "empty"),
            "PrivateFlag\0\0OtherFlag\0yes\0" => ("empty", "set"),
            "PrivateFlag\0yes\0OtherFlag\0yes\0" => ("set", "set"),
            "PrivateFlag\0\0OtherFlag\0\0" => ("empty", "empty"),
            _ => panic!("unexpected fixture reply"),
        };
        let mut line = |state: &str, position: u32, slot: u32| {
            expected.push_str(&format!(
                "[wxe-msi] snapshot replies={replies} position={position} slot={slot} override={state}"
            ));
            if state == "missing" {
                expected.push_str(" live=");
                expected.push_str(live_reply(guard).1);
            }
            expected.push('\n');
        };
        let slot = match guard {
            Guard::RemovalFirst | Guard::SelfGuard(_) | Guard::Triple | Guard::TripleAssigned => 2,
            _ => 1,
        };
        line(first, 1501, slot);
        match guard {
            Guard::Tied => line(second, 1501, 2),
            Guard::Ordered => line(second, 1502, 1),
            _ => {}
        }
        if matches!(guard, Guard::SelfGuard(Some(false))) {
            expected.push_str("[wxe-msi] inactive live pair position=1501\n");
        }
        if matches!(guard, Guard::Triple) && reply == "PrivateFlag\0\0" {
            expected.push_str("[wxe-msi] inactive replay lost=2 added=0\n");
        }
    }
    let actual = log.split_inclusive(|&byte| byte == b'\n')
        .filter(|s| s.starts_with(b"[wxe-msi] snapshot ") || s.starts_with(b"[wxe-msi] inactive "))
        .flatten().copied().collect::<Vec<_>>();
    assert_eq!(std::str::from_utf8(&actual).unwrap(), expected);
}

fn check_snapshot(guard: Guard, label: &str) {
    let root = std::env::temp_dir().join(format!("wxe-worker-{label}-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let data = package(&root, guard);
    let drive = root.join("drive");
    let base = drive.join("Program Files (x86)");
    std::fs::create_dir_all(&base).unwrap();
    let previous = fs::DRIVE.replace(drive.to_str().unwrap().into());
    // A private override alone cannot resolve a tie for receipt replay.
    // The ordered control uses the same replies and the same two DLLs.
    let cases: &[(&str, Option<&[&str]>)] = if let Guard::SelfGuard(live) = guard {
        if live == Some(false) { &[("", Some(&[]))] } else { &[("", None)] }
    } else if matches!(guard, Guard::Triple) {
        // Receipt replay lacks the session-only override.
        &[("", None), ("PrivateFlag\0\0", None), ("PrivateFlag\0yes\0", None)]
    } else if matches!(guard, Guard::TripleAssigned) {
        // The unconditional assignment follows Prepare on initial installation.
        &[
            ("", Some(&["Selected"])),
            ("PrivateFlag\0\0", Some(&["Selected"])),
            ("PrivateFlag\0yes\0", Some(&["Selected"])),
        ]
    } else if matches!(guard, Guard::Tied | Guard::Ordered) {
        &[
            ("", None),
            ("PrivateFlag\0yes\0OtherFlag\0\0", Some(&["Optional"])),
            ("PrivateFlag\0\0OtherFlag\0yes\0", Some(&["Alternate"])),
            ("PrivateFlag\0yes\0OtherFlag\0yes\0", Some(&["Optional", "Alternate"])),
            ("PrivateFlag\0\0OtherFlag\0\0", Some(&[])),
            ("PrivateFlag\0yes\0", None),
        ]
    } else {
        &[
            ("", None),
            ("PrivateFlag\0\0", Some(&[])),
            ("PrivateFlag\0yes\0", Some(&["Optional"])),
        ]
    };
    if matches!(guard, Guard::Triple | Guard::TripleAssigned) {
        let inactive = &["Optional", "Unselected"];
        let replay: &[&str] = if matches!(guard, Guard::TripleAssigned) { inactive } else { &[] };
        super::msi::worker::compare_order(&data, "PrivateFlag\0\0", inactive, replay);
    }
    for &(snapshot, ordered) in cases {
        let active = ordered.filter(|_| !matches!(guard, Guard::Tied));
        let mut reply = Vec::new();
        let mut expected = Vec::new();
        let mut immediate = |name: &str, values: &str| {
            expected.extend(words(&[0x52564735, name.len() as u32, 0]));
            expected.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
            reply.extend(words(&[0, values.encode_utf16().count() as u32]));
            reply.extend(values.encode_utf16().flat_map(u16::to_le_bytes));
        };
        if matches!(guard, Guard::Pair) {
            for name in ["ValidateProductID", "CostInitialize", "FileCost", "CostFinalize"] {
                immediate(name, "");
            }
            // Give the first callback a different state. Keeping or merging
            // that snapshot would incorrectly enable the omitted case.
            immediate("Prepare", if active.is_some_and(|calls| !calls.is_empty()) { "PrivateFlag\0\0" } else { "PrivateFlag\0yes\0" });
            immediate("Amend", snapshot);
        } else {
            immediate("Prepare", snapshot);
        }
        if cfg!(feature = "msi-snapshot-trace") || matches!(guard, Guard::SelfGuard(_)) {
            let keys: &[&str] = if matches!(guard, Guard::SelfGuard(_)) {
                &["Optional"]
            } else if matches!(guard, Guard::Tied | Guard::Ordered) {
                &["PrivateFlag", "OtherFlag"]
            } else {
                &["PrivateFlag"]
            };
            for &key in keys {
                if snapshot.split_terminator('\0').step_by(2).any(|name| name == key) {
                    continue;
                }
                expected.extend(words(&[0x5256473e, key.encode_utf16().count() as u32, 0]));
                expected.extend(key.encode_utf16().flat_map(u16::to_le_bytes));
                reply.extend(words(&[live_reply(guard).0]));
            }
        }
        if let Some(calls) = active {
            for name in calls {
                expected.extend(words(&[0x52564736, 3137, name.len() as u32, 0]));
                expected.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
                reply.extend(words(&[0, 1]));
            }
            // Cancel at the first unconditional action, before creating folders.
            expected.extend(action("BeforeFolders"));
            reply.extend(words(&[1602, 1]));
            expected.extend(words(&[1602]));
        } else {
            expected.extend(words(&[1620]));
        }
        fs::STDERR.set(Some(Vec::new()));
        let output = worker_exchange(1, data.len() as u32, Cursor::new(data.clone()), "", reply);
        check_trace(guard, snapshot, &fs::STDERR.take().unwrap());
        assert_eq!(output, expected, "private guard {snapshot:?} expects {active:?}");
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 0);
    }
    fs::DRIVE.set(previous);
    std::fs::remove_dir_all(root).unwrap();
}
