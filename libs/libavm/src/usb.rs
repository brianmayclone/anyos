//! USB devices that a virtual machine has for itself. The system asks the
//! person at the desktop before it gives one away, see docs/avm/usb.md.
extern crate alloc;
use alloc::{string::String, vec::Vec};
use libsyscall::SYS_AVM_USB;

const ENTRY: usize = 64;
const GONE: u32 = u32::MAX;
const WAITING: u32 = u32::MAX - 1;
const REFUSED: u32 = u32::MAX - 2;
const NOTHING: u32 = u32::MAX - 4;

fn syscall4(number: u32, op: u64, which: u64, data: u64, length: u64) -> u32 {
    libsyscall::syscall4(number, op, which, data, length) as u32
}

/// Longest transfer in one piece
pub const MOST: usize = 64 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Free,
    /// A volume on it is in use and has to be ejected first.
    Volume,
    /// The question is open, or the device is on its way.
    Asked,
    Lent,
    /// The person at the desktop said no to a machine that still runs.
    Refused,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// Belongs to this device until it is pulled out or comes back.
    pub number: u32,
    pub vendor: u16,
    pub product: u16,
    pub class: u8,
    pub state: Use,
    pub port: u8,
    /// Its own name. Before it was read, only the kind of device.
    pub name: String,
    pub named: bool,
}

impl Candidate {
    fn read(entry: &[u8]) -> Option<Self> {
        let word = |at: usize| u16::from_le_bytes([entry[at], entry[at + 1]]);
        let name = &entry[16..];
        let end = name.iter().position(|b| *b == 0).unwrap_or(name.len());
        Some(Self {
            number: u64::from_le_bytes(entry[..8].try_into().ok()?).try_into().ok()?,
            vendor: word(8),
            product: word(10),
            class: entry[12],
            state: [Use::Free, Use::Volume, Use::Asked, Use::Lent, Use::Refused].get(entry[13] as usize).copied()?,
            port: entry[14],
            name: core::str::from_utf8(&name[..end]).ok()?.into(),
            named: entry[15] == 0,
        })
    }
}

/// All devices that could go to a machine, and those that one has or wants, in
/// the order of their ports. The first call makes the system read the names,
/// which takes a few milliseconds.
pub fn list() -> Vec<Candidate> {
    let mut buffer = alloc::vec![0u8; 40 * ENTRY];
    let bytes = syscall4(SYS_AVM_USB, 0, 0, buffer.as_mut_ptr() as u64, buffer.len() as u64) as usize;
    if bytes > buffer.len() {
        return Vec::new();
    }
    let mut found: Vec<_> = buffer[..bytes].chunks_exact(ENTRY).filter_map(Candidate::read).collect();
    found.sort_by_key(|c| (c.port, c.number));
    found
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Not there yet, or in a reset
    Waiting,
    Ready(Speed),
    /// Not allowed, pulled out or taken back
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    Low,
    Full,
    High,
    Super,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Waiting,
    Done(usize),
    /// The device refuses the request.
    Refused,
    Failed,
}

/// A device, or the question for one. Only the thread that asked can use it.
/// It goes back when this is dropped or the thread ends.
#[derive(Debug)]
pub struct Loan(u32);

impl Loan {
    pub fn ask(number: u32) -> Option<Self> {
        let token = syscall4(SYS_AVM_USB, 1, number as u64, 0, 0);
        (token < NOTHING).then_some(Self(token))
    }

    /// For tests: the device of another program. The system refuses everything.
    pub fn foreign(token: u32) -> Self {
        Self(token)
    }

    pub fn state(&self) -> State {
        match syscall4(SYS_AVM_USB, 2, self.0 as u64, 0, 0) {
            0 | 1 => State::Waiting,
            2 => State::Ready(Speed::Low),
            3 => State::Ready(Speed::Full),
            4 => State::Ready(Speed::High),
            5 => State::Ready(Speed::Super),
            _ => State::Gone,
        }
    }

    fn call(&self, op: u32, endpoint: u8, length: usize, setup: [u8; 8], data: u64) -> u32 {
        let mut request = [0u8; 24];
        request[0] = endpoint;
        request[4..8].copy_from_slice(&(length as u32).to_le_bytes());
        request[8..16].copy_from_slice(&setup);
        request[16..].copy_from_slice(&data.to_le_bytes());
        syscall4(SYS_AVM_USB, op as u64, self.0 as u64, request.as_ptr() as u64, 24)
    }

    fn started(result: u32) -> Result<(), Progress> {
        match result {
            0 => Ok(()),
            REFUSED => Err(Progress::Refused),
            _ => Err(Progress::Failed),
        }
    }

    /// Start a request to endpoint 0. The setup says how much the device sends
    /// if `data` is empty.
    pub fn control(&self, setup: [u8; 8], data: &[u8]) -> Result<(), Progress> {
        let length = u16::from_le_bytes([setup[6], setup[7]]) as usize;
        if setup[0] & 0x80 == 0 && data.len() != length {
            return Err(Progress::Failed);
        }
        Self::started(self.call(3, 0, length, setup, data.as_ptr() as u64))
    }

    pub fn send(&self, endpoint: u8, data: &[u8]) -> Result<(), Progress> {
        Self::started(self.call(3, endpoint & 0x0f, data.len(), [0; 8], data.as_ptr() as u64))
    }

    pub fn receive(&self, endpoint: u8, length: usize) -> Result<(), Progress> {
        Self::started(self.call(3, endpoint | 0x80, length, [0; 8], 0))
    }

    /// How the transfer of an endpoint goes. What arrived is in `out` at its end.
    pub fn progress(&self, endpoint: u8, out: &mut [u8]) -> Progress {
        match self.call(4, endpoint, out.len(), [0; 8], out.as_mut_ptr() as u64) {
            WAITING => Progress::Waiting,
            REFUSED => Progress::Refused,
            bytes if bytes as usize <= MOST => Progress::Done(bytes as usize),
            _ => Progress::Failed,
        }
    }

    pub fn cancel(&self, endpoint: u8) {
        syscall4(SYS_AVM_USB, 5, self.0 as u64, endpoint as u64, 0);
    }

    /// `state` says when it is over.
    pub fn reset(&self) {
        syscall4(SYS_AVM_USB, 6, self.0 as u64, 0, 0);
    }
}

impl Drop for Loan {
    fn drop(&mut self) {
        syscall4(SYS_AVM_USB, 7, self.0 as u64, 0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_of_the_list() {
        let mut entry = [0u8; ENTRY];
        entry[0] = 7;
        entry[8..14].copy_from_slice(&[0x34, 0x12, 0x78, 0x56, 8, 3]);
        entry[16..21].copy_from_slice(b"Stick");
        let device = Candidate::read(&entry).unwrap();
        assert_eq!((device.number, device.vendor, device.product), (7, 0x1234, 0x5678));
        assert_eq!((device.class, device.state, device.name.as_str()), (8, Use::Lent, "Stick"));
        entry[13] = 5;
        assert_eq!(Candidate::read(&entry), None);
        entry[13] = 0;
        entry[5] = 1;
        assert_eq!(Candidate::read(&entry), None);
    }
}
