//! Line-oriented progress and completion messages emitted by sysupdate.
//! Accept fragmented reads and ignore unrelated diagnostic lines.
extern crate alloc;

use alloc::string::String;

#[derive(Debug, PartialEq)]
pub struct Plan {
    pub version: String,
    pub files: u64,
    pub download: u64,
    pub changed: u64,
}

#[derive(Debug, PartialEq)]
pub enum Reply {
    Available(Plan),
    Current(String),
    NoRelease,
    Done(String),
    Error(String),
}

#[derive(Default)]
pub struct Decoder {
    line: String,
    overflow: bool,
    result: Option<Reply>,
    /// Bytes that have to become free first
    missing: Option<u64>,
    pub progress: Option<u32>,
}

fn version(value: &str) -> Option<String> {
    // The selected version is passed back as a single command-line argument.
    if value.len() > 48
        || !value.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
    {
        return None;
    }
    Some(String::from(value))
}

impl Decoder {
    pub fn push(&mut self, data: &[u8]) {
        for &b in data {
            if b == b'\n' {
                self.end_line();
            } else if self.line.len() >= 256 || !b.is_ascii() {
                self.overflow = true;
            } else if !self.overflow {
                self.line.push(b as char);
            }
        }
    }

    fn end_line(&mut self) {
        if let Some(bytes) = self.line.strip_prefix("SPACE MISSING ").filter(|_| !self.overflow) {
            self.missing = bytes.trim_end().parse().ok();
        }
        if !self.overflow && self.line.starts_with("UPDATE ") && self.parse().is_none() {
            self.result = Some(Reply::Error("protocol".into()));
        }
        self.line.clear();
        self.overflow = false;
    }

    fn parse(&mut self) -> Option<()> {
        let mut fields = self.line.split_ascii_whitespace().skip(1);
        let reply = match fields.next()? {
            "PLAN" => Reply::Available(Plan {
                version: version(fields.next()?)?,
                files: fields.next()?.parse().ok()?,
                download: fields.next()?.parse().ok()?,
                changed: fields.next()?.parse().ok()?,
            }),
            "LATEST" => Reply::Current(version(fields.next()?)?),
            "NONE" => Reply::NoRelease,
            "ERROR" => Reply::Error(String::from(fields.next()?)),
            "DONE" => Reply::Done(version(fields.next()?)?),
            "PROGRESS" => {
                let progress: u32 = fields.next()?.parse().ok()?;
                if progress > 100 || fields.next().is_some() {
                    return None;
                }
                self.progress = Some(progress);
                return Some(());
            }
            _ => return None,
        };
        if fields.next().is_some() {
            return None;
        }
        if !matches!(self.result, Some(Reply::Error(_))) {
            self.result = Some(reply);
        }
        Some(())
    }

    /// The completion message must match the operation that was started.
    pub fn finish(mut self, install: Option<&str>, exit: u32) -> Reply {
        self.end_line();
        match self.result {
            Some(Reply::Error(code)) if code == "storage" && self.missing.is_some() => {
                Reply::Error(alloc::format!("storage {}", self.missing.unwrap_or(0)))
            }
            Some(error @ Reply::Error(_)) => error,
            Some(Reply::Done(v)) if install == Some(v.as_str()) && exit == 0 => Reply::Done(v),
            Some(result @ (Reply::Available(_) | Reply::Current(_) | Reply::NoRelease))
                if install.is_none() && exit == 0 =>
            {
                result
            }
            _ => Reply::Error(
                if install.is_some() {
                    "install"
                } else {
                    "protocol"
                }
                .into(),
            ),
        }
    }
}

/// A driver that the updater offers for a device
#[derive(Clone, Debug, PartialEq)]
pub struct Driver {
    /// Bus, device and function as `bb:dd.f`
    pub address: String,
    pub id: String,
    pub class: [u8; 3],
    /// Installed version. Without one the device has no driver yet.
    pub old: Option<String>,
    pub new: Option<String>,
    /// The device works. Only somebody who asks for it gets this driver.
    pub choice: bool,
}
impl Driver {
    /// `DRIVER ITEM address missing|update|choice id class old new`
    pub fn parse(line: &str) -> Option<Self> {
        let mut f = line.strip_prefix("DRIVER ITEM ")?.split_ascii_whitespace();
        let address = f.next()?;
        let (missing, choice) = match f.next()? {
            "missing" => (true, false),
            "choice" => (true, true),
            "update" => (false, false),
            _ => return None,
        };
        let id = f.next()?;
        let class = u32::from_str_radix(f.next()?, 16).ok()?.to_be_bytes();
        let mut number = || match f.next()? {
            "-" => Some(None),
            v => version(v).map(Some),
        };
        let (old, new) = (number()?, number()?);
        let good = is_address(address) && id.len() == 9 && missing == old.is_none();
        (good && f.next().is_none()).then(|| Self {
            address: address.into(),
            id: id.into(),
            class: [class[1], class[2], class[3]],
            old,
            new,
            choice,
        })
    }
    /// A device whose driver did not work out, and why:
    /// `DRIVER PAST address id class version reason`
    pub fn past(line: &str) -> Option<(Self, Outcome, String)> {
        let f: alloc::vec::Vec<_> = line.strip_prefix("DRIVER PAST ")?.split_ascii_whitespace().collect();
        let [address, id, class, new, reason] = f[..] else { return None };
        let class = u32::from_str_radix(class, 16).ok()?.to_be_bytes();
        let new = if new == "-" { None } else { Some(version(new)?) };
        let outcome = if reason == "stopped" { Outcome::Reverted } else { Outcome::Nothing };
        let driver = Self {
            address: address.into(),
            id: id.into(),
            class: [class[1], class[2], class[3]],
            old: None,
            new,
            choice: false,
        };
        (is_address(address) && id.len() == 9).then(|| (driver, outcome, reason.into()))
    }
    /// The address as numbers
    pub fn place(&self) -> Option<[u8; 3]> {
        let number = |at: core::ops::Range<usize>| u8::from_str_radix(self.address.get(at)?, 16).ok();
        Some([number(0..2)?, number(3..5)?, number(6..7)?])
    }
}
/// It goes back to the updater as an argument.
fn is_address(text: &str) -> bool {
    text.len() == 7
        && text.bytes().enumerate().all(|(i, b)| match i {
            2 => b == b':',
            5 => b == b'.',
            _ => b.is_ascii_hexdigit(),
        })
}
/// How the installation of a driver ended
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Installed,
    /// Checked and stored, but anyOS does not start it by itself
    Stored,
    Restart,
    /// The catalog has nothing that anyOS can run
    Nothing,
    /// It did not run. The device has its former driver again.
    Reverted,
}
/// The order in which the updater takes several items: anyOS itself last, as
/// it needs a restart and ends the list. Each item comes with whether it is that.
pub fn system_last(mut items: alloc::vec::Vec<(usize, bool)>) -> alloc::vec::Vec<usize> {
    items.sort_by_key(|(_, system)| *system);
    items.into_iter().map(|(i, _)| i).collect()
}

/// Takes the output for several items apart. Each begins with `DRIVER NEXT`.
#[derive(Default)]
pub struct Splitter(alloc::vec::Vec<u8>);
impl Splitter {
    /// The next whole line of `data`, which gets shorter. `None` for the start
    /// of an item.
    pub fn line(&mut self, data: &mut &[u8]) -> Option<Option<alloc::vec::Vec<u8>>> {
        let end = data.iter().position(|b| *b == b'\n').map_or(data.len(), |n| n + 1);
        self.0.extend_from_slice(&data[..end]);
        *data = &data[end..];
        // Nobody writes longer lines. The readers drop them.
        let whole = self.0.ends_with(b"\n") || self.0.len() > 512;
        whole.then(|| core::mem::take(&mut self.0)).map(|line| (line.trim_ascii() != b"DRIVER NEXT").then_some(line))
    }
    /// What is left without an end of the line
    pub fn rest(&mut self) -> alloc::vec::Vec<u8> {
        core::mem::take(&mut self.0)
    }
}
/// Lines about drivers. Returns the offers and what the last line said.
#[derive(Default)]
pub struct Drivers {
    line: String,
    pub offers: alloc::vec::Vec<Driver>,
    /// Devices whose driver did not work out before, with the reason
    pub past: alloc::vec::Vec<(Driver, Outcome, String)>,
    pub complete: bool,
    /// Name of the device in the package that is being installed
    pub installing: Option<String>,
    pub outcome: Option<Outcome>,
    /// Why there is nothing, in one word
    pub reason: Option<String>,
    pub error: Option<String>,
}
impl Drivers {
    pub fn push(&mut self, data: &[u8]) {
        for &b in data {
            if b == b'\n' {
                self.end_line();
            } else if self.line.len() < 256 && b.is_ascii() {
                self.line.push(b as char);
            }
        }
    }
    pub fn end_line(&mut self) {
        let line = core::mem::take(&mut self.line);
        let line = line.trim();
        if let Some(code) = line.strip_prefix("UPDATE ERROR ") {
            self.error = Some(code.into());
        }
        self.offers.extend(Driver::parse(line));
        self.past.extend(Driver::past(line));
        match line.split(' ').take(2).last().filter(|_| line.starts_with("DRIVER ")) {
            Some("END") => self.complete = true,
            Some("INSTALL") => {
                self.installing = Some(line.get(15..).unwrap_or("").trim().into())
            }
            Some("DONE") => self.outcome = Some(Outcome::Installed),
            Some("STORED") => self.outcome = Some(Outcome::Stored),
            Some("RESTART") => self.outcome = Some(Outcome::Restart),
            Some("NONE") => {
                self.outcome = Some(Outcome::Nothing);
                self.reason = line.split(' ').nth(2).map(Into::into);
            }
            Some("FAILED") => self.outcome = Some(Outcome::Reverted),
            _ => {}
        }
    }
}

/// What the line of a device says instead of the version when it got no driver.
/// Short enough for the place beside the state.
pub fn because(outcome: Outcome, reason: Option<&str>) -> Option<&'static str> {
    Some(match (outcome, reason?) {
        (Outcome::Reverted, _) => "Does not run with anyOS yet.",
        (Outcome::Nothing, "archive") => "The package cannot be opened.",
        (Outcome::Nothing, "device") => "Only made for other models.",
        (Outcome::Nothing, "file" | "kind") => "anyOS cannot use it yet.",
        (Outcome::Nothing, "signature") => "The signature is not trusted.",
        (Outcome::Nothing, "catalog") => "Microsoft has no package for it.",
        _ => return None,
    })
}

/// Which items the process that starts with the first of `waiting` takes along.
/// Each comes with whether it is a `choice`: those go alone.
pub fn together(waiting: &[(usize, bool)]) -> alloc::vec::Vec<usize> {
    match waiting {
        [(first, true), ..] => alloc::vec![*first],
        all => all.iter().filter(|(_, choice)| !choice).map(|(i, _)| *i).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_choice_goes_alone() {
        assert_eq!(together(&[(0, false), (1, true), (2, false)]), [0, 2]);
        assert_eq!(together(&[(1, true), (0, false), (3, true)]), [1]);
    }
    #[test]
    fn driver_offers() {
        let mut d = Drivers::default();
        for b in b"noise\nDRIVER ITEM 00:05.0 missing 10EC:8922 028000 - 6001.16.1.2\nDRIVER ITEM 01:00.0 update 8086:10D3 020000 12.1.2.3 12.19.2.66\nDRIVER END\n" {
            d.push(&[*b]);
        }
        assert!(d.complete && d.error.is_none());
        assert_eq!(d.offers.len(), 2);
        assert_eq!((d.offers[0].class, &d.offers[0].old), ([2, 0x80, 0], &None));
        assert_eq!(d.offers[1].old.as_deref(), Some("12.1.2.3"));
        assert_eq!(d.offers[1].place(), Some([1, 0, 0]));
        let usb = Driver::parse("DRIVER ITEM ff:1a.0 missing 8087:0032 E00101 - 1").unwrap();
        assert_eq!(usb.place(), Some([0xff, 0x1a, 0]));
        let card = Driver::parse("DRIVER ITEM 01:00.0 choice 10DE:2B85 030000 - 32.0.15.9000").unwrap();
        assert!(card.choice && !d.offers[0].choice && !d.offers[1].choice);
        for bad in [
            "DRIVER ITEM 01:00.0 choice 10DE:2B85 030000 1.2 1.3",
            "DRIVER ITEM 00:05.0;x missing 10EC:8922 028000 - 1",
            "DRIVER ITEM 00:05 0 missing 10EC:8922 028000 - 1",
            "DRIVER ITEM 00:05.0 update 10EC:8922 028000 - 1",
            "DRIVER ITEM 00:05.0 missing 10EC:8922 028000 -",
            "DRIVER ITEM 00:05.0 missing 10EC:8922 028000 - 1 more",
        ] {
            assert_eq!(Driver::parse(bad), None, "{bad}");
        }
    }
    #[test]
    fn a_driver_chosen_after_the_system_still_comes_first() {
        assert_eq!(system_last(alloc::vec![(0, true), (2, false), (1, false)]), [2, 1, 0]);
    }
    #[test]
    fn several_items() {
        let text = b"DRIVER NEXT\nDRIVER SEARCH\nDRIVER DONE 1\nDRIVER NEXT\r\nUPDATE ERROR network\nDRIVER NEXT\nUPDATE DONE 0.7.1";
        for size in [1, 7, 500] {
            let (mut s, mut items) = (Splitter::default(), alloc::vec::Vec::<String>::new());
            for mut part in text.chunks(size) {
                while !part.is_empty() {
                    match s.line(&mut part) {
                        Some(None) => items.push(String::new()),
                        Some(Some(line)) => items.last_mut().unwrap().push_str(core::str::from_utf8(&line).unwrap()),
                        None => {}
                    }
                }
            }
            items.last_mut().unwrap().push_str(core::str::from_utf8(&s.rest()).unwrap());
            assert_eq!(items, ["DRIVER SEARCH\nDRIVER DONE 1\n", "UPDATE ERROR network\n", "UPDATE DONE 0.7.1"]);
        }
    }
    #[test]
    fn a_device_without_a_driver_says_why() {
        for (text, wanted) in [
            ("DRIVER NONE signature\n", Some("The signature is not trusted.")),
            ("DRIVER NONE device\n", Some("Only made for other models.")),
            // An updater that gives no reason, or one that is new here
            ("DRIVER NONE\n", None),
            ("DRIVER NONE later\n", None),
            ("DRIVER FAILED\n", Some("Does not run with anyOS yet.")),
            ("DRIVER DONE 1.2\n", None),
        ] {
            let mut d = Drivers::default();
            d.push(text.as_bytes());
            assert_eq!(because(d.outcome.unwrap(), d.reason.as_deref().or(Some(""))), wanted, "{text}");
        }
    }
    #[test]
    fn driver_outcome() {
        let mut d = Drivers::default();
        d.push(b"DRIVER SEARCH\nDRIVER INSTALL Intel(R) 82576 Gigabit\nDRIVER DONE 1.2.3.4\n");
        assert_eq!(d.installing.as_deref(), Some("Intel(R) 82576 Gigabit"));
        assert_eq!(d.outcome, Some(Outcome::Installed));
        let mut d = Drivers::default();
        d.push(b"DRIVER SEARCH\nUPDATE ERROR network");
        d.end_line();
        assert_eq!((d.outcome, d.error.as_deref()), (None, Some("network")));
    }
    #[test]
    fn fragmented_plan() {
        let mut d = Decoder::default();
        for b in b"trace\nUPDATE PLAN 0.4.99 12 4294967297 256\r\n" {
            d.push(&[*b]);
        }
        assert_eq!(
            d.finish(None, 0),
            Reply::Available(Plan {
                version: "0.4.99".into(),
                files: 12,
                download: 4294967297,
                changed: 256
            })
        );
    }
    #[test]
    fn verify_completion() {
        for (msg, exit, success) in [
            ("UPDATE DONE 1.0", 0, true),
            ("UPDATE DONE 2.0", 0, false),
            ("UPDATE DONE 1.0", 1, false),
            ("UPDATE PROGRESS 100", 0, false),
        ] {
            let mut d = Decoder::default();
            d.push(b"UPDATE PROGRESS 71\n");
            assert_eq!(d.progress, Some(71));
            d.push(msg.as_bytes());
            assert_eq!(
                matches!(d.finish(Some("1.0"), exit), Reply::Done(_)),
                success
            );
        }
    }
    #[test]
    fn invalid_plan_never_presents_install() {
        for msg in [
            "UPDATE PLAN 1.0 0 -12 90",
            "UPDATE PLAN /dev 1 4 5",
            "UPDATE PLAN --other 1 4 5",
            "UPDATE PLAN 1.0 1 2 3 extra",
            "UPDATE DONE 1.0",
            "UPDATE PROGRESS 101",
        ] {
            let mut d = Decoder::default();
            d.push(msg.as_bytes());
            assert!(matches!(d.finish(None, 0), Reply::Error(_)));
        }
    }
    #[test]
    fn final_error_and_empty_results() {
        for (msg, reply) in [
            ("UPDATE LATEST 1.1", Reply::Current("1.1".into())),
            ("UPDATE NONE", Reply::NoRelease),
            (
                "UPDATE ERROR storage\nUPDATE NONE",
                Reply::Error("storage".into()),
            ),
            (
                "SPACE MISSING 1048577\r\nUPDATE ERROR storage",
                Reply::Error("storage 1048577".into()),
            ),
            (
                "SPACE MISSING much\nUPDATE ERROR storage",
                Reply::Error("storage".into()),
            ),
            (
                "SPACE MISSING 5\nUPDATE ERROR network",
                Reply::Error("network".into()),
            ),
        ] {
            let mut d = Decoder::default();
            d.push(&[b'a'; 4096]);
            d.push(b"\n");
            d.push(msg.as_bytes());
            assert_eq!(d.finish(None, 0), reply);
        }
    }
}
