//! The security chip (TPM 2.0) and the registers through which a guest talks
//! to it. The interface is the one with a queue of bytes (FIFO) from the TCG
//! PC Client Platform TPM Profile. The chip itself is `libtpm`.
use alloc::{rc::Rc, string::String, vec::Vec};
use core::cell::RefCell;

pub(super) const BASE: u64 = 0xfed4_0000;
/// One page for each of the five localities.
pub(super) const BYTES: u64 = 0x5000;

const VALID: u8 = 0x80;
const ACTIVE: u8 = 0x20;
const SEIZED: u8 = 0x10;
const SEIZE: u8 = 0x08;
const PENDING: u8 = 0x04;
const REQUEST: u8 = 0x02;
/// Nobody measured a start from a secure environment.
const NOT_ESTABLISHED: u8 = 0x01;

const STATUS_VALID: u32 = 0x80;
const READY: u32 = 0x40;
const GO: u32 = 0x20;
const AVAILABLE: u32 = 0x10;
const EXPECT: u32 = 0x08;
const TESTED: u32 = 0x04;
const RETRY: u32 = 0x02;
const CANCEL: u32 = 1 << 24;
/// The guest may move this many bytes at once.
const BURST: u32 = 64 << 8;
const FAMILY_2: u32 = 1 << 26;

/// Interface version 1.3, 64 bytes at once, and the required interrupts, which
/// AVM never raises and does not announce.
const ABILITIES: u32 = 3 << 28 | 3 << 9 | 1 << 8 | 0x14;
/// Queue of bytes, five localities, nothing to choose from.
const INTERFACE: u32 = 1 << 19 | 1 << 13 | 1 << 8;
const MAKER: u32 = 0x0001_414f;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Idle,
    Ready,
    Command(Vec<u8>),
    Answer(Vec<u8>, usize),
}

/// The registers, without the chip behind them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Interface {
    active: Option<u8>,
    /// Localities that wait, and those that lost their turn, a bit for each.
    waiting: u8,
    seized: u8,
    stage: Stage,
    interrupts: u32,
}

/// The length that a command names in its header.
fn length(command: &[u8]) -> Option<usize> {
    let bytes = command.get(2..6)?.try_into().ok()?;
    Some(u32::from_be_bytes(bytes) as usize)
}

impl Interface {
    fn expects(&self) -> bool {
        match &self.stage {
            Stage::Ready => true,
            Stage::Command(bytes) => length(bytes).is_none_or(|length| bytes.len() < length),
            _ => false,
        }
    }

    fn status(&self) -> u32 {
        let state = match &self.stage {
            Stage::Idle => 0,
            Stage::Ready => READY,
            Stage::Command(_) if self.expects() => EXPECT,
            Stage::Command(_) => 0,
            Stage::Answer(bytes, at) if *at < bytes.len() => AVAILABLE,
            Stage::Answer(..) => 0,
        };
        STATUS_VALID | TESTED | BURST | FAMILY_2 | state
    }

    fn access(&self, locality: u8) -> u8 {
        let bit = 1 << locality;
        let mut value = VALID | NOT_ESTABLISHED;
        if self.active == Some(locality) {
            value |= ACTIVE;
        }
        if self.seized & bit != 0 {
            value |= SEIZED;
        }
        if self.waiting & bit != 0 {
            value |= REQUEST;
        }
        if self.waiting & !bit != 0 {
            value |= PENDING;
        }
        value
    }

    fn give(&mut self, locality: Option<u8>) {
        self.active = locality;
        self.stage = Stage::Idle;
        if let Some(locality) = locality {
            self.waiting &= !(1 << locality);
        }
    }

    fn write_access(&mut self, locality: u8, value: u8) {
        let bit = 1 << locality;
        if value & SEIZED != 0 {
            self.seized &= !bit;
        }
        if value & ACTIVE != 0 {
            if self.active == Some(locality) {
                // The highest one that waits is next.
                let next = (0..5).rev().find(|other| self.waiting & 1 << other != 0);
                self.give(next);
            } else {
                self.waiting &= !bit;
            }
        }
        if value & SEIZE != 0 && self.active.is_some_and(|active| active < locality) {
            self.seized |= 1 << self.active.unwrap_or(0);
            self.give(Some(locality));
        } else if value & (REQUEST | SEIZE) != 0 && self.active != Some(locality) {
            match self.active {
                None => self.give(Some(locality)),
                Some(_) => self.waiting |= bit,
            }
        }
    }

    /// Up to four bytes from `offset` on.
    fn read(&mut self, offset: u64, size: u8) -> u32 {
        let locality = (offset >> 12) as u8;
        let register = offset & 0xfff;
        let mine = self.active == Some(locality);
        if matches!(register, 0x24..=0x27 | 0x80..=0xbf) {
            let mut value = [0xff; 4];
            if let (true, Stage::Answer(bytes, at)) = (mine, &mut self.stage) {
                for out in value.iter_mut().take(size as usize) {
                    if let Some(byte) = bytes.get(*at) {
                        *out = *byte;
                        *at += 1;
                    }
                }
            }
            return u32::from_le_bytes(value);
        }
        let word = match register & !3 {
            0x00 => self.access(locality) as u32,
            0x08 => self.interrupts,
            0x0c | 0x10 => 0,
            0x14 => ABILITIES,
            0x18 if mine => self.status(),
            0x30 => INTERFACE,
            0xf00 => MAKER,
            0xf04 => 1,
            _ => u32::MAX,
        };
        word >> ((register & 3) * 8)
    }

    /// Returns whether a command is complete and shall run.
    fn write(&mut self, offset: u64, size: u8, value: u32) -> bool {
        let locality = (offset >> 12) as u8;
        let register = offset & 0xfff;
        if register == 0 {
            self.write_access(locality, value as u8);
            return false;
        }
        if self.active != Some(locality) {
            return false;
        }
        match register {
            0x08 => self.interrupts = value & 0x8000_009f,
            0x18 => {
                if value & CANCEL != 0 && matches!(self.stage, Stage::Command(_)) {
                    self.stage = Stage::Idle;
                } else if value & READY != 0 {
                    self.stage = Stage::Ready;
                } else if value & GO != 0 {
                    return matches!(self.stage, Stage::Command(_)) && !self.expects();
                } else if value & RETRY != 0 {
                    if let Stage::Answer(_, at) = &mut self.stage {
                        *at = 0;
                    }
                }
            }
            0x24..=0x27 | 0x80..=0xbf => {
                for byte in value.to_le_bytes().into_iter().take(size as usize) {
                    if !self.expects() {
                        break;
                    }
                    match &mut self.stage {
                        Stage::Command(bytes) if bytes.len() < libtpm::MAX_MESSAGE => bytes.push(byte),
                        // Longer than any command. The chip refuses it.
                        Stage::Command(_) => {}
                        stage => *stage = Stage::Command(alloc::vec![byte]),
                    }
                }
            }
            _ => {}
        }
        false
    }
}

/// The chip of one machine with its file. Copies share the same chip.
#[derive(Clone)]
pub(super) struct Chip {
    file: String,
    interface: Interface,
    tpm: Rc<RefCell<libtpm::Tpm>>,
    changed: Option<(Vec<u8>, u32)>,
}

impl core::fmt::Debug for Chip {
    // The state holds secrets.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Chip({})", self.file)
    }
}

impl PartialEq for Chip {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.tpm, &other.tpm) && self.interface == other.interface
    }
}
impl Eq for Chip {}

/// The file gets the state after this time without a change.
const QUIET_MS: u32 = 200;

impl Chip {
    pub(super) fn new(file: &str, state: Option<&[u8]>, entropy: fn(&mut [u8])) -> (Self, bool) {
        let (tpm, known) = libtpm::Tpm::new(state, entropy);
        let chip = Self {
            file: file.into(),
            interface: Interface::default(),
            tpm: Rc::new(RefCell::new(tpm)),
            changed: None,
        };
        (chip, known)
    }

    fn access(&mut self, offset: u64, size: u8, write: Option<u32>, now: u32) -> Option<u32> {
        let Some(value) = write else { return Some(self.interface.read(offset, size)) };
        if self.interface.write(offset, size, value) {
            let locality = self.interface.active.unwrap_or(0);
            if let Stage::Command(command) = &self.interface.stage {
                let mut tpm = self.tpm.borrow_mut();
                let answer = tpm.execute(command, locality, now as u64);
                self.interface.stage = Stage::Answer(answer, 0);
                if let Some(state) = tpm.changes() {
                    self.changed = Some((state, now));
                }
            }
        }
        None
    }

    fn take(&mut self, now: u32, last: bool) -> Option<Vec<u8>> {
        let since = self.changed.as_ref()?.1;
        if !last && now.wrapping_sub(since) < QUIET_MS {
            return None;
        }
        self.changed.take().map(|(state, _)| state)
    }

    /// Writes a new state to the file. A crash in between leaves either the
    /// old or the new one.
    #[cfg(not(target_os = "linux"))]
    pub(super) fn save(&mut self, last: bool) {
        let Some(state) = self.take(anyos_std::sys::uptime_ms(), last) else { return };
        let fresh = alloc::format!("{}.new", self.file);
        if anyos_std::fs::write_bytes(&fresh, &state).is_err()
            || anyos_std::fs::rename(&fresh, &self.file) == u32::MAX
        {
            anyos_std::println!("AVM: cannot save the state of the security chip");
        }
    }
}

/// Opens the chip of a machine, or makes a new one if there is no file yet. A
/// damaged file stays as it is, because it may hold the key of a disk.
#[cfg(not(target_os = "linux"))]
pub(super) fn open(file: &str) -> Result<Option<Chip>, super::VmError> {
    if file.is_empty() {
        return Ok(None);
    }
    fn entropy(out: &mut [u8]) {
        if !anyos_std::sys::random_strong(out) {
            anyos_std::println!("AVM: no safe random numbers for the security chip");
            anyos_std::process::exit(1);
        }
    }
    let state = anyos_std::fs::read_to_vec(file).ok().filter(|state| !state.is_empty());
    let (chip, known) = Chip::new(file, state.as_deref(), entropy);
    if state.is_some() && !known {
        return Err(super::VmError::InvalidState("the file of the security chip is damaged"));
    }
    Ok(Some(chip))
}

#[cfg(not(target_os = "linux"))]
pub(super) fn handle(
    instance: &mut super::VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &super::VmExitInfo,
) -> Result<bool, super::VmError> {
    if instance.tpm.is_none()
        || exit.reason != super::exit_reason::EPT_VIOLATION
        || exit.guest_phys_addr.wrapping_sub(BASE) >= BYTES
    {
        return Ok(false);
    }
    super::mmio::handle_mmio_exit(instance, vcpu, exit, |instance, access| {
        let Some(chip) = &mut instance.tpm else { return Ok(None) };
        let write = (access.is_read == 0).then_some(access.io_data as u32);
        let offset = access.guest_phys_addr - BASE;
        Ok(chip.access(offset, access.access_size, write, anyos_std::sys::uptime_ms()))
    })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chip() -> Chip {
        Chip::new("/a.tpm", None, |out| out.iter_mut().zip(1..).for_each(|(byte, i)| *byte = i)).0
    }

    /// The steps of a driver: get the turn, send, start, fetch the answer.
    fn send(chip: &mut Chip, command: &[u8]) -> Vec<u8> {
        chip.access(0x18, 1, Some(READY), 0);
        assert_eq!(chip.access(0x18, 1, None, 0), Some(chip.interface.status()));
        assert_ne!(chip.interface.status() & READY, 0);
        for (at, byte) in command.iter().enumerate() {
            assert!(at == 0 || chip.interface.status() & EXPECT != 0);
            chip.access(0x24, 1, Some(*byte as u32), 0);
        }
        assert_eq!(chip.interface.status() & EXPECT, 0);
        chip.access(0x18, 1, Some(GO), 0);
        let mut answer = Vec::new();
        while chip.interface.status() & AVAILABLE != 0 {
            answer.push(chip.access(0x24, 1, None, 0).unwrap() as u8);
        }
        answer
    }

    const STARTUP: [u8; 12] = [0x80, 1, 0, 0, 0, 12, 0, 0, 1, 0x44, 0, 0];

    #[test]
    fn a_driver_starts_the_chip() {
        let mut chip = chip();
        assert_eq!(chip.access(0xf00, 4, None, 0), Some(MAKER));
        // Without its turn, a driver sees nothing and changes nothing.
        assert_eq!(chip.access(0x18, 4, None, 0), Some(u32::MAX));
        chip.access(0x18, 1, Some(READY), 0);
        assert_eq!(chip.interface.stage, Stage::Idle);
        chip.access(0, 1, Some(REQUEST as u32), 0);
        assert_eq!(chip.access(0, 1, None, 0), Some((VALID | ACTIVE | NOT_ESTABLISHED) as u32));
        // The number of bytes at once lies in the middle of the register.
        assert_eq!(chip.access(0x19, 2, None, 0).unwrap() & 0xffff, 64);
        assert_eq!(chip.access(0x1b, 1, None, 0), Some(FAMILY_2 >> 24));

        assert_eq!(send(&mut chip, &STARTUP), [0x80, 1, 0, 0, 0, 10, 0, 0, 0, 0]);
        chip.access(0x18, 1, Some(RETRY), 0);
        assert_eq!(chip.access(0x24, 4, None, 0), Some(u32::from_le_bytes([0x80, 1, 0, 0])));
        assert_eq!(chip.take(100, false), None);
        let state = chip.take(200, false).unwrap();
        assert!(chip.take(9000, true).is_none());
        assert!(Chip::new("", Some(&state), |_| {}).1);
        assert!(!Chip::new("", Some(&state[1..]), |_| {}).1);
    }

    #[test]
    fn localities_take_turns() {
        let mut bus = Interface::default();
        bus.write(0, 1, REQUEST as u32);
        bus.write(0x2000, 1, REQUEST as u32);
        assert_eq!(bus.access(0) & (ACTIVE | PENDING), ACTIVE | PENDING);
        assert_eq!(bus.access(2) & (ACTIVE | REQUEST), REQUEST);
        bus.write(0, 1, ACTIVE as u32);
        assert_eq!((bus.active, bus.waiting), (Some(2), 0));
        // A lower one cannot take the turn away, a higher one can.
        bus.write(0x1000, 1, SEIZE as u32);
        assert_eq!(bus.active, Some(2));
        bus.write(0x3000, 1, SEIZE as u32);
        assert_eq!((bus.active, bus.access(2) & SEIZED), (Some(3), SEIZED));
        bus.write(0x2000, 1, SEIZED as u32);
        assert_eq!(bus.access(2) & SEIZED, 0);
    }

    #[test]
    fn a_wild_guest_gets_no_further() {
        let mut chip = chip();
        chip.access(0, 1, Some(REQUEST as u32), 0);
        // A length beyond all limits never becomes complete.
        chip.access(0x18, 1, Some(READY), 0);
        for byte in [0x80, 1, 0xff, 0xff, 0xff, 0xff] {
            chip.access(0x24, 1, Some(byte), 0);
        }
        for _ in 0..3000 {
            chip.access(0x24, 4, Some(0), 0);
        }
        chip.access(0x18, 1, Some(GO), 0);
        assert!(matches!(&chip.interface.stage, Stage::Command(bytes) if bytes.len() == libtpm::MAX_MESSAGE));
        // A length that is shorter than its own field.
        chip.access(0x18, 1, Some(READY), 0);
        for byte in [0x80, 1, 0, 0, 0, 0, 9, 9, 9] {
            chip.access(0x24, 1, Some(byte), 0);
        }
        chip.access(0x18, 1, Some(GO), 0);
        assert!(matches!(&chip.interface.stage, Stage::Answer(bytes, 0) if bytes.len() == 10));
        for offset in 0..BYTES {
            for size in [1, 2, 4] {
                chip.access(offset, size, None, 0);
                chip.access(offset, size, Some(0x5a5a_5a5a), 0);
            }
        }
    }
}
