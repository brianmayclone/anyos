//! What the test machine says about a crash.
use alloc::string::String;
use alloc::vec::Vec;

use super::profile::Place;

/// What `avm driver` and `avm kernel` write when the test system has crashed.
#[derive(Debug, PartialEq)]
pub struct Crash {
    /// The code that ran, and its callers from the inside to the outside.
    pub stack: Vec<u64>,
    /// Where calls may return to that left no trace in the stack.
    pub returns: Vec<u64>,
    /// Where the sections of the driver were. Empty for a kernel.
    pub sections: Vec<u64>,
    pub null_pointer: bool,
    /// Not the system has crashed, but the program that tests the driver.
    pub program: bool,
    /// Why the kernel or the test program gave up by itself.
    pub panic: Option<String>,
}

pub const MESSAGE: &str = "The test system crashed.";
pub const PROGRAM_MESSAGE: &str = "The test program ended by signal";
pub const KERNEL_MESSAGE: &str = "The kernel crashed.";

/// `driver` is the name of the driver under test, None for a kernel.
pub fn parse(output: &str, driver: Option<&str>) -> Option<Crash> {
    let numbers = |list: &str| -> Vec<u64> {
        list.split(' ').filter_map(|n| u64::from_str_radix(n.trim().strip_prefix("0x")?, 16).ok()).collect()
    };
    if driver.is_some() && !output.contains(MESSAGE) {
        let stack = numbers(output.lines().rev().find_map(|l| l.strip_prefix("  Program stack:"))?);
        let returns = output.lines().rev().find_map(|l| l.strip_prefix("  Possible callers:")).map(numbers).unwrap_or_default();
        return Some(Crash { stack, returns, sections: Vec::new(), null_pointer: false, program: true, panic: assertion(output) });
    }
    let report = match driver {
        Some(_) => &output[output.rfind(MESSAGE)?..],
        None => output.rfind(KERNEL_MESSAGE).map(|_| output)?,
    };
    let stack = report.lines().find_map(|l| l.strip_prefix("  Call stack:")).map(numbers)?;
    let sections = match driver {
        Some(name) => {
            let own = |l: &str| l.strip_prefix("  Sections of ")?.strip_prefix(name)?.strip_prefix(':').map(numbers);
            report.lines().find_map(own)?
        }
        None => Vec::new(),
    };
    // "panicked at FILE:LINE:COLUMN:", and the reason in the next line
    let mut lines = report.lines().skip_while(|l| !l.contains("=== KERNEL PANIC")).skip(1);
    let panic = lines.next().filter(|l| l.contains("panicked at ")).and_then(|_| lines.next());
    let null_pointer = report.contains("A null pointer was used");
    Some(Crash { stack, returns: Vec::new(), sections, null_pointer, program: false, panic: panic.map(|p| String::from(p.trim())) })
}

/// "demo-test: test/test.c:9: main: Assertion `a == b' failed."
fn assertion(output: &str) -> Option<String> {
    let line = output.lines().rev().find(|l| l.contains(": Assertion `") && l.trim_end().ends_with("' failed."))?;
    Some(line[line.find(": Assertion `")? + 2..].trim_end().into())
}

/// The part of the call stack that belongs to the project, without what Rust
/// does to report a panic and without its libraries.
pub fn own(found: Vec<Place>) -> Vec<Place> {
    let machinery = found.iter().rposition(|p| p.function.contains("panicking::")).map_or(0, |i| i + 1);
    let foreign = |p: &Place| p.file.contains("/library/") || p.file.contains("/registry/");
    found.into_iter().skip(machinery).filter(|p| p.line > 0 && !foreign(p)).collect()
}

impl Crash {
    /// The address to look up for each entry. A caller goes on behind the
    /// call, and that can already belong to the next line.
    pub fn places(&self) -> impl Iterator<Item = u64> + '_ {
        self.stack.iter().enumerate().map(|(i, at)| if i == 0 { *at } else { at.saturating_sub(1) })
    }
}

#[test]
fn a_crash_report_is_read() {
    let text = "[1] x\nerror: The test system crashed.\n  In the driver: demo + 0x27\nPage Fault\n\
                \x20 A null pointer was used, 8 bytes from its start.\n\
                \x20 Call stack: 0x1027 0x1100 0x9000\n  Sections of demo-2: 0x1\n  Sections of demo: 0x1000 0x2000\n";
    let crash = parse(text, Some("demo")).unwrap();
    assert_eq!(crash.stack, [0x1027, 0x1100, 0x9000]);
    assert_eq!(crash.sections, [0x1000, 0x2000]);
    assert!(crash.null_pointer);
    assert_eq!(crash.places().collect::<Vec<_>>(), [0x1027, 0x10ff, 0x8fff]);
    assert_eq!(parse("error: The test system crashed.\n", Some("demo")), None);
    assert_eq!(parse(text, Some("other")), None);
}

#[test]
fn a_crash_of_the_test_program_is_read() {
    let text = "error: The test program ended by signal 11.\nThe driver was unloaded.\n  Program stack: 0x401010 0x401100\n  Possible callers: 0x401080\n";
    let crash = parse(text, Some("demo")).unwrap();
    let aborted = alloc::format!("demo-test: test/test.c:9: main: Assertion `a == b' failed.\n{text}");
    assert_eq!(parse(&aborted, Some("demo")).unwrap().panic.as_deref(), Some("Assertion `a == b' failed."));
    assert_eq!(crash.panic, None);
    assert!(crash.program && crash.stack == [0x401010, 0x401100] && crash.returns == [0x401080]);
}

#[test]
fn a_kernel_panic_leads_to_the_project() {
    let text = "[1] === KERNEL PANIC ===\n[2] panicked at kernel/src/a.rs:7:5:\nindex out of bounds\n[2] --- CPU\n\
                [3] === END PANIC ===\n  Call stack: 0x10 0x20\nerror: The kernel crashed.\n";
    let crash = parse(text, None).unwrap();
    assert_eq!((crash.stack.len(), crash.panic.as_deref()), (2, Some("index out of bounds")));
    assert_eq!(parse("error: The kernel crashed.\n", None), None);
    let place = |function: &str, file: &str| Place { function: function.into(), file: file.into(), line: 7 };
    let found = alloc::vec![
        place("kernel::panic::panic", "kernel/src/panic.rs"),
        place("core::panicking::panic_fmt", "/rustc/1/library/core/src/panicking.rs"),
        place("core::option::Option<T>::unwrap", "/rustc/1/library/core/src/option.rs"),
        place("kernel::a::f", "kernel/src/a.rs"),
    ];
    let own = own(found);
    assert_eq!(own.iter().map(|p| p.function.as_str()).collect::<Vec<_>>(), ["kernel::a::f"]);
}
