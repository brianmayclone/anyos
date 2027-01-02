//! Tell the user when the system sets up a device with a driver package. Each
//! package is announced once per device, not on every start.
use alloc::{format, string::String, vec::Vec};
use anyos_std::{fs, i18n::either as t, sys};
use libdevices::{about, cards, wireless};

/// Announced devices and packages, one per line
const KNOWN: &str = "/System/Drivers/nt.known";

/// A device with a package, and what became of its driver
pub struct Entry {
    pub key: String,
    pub name: String,
    pub status: String,
}
#[derive(Default)]
pub struct Monitor {
    known: Vec<String>,
    /// Devices whose installation was announced but did not finish yet
    begun: Vec<String>,
    /// Graphics cards that went back to the driver of anyOS
    returned: Vec<String>,
}
/// Start of the state that the kernel reports for them
const RETURNED: &str = "stopped, the former driver shows the desktop";
fn gave_up() -> (&'static str, String) {
    let text = t(
        "anyOS uses the previous display and does not try this version again.",
        "anyOS nutzt die bisherige Anzeige und versucht diese Fassung nicht noch einmal.",
    );
    (t("Graphics driver does not work", "Grafiktreiber funktioniert nicht"), text.into())
}
/// The same after a restart, when nothing else tells which driver it was
fn switched_off(driver: &str) -> (&'static str, String) {
    // One line of a message. More would be cut off.
    let text = t("More in Settings > Display", "Mehr unter Einstellungen > Anzeige");
    (t("Graphics driver switched off", "Grafiktreiber abgeschaltet"), format!("{driver}\n{text}").trim().into())
}
/// A new Wi-Fi driver made no connection.
fn former_wifi(restart: bool) -> (&'static str, String) {
    let text = if restart {
        t("The new one did not connect. Restart anyOS.", "Der neue verband sich nicht. anyOS bitte neu starten.")
    } else {
        t("The new one did not connect.", "Der neue konnte sich nicht verbinden.")
    };
    (t("Previous Wi-Fi driver restored", "Voriger WLAN-Treiber ist zurück"), text.into())
}
/// Picture of the device that a message is about
pub fn picture(title: &str) -> &'static str {
    if title == gave_up().0 || title == switched_off("").0 { "graphics" } else { "other" }
}
/// After a restart it takes a while until somebody looks at the screen again.
pub fn duration(title: &str) -> u32 {
    if title == switched_off("").0 { 20_000 } else if title == former_wifi(false).0 { 10_000 } else { 5000 }
}
/// Maker and version of the driver of a card
fn driver(at: [u8; 3]) -> String {
    let card = sys::driver_targets().into_iter().find(|d| !d.usb && d.place == at);
    card.and_then(|d| about::about(d.id)).map_or_else(String::new, |a| format!("{} {}", a.provider, a.version))
}
impl Monitor {
    pub fn new(known: &str) -> Self {
        Self { known: known.lines().map(String::from).collect(), ..Self::default() }
    }
    pub fn merge(&mut self, known: &str) {
        for line in known.lines() {
            if !self.known.iter().any(|k| k == line) {
                self.known.push(line.into());
            }
        }
    }
    /// Next message as title and text. The caller asks until there is none.
    pub fn next(&mut self, entries: &[Entry]) -> Option<(&'static str, String)> {
        for e in entries {
            // Also long after the installation, and each time it happens.
            let seen = self.returned.iter().position(|k| *k == e.key);
            if e.status.starts_with(RETURNED) {
                if seen.is_some() {
                    continue;
                }
                self.returned.push(e.key.clone());
                self.begun.retain(|k| *k != e.key);
                return Some(gave_up());
            }
            if let Some(i) = seen {
                self.returned.swap_remove(i);
            }
            let known = self.known.contains(&e.key);
            let begun = self.begun.iter().position(|k| *k == e.key);
            let title = match (e.status.as_str(), begun) {
                _ if known => continue,
                ("starting", Some(_)) => continue,
                ("starting", None) => {
                    self.begun.push(e.key.clone());
                    t("Installing driver…", "Treiber wird installiert…")
                }
                (status, _) => {
                    if let Some(i) = begun {
                        self.begun.swap_remove(i);
                    }
                    self.known.push(e.key.clone());
                    if status == "running" {
                        t("Driver installed", "Treiber installiert")
                    } else {
                        t("Driver could not be started", "Treiber konnte nicht starten")
                    }
                }
            };
            return Some((title, e.name.clone()));
        }
        None
    }
    fn text(&self) -> String {
        self.known.iter().flat_map(|k| [k.as_str(), "\n"]).collect()
    }
}

pub struct Watch {
    monitor: Monitor,
    revision: u32,
    /// Whether an earlier start has been asked about
    looked: bool,
}
impl Watch {
    pub fn new() -> Self {
        let known = fs::read_to_string(KNOWN).unwrap_or_default();
        Self { monitor: Monitor::new(&known), revision: 0, looked: false }
    }
    pub fn poll(&mut self) -> Vec<(&'static str, String)> {
        // The computer stopped while it tried the driver of a graphics card.
        if !core::mem::replace(&mut self.looked, true) {
            let all: Vec<_> = cards::unreported().into_iter().map(|at| switched_off(&driver(at))).collect();
            if !all.is_empty() {
                cards::mark_reported();
                return all;
            }
        }
        let wifi = wireless::news().map(former_wifi);
        let revision = sys::windows_driver_revision();
        if revision == self.revision {
            return wifi.into_iter().collect();
        }
        self.revision = revision;
        // System Update shows its own installations and notes them here.
        let known = fs::read_to_string(KNOWN).unwrap_or_default();
        self.monitor.merge(&known);
        let devices = sys::driver_targets();
        let entries: Vec<Entry> = devices
            .iter()
            .filter_map(|t| {
                let [name, status] = sys::windows_driver_status(t.place)?;
                let id = format!("{:04X}:{:04X}", t.id[0], t.id[1]);
                let key = format!("{id} {name}");
                Some(Entry { key, name: if name.is_empty() { id } else { name }, status })
            })
            .collect();
        let mut messages: Vec<_> =
            core::iter::from_fn(|| self.monitor.next(&entries)).collect();
        if !messages.is_empty() {
            let _ = fs::write_bytes(KNOWN, self.monitor.text().as_bytes());
        }
        messages.extend(wifi);
        messages
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(status: &str) -> [Entry; 1] {
        [Entry { key: "1:2 Card".into(), name: "Card".into(), status: status.into() }]
    }
    #[test]
    fn announces_a_package_once() {
        let mut m = Monitor::new("");
        assert_eq!(m.next(&entry("starting")).unwrap().0, "Installing driver…");
        assert_eq!(m.next(&entry("starting")), None);
        assert_eq!(m.next(&entry("running")), Some(("Driver installed", "Card".into())));
        assert_eq!(m.next(&entry("running")), None);
        let mut later = Monitor::new(&m.text());
        assert_eq!(later.next(&entry("starting")), None);
        assert_eq!(later.next(&entry("running")), None);
    }
    #[test]
    fn leaves_out_what_system_update_shows() {
        let mut m = Monitor::new("");
        m.merge("1:2 Card\n");
        m.merge("1:2 Card\n");
        assert_eq!(m.next(&entry("running")), None);
        assert_eq!(m.text(), "1:2 Card\n");
    }
    #[test]
    fn tells_that_the_former_display_is_back() {
        let mut m = Monitor::new("1:2 Card\n");
        let back = "stopped, the former driver shows the desktop: no picture in time";
        assert_eq!(m.next(&entry("running")), None);
        assert_eq!(m.next(&entry(back)).unwrap().1, "anyOS uses the previous display and does not try this version again.");
        assert_eq!(m.next(&entry(back)), None);
        assert_eq!(m.next(&entry("starting")), None);
        assert!(m.next(&entry(back)).is_some());
    }
    #[test]
    fn a_driver_that_was_given_up_is_named_and_fits_into_a_message() {
        let (title, text) = switched_off("NVIDIA 32.0.16.1088");
        assert!(text.starts_with("NVIDIA 32.0.16.1088\n") && text.len() <= 128);
        assert_eq!((picture(title), duration(title)), ("graphics", 20_000));
        assert!(!switched_off("").1.starts_with('\n'));
    }
    #[test]
    fn reports_a_failure() {
        let mut m = Monitor::new("");
        assert_eq!(m.next(&entry("bug check")).unwrap().0, "Driver could not be started");
        assert_eq!(m.next(&entry("bug check")), None);
    }
}
