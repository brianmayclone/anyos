//! What the test machine says about a crash.
use alloc::string::String;
use alloc::vec::Vec;

/// What `avm driver` writes when the test system has crashed.
#[derive(Debug, PartialEq)]
pub struct Crash {
    /// The code that ran, and its callers from the inside to the outside.
    pub stack: Vec<u64>,
    /// Where the sections of the driver were.
    pub sections: Vec<u64>,
    pub null_pointer: bool,
}

pub const MESSAGE: &str = "The test system crashed.";

pub fn parse(output: &str, driver: &str) -> Option<Crash> {
    let report = &output[output.rfind(MESSAGE)?..];
    let numbers = |list: &str| -> Vec<u64> {
        list.split(' ').filter_map(|n| u64::from_str_radix(n.trim().strip_prefix("0x")?, 16).ok()).collect()
    };
    let stack = report.lines().find_map(|l| l.strip_prefix("  Call stack:")).map(numbers)?;
    let own = |l: &str| l.strip_prefix("  Sections of ")?.strip_prefix(driver)?.strip_prefix(':').map(numbers);
    let sections = report.lines().find_map(own)?;
    Some(Crash { stack, sections, null_pointer: report.contains("A null pointer was used") })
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
    let crash = parse(text, "demo").unwrap();
    assert_eq!(crash.stack, [0x1027, 0x1100, 0x9000]);
    assert_eq!(crash.sections, [0x1000, 0x2000]);
    assert!(crash.null_pointer);
    assert_eq!(crash.places().collect::<Vec<_>>(), [0x1027, 0x10ff, 0x8fff]);
    assert_eq!(parse("error: The test system crashed.\n", "demo"), None);
    assert_eq!(parse(text, "other"), None);
}
