//! A driver under development that anyOS as the guest starts with the system.
//! The guest's kernel gets it in firmware files and answers at an I/O port.
//! The other side is `kernel/src/drivers/module/host.rs`.
use alloc::{format, string::String, vec::Vec};

/// What a debugger has to learn before the guest goes on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Event {
    Libraries,
    /// The guest's kernel has failed with these registers: rax, rbx, rcx, rdx,
    /// rsi, rdi, rbp, rsp, r8 to r15, rip and rflags.
    Fault([u64; 18]),
    Panic,
    /// The test program is about to start or has gone.
    Program,
    /// The test program fails with this signal at an address, and tries the
    /// same instruction again.
    Trap { at: u64, signal: u32, frame: u64, top: u64 },
}

/// Free on the machines that AVM builds.
const PORT: u16 = 0x5a0;
/// Longest line that a guest can send.
const LINE: usize = 16 << 10;

/// A loaded driver or the test program, for the debugger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Library {
    /// The name of the file.
    pub name: String,
    pub sections: Vec<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct DriverTest {
    active: bool,
    line: Vec<u8>,
    pub libraries: Vec<Library>,
    /// Addresses of user space belong to the test program.
    pub program: bool,
    /// Its page tables while it runs.
    pub space: Option<u64>,
    /// Where it failed last, and the callers that have a frame.
    pub failure: Vec<u64>,
    /// Other places that a call may return to, the most likely first.
    pub returns: Vec<u64>,
    /// Which kernel code failed last, and its callers.
    pub crash: Vec<u64>,
    /// The machine at that moment, for a dump.
    pub state: Option<super::dump::Facts>,
    /// Something failed whose stack is not read yet. Later another processor
    /// may run, or the memory may be gone.
    pub fresh: bool,
    /// Not yet seen by the debugger.
    pub event: Option<Event>,
    pub finish: bool,
}

fn list(places: &[u64]) -> String {
    places.iter().map(|at| format!(" {at:#x}")).collect()
}

/// The same for the test program, whose code is always at the same place.
pub(super) fn program_places(stack: &[u64], returns: &[u64]) -> String {
    format!("  Program stack:{}\n  Possible callers:{}\n", list(stack), list(returns))
}

/// Two kinds of lines, which anyOS Studio reads, too.
pub(super) fn crash_places(stack: &[u64], libraries: &[Library]) -> String {
    let mut out = format!("  Call stack:{}\n", list(stack));
    for library in libraries {
        let Some(name) = library.name.strip_suffix(".mod") else { continue };
        out.push_str(&format!("  Sections of {name}:{}\n", list(&library.sections)));
    }
    out
}

/// It becomes part of an XML document.
fn plain(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// `/a/b/name.mod` is the driver `name`.
fn name(path: &str) -> Option<&str> {
    path.rsplit('/').next()?.strip_suffix(".mod").filter(|name| !name.is_empty())
}

/// GDB wants to know for every section in memory how far it was moved. A
/// program that is always at the same place was not.
fn sections(elf: &[u8]) -> Option<Vec<u64>> {
    let number = |at: usize, len: usize| -> Option<u64> {
        let bytes = elf.get(at..at.checked_add(len)?)?;
        Some(bytes.iter().rev().fold(0, |n, b| n << 8 | *b as u64))
    };
    const FIXED: u64 = 2;
    const IN_MEMORY: u64 = 2;
    if elf.get(..5)? != b"\x7fELF\x02" || number(16, 2)? != FIXED {
        return None;
    }
    let (table, size, count) = (number(40, 8)? as usize, number(58, 2)? as usize, number(60, 2)? as usize);
    let mut out = Vec::new();
    for i in 0..count {
        let at = table.checked_add(i * size)?;
        if number(at.checked_add(8)?, 8)? & IN_MEMORY != 0 {
            out.push(0);
        }
    }
    Some(out)
}

impl DriverTest {
    /// `program` is the path of the test program and its content.
    pub fn new(active: bool, program: (&str, &[u8])) -> Self {
        let name = program.0.rsplit('/').next().unwrap_or("");
        let library = sections(program.1).filter(|_| plain(name)).map(|sections| Library { name: name.into(), sections });
        Self { active, program: library.is_some(), libraries: library.into_iter().collect(), ..Self::default() }
    }

    /// Makes the guest's kernel report loaded drivers and its own crashes.
    pub fn reports() -> Vec<(&'static str, Vec<u8>)> {
        alloc::vec![
            ("opt/org.anyos/driver-development", b"1".to_vec()),
            ("opt/org.anyos/driver-port", PORT.to_le_bytes().to_vec()),
        ]
    }

    /// The driver, and the program that uses it unless that is empty.
    pub fn files(path: &str, data: Vec<u8>, program: Vec<u8>, arguments: &str) -> Vec<(&'static str, Vec<u8>)> {
        let mut files = Self::reports();
        files.push(("opt/org.anyos/driver-name", name(path).unwrap_or_default().into()));
        files.push(("opt/org.anyos/driver", data));
        if !program.is_empty() {
            files.push(("opt/org.anyos/driver-program", program));
            if !arguments.is_empty() {
                files.push(("opt/org.anyos/driver-arguments", arguments.into()));
            }
        }
        files
    }

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn owns(&self, port: u16) -> bool {
        self.active && port == PORT
    }

    pub fn read(&self) -> u32 {
        self.finish as u32
    }

    pub fn write(&mut self, byte: u8) {
        if byte != b'\n' {
            if self.line.len() < LINE {
                self.line.push(byte);
            }
            return;
        }
        let line = core::mem::take(&mut self.line);
        let Ok(line) = core::str::from_utf8(&line) else { return };
        let mut words = line.split(' ');
        let (what, Some(name)) = (words.next(), words.next()) else { return };
        let numbers = |list: &str| -> Vec<u64> {
            list.split(',').filter_map(|n| u64::from_str_radix(n, 16).ok()).collect()
        };
        self.fresh |= matches!(what, Some("fault" | "panic" | "trap"));
        match what {
            Some("fault") => return self.event = numbers(name).try_into().ok().map(Event::Fault),
            Some("panic") => return self.event = Some(Event::Panic),
            Some("run" | "end") => {
                self.space = numbers(name).first().copied().filter(|_| what == Some("run"));
                return self.event = Some(Event::Program);
            }
            Some("trap") => {
                if let [at, signal, frame, top] = numbers(name)[..] {
                    self.event = Some(Event::Trap { at, signal: signal as u32, frame, top });
                }
                return;
            }
            _ => {}
        }
        if !plain(name) {
            return;
        }
        let name = format!("{name}.mod");
        self.libraries.retain(|l| l.name != name);
        if what == Some("load") {
            let sections = numbers(words.next().unwrap_or(""));
            self.libraries.push(Library { name, sections });
        }
        self.event = Some(Event::Libraries);
    }
}

#[test]
fn the_guest_reports_its_drivers() {
    let mut test = DriverTest::new(true, ("", &[]));
    let mut send = |line: &str| {
        line.bytes().for_each(|b| test.write(b));
        (test.event.take() == Some(Event::Libraries), test.libraries.clone())
    };
    let demo = Library { name: "demo.mod".into(), sections: alloc::vec![0x1000, 0xffff_ffff_a000_0000] };
    assert_eq!(send("load demo 1000,ffffffffa0000000\n"), (true, alloc::vec![demo.clone()]));
    assert_eq!(send("load de<mo 1000\n"), (false, alloc::vec![demo.clone()]));
    assert_eq!(send("load\n\n"), (false, alloc::vec![demo]));
    assert_eq!(send("unload demo\n"), (true, alloc::vec![]));
    let mut line = String::from("fault ");
    (1..=18).for_each(|n| line.push_str(&alloc::format!("{n:016x},")));
    line.bytes().chain([b'\n']).for_each(|b| test.write(b));
    assert_eq!(test.event, Some(Event::Fault(core::array::from_fn(|i| i as u64 + 1))));
    let text = crash_places(&[0x1027, 5], &[Library { name: "demo.mod".into(), sections: alloc::vec![0x1000, 0x2000] }]);
    assert_eq!(text, "  Call stack: 0x1027 0x5\n  Sections of demo: 0x1000 0x2000\n");
    assert_eq!(name("/a/b.c/my-driver.mod"), Some("my-driver"));
    assert_eq!(name("/a/.mod"), None);
}

#[test]
fn the_guest_reports_its_program() {
    // Two section headers behind the file header, the first is not in memory.
    let mut elf = alloc::vec![0; 64 + 2 * 64];
    elf[..5].copy_from_slice(b"\x7fELF\x02");
    (elf[16], elf[40], elf[58], elf[60]) = (2, 64, 64, 2);
    elf[64 + 64 + 8] = 6;
    assert_eq!(sections(&elf[..100]), None);
    let mut test = DriverTest::new(true, ("/a/demo-test", &elf));
    assert_eq!(test.libraries, [Library { name: "demo-test".into(), sections: alloc::vec![0] }]);
    let mut send = |line: &str| {
        line.bytes().chain([b'\n']).for_each(|b| test.write(b));
        (test.event.take(), test.space)
    };
    assert_eq!(send("run 1f000"), (Some(Event::Program), Some(0x1f000)));
    assert_eq!(send("trap 401010,b,7000,6000"), (Some(Event::Trap { at: 0x401010, signal: 11, frame: 0x7000, top: 0x6000 }), Some(0x1f000)));
    assert_eq!(send("trap 401010"), (None, Some(0x1f000)));
    assert_eq!(send("end now"), (Some(Event::Program), None));
    elf[16] = 3;
    assert!(!DriverTest::new(true, ("/a/demo-test", &elf)).program);
}
