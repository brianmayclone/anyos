//! Permission to load one driver on one computer: what the developer's signer
//! signs and what the kernel compares with itself. The signature covers the
//! text, and there is only one text for each permission.
use alloc::{format, string::String, vec::Vec};

/// Keeps a signature from counting for anything else.
const TITLE: &str = "anyOS visit driver v1";
/// No permission is longer.
pub const MOST: usize = 512;

/// All that a driver of a visit can ask of the kernel. The signer and the
/// kernel both use this list. Not on it: the screen and its brightness, tables
/// of the firmware, files, and everything that serves programs.
const SERVICES: [&str; 35] = [
    "ak_log", "ak_log_from", "ak_alloc", "ak_free", "ak_pages_alloc", "ak_pages_free", "ak_ram", "ak_physical",
    "ak_map_pages", "ak_map_range", "ak_unmap", "ak_time_ns", "ak_calendar_us", "ak_spin_us", "ak_relax",
    "ak_sleep_us", "ak_thread", "ak_thread_id", "ak_cpu", "ak_cpus", "ak_cpu_hz", "ak_semaphore_new",
    "ak_semaphore_free", "ak_down", "ak_try_down", "ak_up", "ak_pci_at", "ak_pci_bars", "ak_pci_read",
    "ak_pci_write", "ak_irq_open", "ak_irq_close", "ak_interrupted", "ak_random", "ak_power",
];
pub fn service(name: &str) -> bool {
    SERVICES.contains(&name)
}
/// Closed: disks, displays, bridges and memory, USB controllers with the
/// keyboard, the bus with voltages and fans (0c05), and two that lead to the
/// firmware, Intel's flash controller (0c80) and management engine (0780).
pub fn device_class(class: u8, subclass: u8) -> bool {
    !matches!((class, subclass), (1 | 3 | 5 | 6 | 8 | 0x0b, _) | (0x0c, 3 | 5 | 0x80) | (7, 0x80)) || (class, subclass) == (8, 5)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permit {
    /// Random number that the kernel made for this visit.
    pub visit: [u8; 16],
    /// Commit of the running kernel.
    pub kernel: String,
    /// Name of the driver.
    pub name: String,
    /// Bus, slot and function of the only device that it finds.
    pub at: (u8, u8, u8),
    pub vendor: u16,
    pub device: u16,
    /// SHA-256 of the driver.
    pub sum: [u8; 32],
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn bytes<const N: usize>(text: &str) -> Option<[u8; N]> {
    let mut out = [0; N];
    if text.len() != 2 * N || !text.is_ascii() {
        return None;
    }
    for (byte, at) in out.iter_mut().zip((0..).step_by(2)) {
        *byte = u8::from_str_radix(&text[at..at + 2], 16).ok()?;
    }
    Some(out)
}
fn plain(text: &str) -> bool {
    (1..=64).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'+' | b'.'))
}

impl Permit {
    pub fn text(&self) -> String {
        let (bus, slot, function) = self.at;
        format!(
            "{TITLE}\nvisit {}\nkernel {}\nname {}\ndevice {bus:02x}{slot:02x}{function:02x} {:04x}{:04x}\nsha256 {}\n",
            hex(&self.visit), self.kernel, self.name, self.vendor, self.device, hex(&self.sum)
        )
    }

    pub fn parse(text: &[u8]) -> Option<Self> {
        let text = core::str::from_utf8(text).ok().filter(|t| t.len() <= MOST)?;
        let lines: Vec<&str> = text.lines().collect();
        let [TITLE, visit, kernel, name, device, sum] = lines[..] else { return None };
        let (at, id) = device.strip_prefix("device ")?.split_once(' ')?;
        let ([bus, slot, function], id) = (bytes(at)?, bytes::<4>(id)?);
        let permit = Self {
            visit: bytes(visit.strip_prefix("visit ")?)?,
            kernel: kernel.strip_prefix("kernel ").filter(|k| plain(k))?.into(),
            name: name.strip_prefix("name ").filter(|n| plain(n))?.into(),
            at: (bus, slot, function),
            vendor: u16::from_be_bytes([id[0], id[1]]),
            device: u16::from_be_bytes([id[2], id[3]]),
            sum: bytes(sum.strip_prefix("sha256 ")?)?,
        };
        // Nothing may be left that this code did not understand.
        (permit.text() == text).then_some(permit)
    }
}
