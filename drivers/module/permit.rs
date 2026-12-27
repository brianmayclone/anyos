//! Permission to load one driver on one computer: what the developer's signer
//! signs and what the kernel compares with itself. The signature covers the
//! text, and there is only one text for each permission.
use alloc::{format, string::String, vec::Vec};

/// Keeps a signature from counting for anything else.
const TITLE: &str = "anyOS visit driver v1";
/// No permission is longer.
pub const MOST: usize = 512;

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
