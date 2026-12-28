//! What there is to do in a visit: every device that is unknown, has no driver
//! or has one that nobody has proved on a real computer. The desk keeps the
//! list, so that the session cannot forget a device or finish too early.
use std::sync::OnceLock;

use libassist::message::{Answer, Device, Thing, RESULTS};
use serde_json::{json, Value};

use crate::desk::address;

/// Everything anyOS knows about its drivers.
const DRIVERS: &str = include_str!("../../../docs/driver-compatibility.json");
/// Longest reason or proof.
const TEXT: usize = 500;

struct Known {
    ids: Vec<String>,
    name: String,
    proved: bool,
    present: bool,
}
fn known(vendor: u16, device: u16) -> Vec<&'static Known> {
    static ALL: OnceLock<Vec<Known>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let list: Vec<Value> = serde_json::from_str(DRIVERS).expect("docs/driver-compatibility.json");
        let read = |v: &Value| Known {
            ids: v["devices"].as_array().into_iter().flatten().filter_map(|d| d.as_str()).map(str::to_lowercase).collect(),
            name: v["name"].as_str().unwrap_or("").into(),
            proved: v["tested"] == "hardware",
            present: v["present"] == true,
        };
        list.iter().map(read).collect()
    });
    let id = format!("{vendor:04x}:{device:04x}");
    all.iter().filter(|k| k.ids.contains(&id)).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    /// Neither a driver nor an entry in the list of anyOS
    Unknown,
    NoDriver,
    /// It has a driver, but nobody has seen it work on a real computer.
    Unproved,
    /// It works, but not with everything it can do.
    Partly,
}
const WHYS: [(Why, &str); 4] = [(Why::Unknown, "unknown"), (Why::NoDriver, "no driver"), (Why::Unproved, "driver not proved"), (Why::Partly, "works only partly")];

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum State {
    Open,
    /// With what proved it
    Works(String),
    /// With the reason
    GivenUp(String),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Item {
    /// "00:1f.3", or "usb 0bda:5634 interface 0"
    pub device: String,
    pub about: String,
    pub why: Why,
    pub state: State,
}

/// Of the list of devices, which knows only PCI and USB. The kernel tells about it.
const POINTER: &str = "pointer on PS/2";
const FINGERS: &str = "Synaptics touchpad, anyOS reads its fingers. Never proved on a real computer: moving, tapping, two fingers, buttons, pointing stick";
const POINTER_ABOUT: &str = "mouse, pointing stick or trackpad. A trackpad works there only as a simple mouse, without gestures";

/// It shows the picture that the firmware has set up, and the processor draws.
fn plain_display(d: &Device) -> bool {
    d.class[0] == 3 && (d.holder.is_empty() || d.holder.contains("firmware display"))
}

/// Bridges, memory and processors need no driver of their own. Disks,
/// USB controllers and what leads to the firmware are not for visits. Displays
/// have their own test, see `Request::Graphics`.
fn left_out(d: &Device) -> bool {
    if plain_display(d) {
        return false;
    }
    matches!((d.class[0], d.class[1]), (1 | 3 | 5 | 6 | 0x0b, _) | (0x0c, 3 | 5 | 0x80) | (7, 0x80)) || d.class[0] == 8 && !matches!(d.class[1], 5 | 0x80)
}

fn pci(d: &Device) -> Option<Item> {
    let known = known(d.vendor, d.device);
    let held = !d.holder.is_empty();
    let why = match () {
        _ if left_out(d) => return None,
        _ if held && plain_display(d) => Why::Partly,
        _ if held && known.iter().any(|k| k.proved) => return None,
        _ if held => Why::Unproved,
        _ if known.is_empty() => Why::Unknown,
        _ => Why::NoDriver,
    };
    let names: Vec<&str> = known.iter().map(|k| &k.name[..]).collect();
    let part = known.iter().any(|k| k.present);
    let about = format!(
        "{:04x}:{:04x} class {:02x}{:02x}{}{}{}", d.vendor, d.device, d.class[0], d.class[1],
        if held { format!(", held by {}", d.holder) } else { String::new() },
        if names.is_empty() { String::new() } else { format!(", in the list of anyOS as {}", names.join(" / ")) },
        if !held && part { ", there is code for it" } else { "" },
    );
    let [bus, slot, function] = d.at;
    Some(Item { device: format!("{bus:02x}:{slot:02x}.{function}"), about, why, state: State::Open })
}

/// "0bda:5634 interface 0 0e:01:00 no driver NAME", see `facts::devices` in the app.
fn usb(line: &str) -> Option<Item> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let [id, "interface", number, class, state, ..] = words[..] else { return None };
    let (vendor, device) = id.split_once(':')?;
    let known = known(u16::from_str_radix(vendor, 16).ok()?, u16::from_str_radix(device, 16).ok()?);
    let missing = line.contains(" no driver") || line.contains(" driver failed");
    // Hubs, keyboards and disks belong to anyOS itself. It has to be able to
    // read the number, too.
    if state == "on" || class.starts_with("09") || class.starts_with("08") || number.parse::<u8>().is_err() {
        return None;
    }
    let why = match () {
        _ if missing && known.is_empty() => Why::Unknown,
        _ if missing => Why::NoDriver,
        _ => return None,
    };
    let text: String = words[3..].join(" ").chars().filter(|c| !c.is_control()).take(100).collect();
    Some(Item { device: format!("usb {id} interface {number}"), about: text, why, state: State::Open })
}

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Work {
    pub items: Vec<Item>,
    /// A list of devices has arrived at least once.
    pub begun: bool,
}

fn plain(text: &str) -> Result<String, String> {
    let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(TEXT).collect();
    if text.trim().len() < 10 { Err("Say in a sentence what shows this".into()) } else { Ok(text.trim().into()) }
}

impl Work {
    /// Takes in a new list of devices. Nothing disappears: a device that is
    /// gone after a crash is still not done, and one that has a driver by now
    /// still has to be proved.
    pub fn found(&mut self, answer: &Answer) {
        if let Answer::Log(_, text) = answer {
            return self.told(text);
        }
        let Answer::Devices { pci: all, usb: more } = answer else { return };
        self.begun = true;
        let items = all.iter().filter_map(pci).chain(more.iter().filter_map(|l| usb(l)));
        for item in items {
            self.add(item);
        }
    }

    fn add(&mut self, item: Item) {
        match self.items.iter_mut().find(|i| i.device == item.device) {
            Some(old) => old.about = item.about,
            None => self.items.push(item),
        }
    }

    /// Devices that are only in the messages of the kernel.
    fn told(&mut self, log: &str) {
        for line in log.lines() {
            if line.contains("PS/2 mouse initialized (IRQ12 registered=true)") {
                // The line of the touchpad comes before.
                if !self.items.iter().any(|i| i.device == POINTER) {
                    self.add(Item { device: POINTER.into(), about: POINTER_ABOUT.into(), why: Why::Partly, state: State::Open });
                }
            } else if line.contains("[OK] Synaptics touchpad ") {
                self.items.retain(|i| i.device != POINTER || i.state != State::Open);
                self.add(Item { device: POINTER.into(), about: FINGERS.into(), why: Why::Unproved, state: State::Open });
            } else if line.contains("[OK] I2C-HID touchpad initialized") {
                // Then the trackpad has its own driver.
                self.items.retain(|i| i.device != POINTER || i.state != State::Open);
            } else if let Some((_, rest)) = line.split_once("xHCI: port ") {
                let Some((port, "enumeration failed")) = rest.split_once(' ').map(|(p, r)| (p, r.split(':').next().unwrap_or(""))) else { continue };
                if port.len() < 4 && port.bytes().all(|b| b.is_ascii_digit()) {
                    self.add(Item { device: format!("usb port {port}"), about: "a device that anyOS cannot recognise".into(), why: Why::Unknown, state: State::Open });
                }
            }
        }
    }

    pub fn decide(&mut self, device: &str, state: State) -> Result<(), String> {
        let state = match state {
            State::Open => State::Open,
            State::Works(proof) => State::Works(plain(&proof)?),
            State::GivenUp(why) => State::GivenUp(plain(&why)?),
        };
        let item = self.items.iter_mut().find(|i| i.device == device).ok_or("This device is not on the list")?;
        item.state = state;
        Ok(())
    }

    /// Why the visit cannot be finished yet.
    pub fn unfinished(&self) -> Option<String> {
        if !self.begun {
            return Some("The devices were never read".into());
        }
        let open: Vec<&str> = self.items.iter().filter(|i| i.state == State::Open).map(|i| &i.device[..]).collect();
        (!open.is_empty()).then(|| format!("Still open: {}", open.join(", ")))
    }

    /// What the device is and what showed that it works, if it does.
    pub fn proof(&self, device: &str) -> Option<(String, String)> {
        self.items.iter().filter(|i| i.device == device).find_map(|i| match &i.state {
            State::Works(proof) => Some((i.about.clone(), proof.clone())),
            _ => None,
        })
    }

    /// For the person at that computer, who gets no text from here.
    pub fn results(&self) -> Vec<(Thing, bool)> {
        let hex = |t: &str| u16::from_str_radix(t, 16).ok();
        let thing = |device: &str| {
            if device == POINTER {
                return Some(Thing::Pointer);
            }
            if let Some(port) = device.strip_prefix("usb port ") {
                return Some(Thing::Port(port.parse().ok()?));
            }
            if let Some(rest) = device.strip_prefix("usb ") {
                let (vendor, product) = rest.split(' ').next()?.split_once(':')?;
                return Some(Thing::Usb([hex(vendor)?, hex(product)?]));
            }
            address(device).map(Thing::Pci)
        };
        let mut all: Vec<(Thing, bool)> = Vec::new();
        for item in &self.items {
            let works = matches!(item.state, State::Works(_));
            let Some(thing) = thing(&item.device) else { continue };
            // A USB device with several functions works only with all of them.
            match all.iter_mut().find(|a| a.0 == thing) {
                Some(known) => known.1 &= works,
                None => all.push((thing, works)),
            }
        }
        all.truncate(RESULTS);
        all
    }

    pub fn text(&self) -> String {
        if !self.begun {
            return "Read the devices first.".into();
        }
        let line = |i: &Item| {
            let why = WHYS.iter().find(|w| w.0 == i.why).map_or("", |w| w.1);
            let state = match &i.state {
                State::Open => "OPEN".into(),
                State::Works(proof) => format!("works: {proof}"),
                State::GivenUp(why) => format!("given up: {why}"),
            };
            format!("{} | {why} | {} | {state}\n", i.device, i.about)
        };
        self.items.iter().map(line).collect::<String>() + &self.unfinished().unwrap_or("Nothing is open.".into())
    }

    pub fn json(&self) -> Value {
        let item = |i: &Item| {
            let (state, text) = match &i.state {
                State::Open => ("open", ""),
                State::Works(t) => ("works", &t[..]),
                State::GivenUp(t) => ("given-up", &t[..]),
            };
            json!({ "device": i.device, "about": i.about, "why": WHYS.iter().find(|w| w.0 == i.why).map(|w| w.1), "state": state, "text": text })
        };
        json!({ "begun": self.begun, "items": self.items.iter().map(item).collect::<Vec<_>>() })
    }
    /// Tickets from before there was a list have none.
    pub fn parse(v: &Value) -> Self {
        let item = |v: &Value| {
            let text = |name: &str| v[name].as_str().map(String::from);
            Some(Item {
                device: text("device")?,
                about: text("about")?,
                why: WHYS.iter().find(|w| v["why"] == w.1)?.0,
                state: match v["state"].as_str()? {
                    "works" => State::Works(text("text")?),
                    "given-up" => State::GivenUp(text("text")?),
                    _ => State::Open,
                },
            })
        };
        Self { begun: v["begun"] == true, items: v["items"].as_array().into_iter().flatten().filter_map(item).collect() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(slot: u8, id: (u16, u16), class: [u8; 2], holder: &str) -> Device {
        Device { at: [0, slot, 0], vendor: id.0, device: id.1, subsystem: [0; 2], class: [class[0], class[1], 0, 0], holder: holder.into() }
    }
    fn notebook() -> Answer {
        Answer::Devices {
            pci: vec![
                device(1, (0x10ec, 0x525a), [0xff, 0], "rts522a"),
                device(2, (0x8086, 0x24fd), [2, 0x80], ""),
                device(3, (0xdead, 0xbeef), [0x11, 0x80], ""),
                device(4, (0x8086, 0x1234), [1, 8], ""),
                device(5, (0x8086, 0x1234), [6, 1], ""),
            ],
            usb: vec![
                "138a:0050 interface 0 ff:00:00 no driver Fingerprint".into(),
                "046d:c31c interface 0 03:01:01 driver Keyboard".into(),
                "nonsense".into(),
            ],
        }
    }

    #[test]
    fn everything_unknown_without_a_driver_or_unproved_is_on_the_list() {
        let mut work = Work::default();
        assert!(work.unfinished().is_some(), "nothing was read yet");
        work.found(&notebook());
        let list: Vec<_> = work.items.iter().map(|i| (&i.device[..], i.why)).collect();
        assert_eq!(list, [("00:01.0", Why::Unproved), ("00:02.0", Why::NoDriver), ("00:03.0", Why::Unknown), ("usb 138a:0050 interface 0", Why::Unknown)]);
    }

    /// What a real ThinkPad P15s told on the first visit.
    #[test]
    fn trackpad_graphics_and_unknown_usb_of_a_notebook() {
        let mut work = Work::default();
        work.found(&Answer::Devices {
            pci: vec![
                device(2, (0x8086, 0x9b41), [3, 0], "Intel firmware display"),
                device(3, (0x10de, 0x1d34), [3, 2], ""),
                device(4, (0x8086, 0x02f0), [2, 0x80], "Windows: Netwtw10"),
                device(5, (0x8086, 0x0d4f), [2, 0], "Windows: e1dexpress"),
                device(6, (0x8086, 0x02c8), [4, 3], "Intel HDA Audio"),
                device(7, (0x8086, 0x15bf), [8, 0x80], ""),
            ],
            usb: vec![],
        });
        let log = "[134] [BOOT] PS/2 mouse initialized (IRQ12 registered=true)\n[1698]   xHCI: port 1 enumeration failed: xHCI: transfer failed\n";
        work.found(&Answer::Log(1, log.repeat(2)));
        let list: Vec<_> = work.items.iter().map(|i| (&i.device[..], i.why)).collect();
        assert_eq!(
            list,
            [
                ("00:02.0", Why::Partly),
                ("00:03.0", Why::NoDriver),
                ("00:05.0", Why::Unproved),
                ("00:06.0", Why::Unproved),
                ("00:07.0", Why::Unknown),
                (POINTER, Why::Partly),
                ("usb port 1", Why::Unknown)
            ]
        );
        assert_eq!(Work::parse(&work.json()), work);
        work.found(&Answer::Log(2, "[900] [OK] I2C-HID touchpad initialized\n".into()));
        assert!(work.items.iter().all(|i| i.device != POINTER));
    }

    #[test]
    fn the_person_sees_devices_and_no_text() {
        let item = |device: &str, state| Item { device: device.into(), about: "text from outside".into(), why: Why::Unknown, state };
        let works = || State::Works("a transfer".into());
        let work = Work {
            begun: true,
            items: vec![
                item("02:00.0", works()),
                item("usb 8087:0a2b interface 0", works()),
                item("usb 8087:0a2b interface 1", State::GivenUp("no firmware".into())),
                item("usb port 7", State::GivenUp("not recognised".into())),
                item(POINTER, works()),
                item("something else", works()),
            ],
        };
        let expected = [(Thing::Pci([2, 0, 0]), true), (Thing::Usb([0x8087, 0x0a2b]), false), (Thing::Port(7), false), (Thing::Pointer, true)];
        assert_eq!(work.results(), expected);
    }

    #[test]
    fn only_what_works_is_proved() {
        let item = |device: &str, state| Item { device: device.into(), about: String::new(), why: Why::Unknown, state };
        let work = Work { begun: true, items: vec![item("02:00.0", State::Works("a transfer".into())), item("03:00.0", State::Open), item("04:00.0", State::GivenUp("no".into()))] };
        assert_eq!(["02:00.0", "03:00.0", "04:00.0", "05:00.0"].map(|d| work.proof(d).is_some()), [true, false, false, false]);
    }

    #[test]
    fn it_ends_only_when_every_device_is_decided() {
        let mut work = Work::default();
        work.found(&notebook());
        assert!(work.decide("00:09.0", State::Works("a transfer of 10 MB".into())).is_err(), "not on the list");
        assert!(work.decide("00:01.0", State::Works("ok".into())).is_err(), "no proof");
        for item in work.items.clone() {
            assert!(work.unfinished().is_some());
            work.decide(&item.device, State::GivenUp("needs firmware that anyOS may not ship".into())).unwrap();
        }
        assert_eq!(work.unfinished(), None);
        assert_eq!(work.results().len(), work.items.len());
        assert!(work.results().iter().all(|r| !r.1));
        // After a restart the devices are read again, and nothing is lost.
        work.found(&notebook());
        assert_eq!(work.unfinished(), None);
        work.found(&Answer::Devices { pci: vec![device(7, (0xdead, 1), [2, 0], "")], usb: vec![] });
        assert_eq!((work.items.len(), work.unfinished().is_some()), (5, true));
        assert_eq!(Work::parse(&work.json()), work);
        assert_eq!(Work::parse(&Value::Null), Work::default());
    }
}
