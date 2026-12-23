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
}

/// Free on the machines that AVM builds.
const PORT: u16 = 0x5a0;
/// Longest line that a guest can send.
const LINE: usize = 16 << 10;

/// A loaded driver, for the debugger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Library {
    pub name: String,
    pub sections: Vec<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct DriverTest {
    active: bool,
    line: Vec<u8>,
    pub libraries: Vec<Library>,
    /// Not yet seen by the debugger.
    pub event: Option<Event>,
    pub finish: bool,
}

/// Two kinds of lines, which anyCode reads, too.
pub(super) fn crash_places(stack: &[u64], libraries: &[Library]) -> String {
    let list = |places: &[u64]| places.iter().map(|at| format!(" {at:#x}")).collect::<String>();
    let mut out = format!("  Call stack:{}\n", list(stack));
    for library in libraries {
        out.push_str(&format!("  Sections of {}:{}\n", library.name, list(&library.sections)));
    }
    out
}

/// `/a/b/name.mod` is the driver `name`.
fn name(path: &str) -> Option<&str> {
    path.rsplit('/').next()?.strip_suffix(".mod").filter(|name| !name.is_empty())
}

impl DriverTest {
    pub fn new(active: bool) -> Self {
        Self { active, ..Self::default() }
    }

    /// Makes the guest's kernel report loaded drivers and its own crashes.
    pub fn reports() -> Vec<(&'static str, Vec<u8>)> {
        alloc::vec![
            ("opt/org.anyos/driver-development", b"1".to_vec()),
            ("opt/org.anyos/driver-port", PORT.to_le_bytes().to_vec()),
        ]
    }

    /// The driver, and the program that uses it unless that is empty.
    pub fn files(path: &str, data: Vec<u8>, program: Vec<u8>) -> Vec<(&'static str, Vec<u8>)> {
        let mut files = Self::reports();
        files.push(("opt/org.anyos/driver-name", name(path).unwrap_or_default().into()));
        files.push(("opt/org.anyos/driver", data));
        if !program.is_empty() {
            files.push(("opt/org.anyos/driver-program", program));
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
        match what {
            Some("fault") => return self.event = numbers(name).try_into().ok().map(Event::Fault),
            Some("panic") => return self.event = Some(Event::Panic),
            _ => {}
        }
        // It becomes part of an XML document.
        if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return;
        }
        self.libraries.retain(|l| l.name != name);
        if what == Some("load") {
            let sections = numbers(words.next().unwrap_or(""));
            self.libraries.push(Library { name: name.into(), sections });
        }
        self.event = Some(Event::Libraries);
    }
}

#[test]
fn the_guest_reports_its_drivers() {
    let mut test = DriverTest::new(true);
    let mut send = |line: &str| {
        line.bytes().for_each(|b| test.write(b));
        (test.event.take() == Some(Event::Libraries), test.libraries.clone())
    };
    let demo = Library { name: "demo".into(), sections: alloc::vec![0x1000, 0xffff_ffff_a000_0000] };
    assert_eq!(send("load demo 1000,ffffffffa0000000\n"), (true, alloc::vec![demo.clone()]));
    assert_eq!(send("load de<mo 1000\n"), (false, alloc::vec![demo.clone()]));
    assert_eq!(send("load\n\n"), (false, alloc::vec![demo]));
    assert_eq!(send("unload demo\n"), (true, alloc::vec![]));
    let mut line = String::from("fault ");
    (1..=18).for_each(|n| line.push_str(&alloc::format!("{n:016x},")));
    line.bytes().chain([b'\n']).for_each(|b| test.write(b));
    assert_eq!(test.event, Some(Event::Fault(core::array::from_fn(|i| i as u64 + 1))));
    let text = crash_places(&[0x1027, 5], &[Library { name: "demo".into(), sections: alloc::vec![0x1000, 0x2000] }]);
    assert_eq!(text, "  Call stack: 0x1027 0x5\n  Sections of demo: 0x1000 0x2000\n");
    assert_eq!(name("/a/b.c/my-driver.mod"), Some("my-driver"));
    assert_eq!(name("/a/.mod"), None);
}
