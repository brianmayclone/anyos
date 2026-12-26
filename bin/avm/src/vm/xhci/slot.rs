//! The guest's view of the devices: slots, endpoints and the commands for them,
//! chapters 4.5 to 4.8. Contexts are 32 bytes long.
use super::{
    device::Ask,
    ring::{read32, read64, write32, Ring, Trb},
    transfer::Work,
    Controller, PORTS,
};

pub(super) const SLOTS: usize = 8;

pub(super) const SUCCESS: u8 = 1;
pub(super) const FAILED: u8 = 4;
pub(super) const WRONG: u8 = 5;
pub(super) const REFUSED: u8 = 6;
pub(super) const NO_BANDWIDTH: u8 = 8;
const NO_SLOTS: u8 = 9;
const NO_SLOT: u8 = 11;
const NO_ENDPOINT: u8 = 12;
pub(super) const LESS: u8 = 13;
const PARAMETER: u8 = 17;
const STATE: u8 = 19;
pub(super) const STOPPED: u8 = 26;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum State {
    Running = 1,
    Halted = 2,
    Stopped = 3,
    Error = 4,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Endpoint {
    pub state: State,
    pub ring: Ring,
    /// The guest has put something into the ring.
    pub rung: bool,
    /// It goes on after a stop, maybe with something else.
    pub resumed: bool,
    /// The transfer that is with the device
    pub work: Option<Work>,
    /// Bytes since the last report with a sum, chapter 4.11.5.2
    pub sum: u32,
}

impl Endpoint {
    fn new(ring: Ring) -> Self {
        Self { state: State::Running, ring, rung: false, resumed: false, work: None, sum: 0 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Slot {
    pub enabled: bool,
    /// Port of its device, counted from 1, once it has an address
    pub port: usize,
    /// Where the guest reads its state
    pub context: u64,
    /// By their number for doorbells. The first two are 0 and the control endpoint.
    pub endpoints: [Option<Endpoint>; 32],
}

/// Number of an endpoint as devices use it
pub(super) fn address(number: usize) -> u8 {
    (number / 2) as u8 | ((number & 1) as u8) << 7
}

const ENABLE: u8 = 9;
const DISABLE: u8 = 10;
const ADDRESS: u8 = 11;
const CONFIGURE: u8 = 12;
const EVALUATE: u8 = 13;
const RESET_ENDPOINT: u8 = 14;
const STOP_ENDPOINT: u8 = 15;
const MOVE_ENDPOINT: u8 = 16;
const RESET: u8 = 17;
const NOTHING: u8 = 23;

/// What a command finds wrong. No memory where the guest says so ends here too.
type Done = Result<(), u8>;

fn known(value: Option<u32>) -> Result<u32, u8> {
    value.ok_or(WRONG)
}

impl Controller {
    /// Returns the result and the slot that the report names.
    pub(super) fn command(&mut self, trb: &Trb, ram: &mut [u8]) -> (u8, u8) {
        let number = (trb.control >> 24) as u8;
        if trb.kind() == ENABLE {
            let Some(free) = self.slots.iter().position(|s| !s.enabled) else { return (NO_SLOTS, 0) };
            self.slots[free] = Slot { enabled: true, ..Slot::default() };
            return (SUCCESS, free as u8 + 1);
        }
        if trb.kind() == NOTHING {
            return (SUCCESS, 0);
        }
        let slot = (number as usize).wrapping_sub(1);
        if !self.slots.get(slot).is_some_and(|s| s.enabled) {
            return (NO_SLOT, number);
        }
        let endpoint = (trb.control >> 16 & 31) as usize;
        let flag = trb.has(1 << 9);
        let done = match trb.kind() {
            // No sum of this and a number of ours can overflow then.
            ADDRESS | CONFIGURE | EVALUATE if trb.parameter >= ram.len() as u64 => Err(WRONG),
            DISABLE => {
                self.forget(slot, 1);
                self.set_state(slot, ram, 0, 0);
                self.slots[slot] = Slot::default();
                Ok(())
            }
            ADDRESS => self.give_address(slot, trb.parameter & !15, flag, ram),
            CONFIGURE => self.configure(slot, trb.parameter & !15, flag, ram),
            EVALUATE => self.evaluate(slot, trb.parameter & !15, ram),
            RESET => {
                if self.slots[slot].port == 0 {
                    Err(STATE)
                } else {
                    self.forget(slot, 2);
                    self.set_state(slot, ram, 1, 0);
                    Ok(())
                }
            }
            RESET_ENDPOINT | STOP_ENDPOINT | MOVE_ENDPOINT => self.steer(slot, endpoint, trb, ram),
            _ => Err(WRONG),
        };
        (done.err().unwrap_or(SUCCESS), number)
    }

    /// Give up the endpoints of a slot from this one on.
    pub(super) fn forget(&mut self, slot: usize, from: usize) {
        for number in from..32 {
            self.drop_work(slot, number);
            self.slots[slot].endpoints[number] = None;
        }
    }

    fn drop_work(&mut self, slot: usize, number: usize) {
        let port = self.slots[slot].port;
        let work = self.slots[slot].endpoints[number].as_mut().and_then(|e| e.work.take());
        if let Some(work) = work.filter(|w| w.answer.is_none()) {
            self.ask(port, Ask::Cancel(work.id));
        }
    }

    /// State and address of a slot, for the guest to read.
    fn set_state(&self, slot: usize, ram: &mut [u8], state: u32, address: u32) {
        let context = self.slots[slot].context;
        if context != 0 {
            let _ = write32(ram, context + 12, state << 27 | address);
        }
    }

    /// The same for an endpoint, with the place where it goes on.
    pub(super) fn show(&self, slot: usize, number: usize, ram: &mut [u8]) {
        let slot = &self.slots[slot];
        let Some(endpoint) = &slot.endpoints[number] else { return };
        let at = slot.context + 32 * number as u64;
        let old = read32(ram, at).unwrap_or(0);
        let _ = write32(ram, at, old & !7 | endpoint.state as u32);
        let _ = write32(ram, at + 8, endpoint.ring.pointer() as u32);
        let _ = write32(ram, at + 12, (endpoint.ring.pointer() >> 32) as u32);
    }

    fn give_address(&mut self, slot: usize, input: u64, only_ready: bool, ram: &mut [u8]) -> Done {
        if known(read32(ram, input + 4))? & 3 != 3 {
            return Err(WRONG);
        }
        let mut words = [0; 8];
        for (i, word) in words.iter_mut().enumerate() {
            *word = known(read32(ram, input + 32 + 4 * i as u64))?;
        }
        let port = (words[1] >> 16 & 0xff) as usize;
        // There are no hubs, so a device is always at a port of its own.
        if words[0] & 0xf_ffff != 0 || port == 0 || port > PORTS {
            return Err(PARAMETER);
        }
        if self.slots.iter().enumerate().any(|(i, s)| i != slot && s.port == port) {
            return Err(PARAMETER);
        }
        let context = read64(ram, self.contexts.checked_add(8 * (slot as u64 + 1)).ok_or(WRONG)?).ok_or(WRONG)? & !63;
        if context == 0 || context.checked_add(1024).is_none_or(|end| end > ram.len() as u64) {
            return Err(WRONG);
        }
        if !self.ports[port - 1].usable() {
            return Err(FAILED);
        }
        // Also what the device was busy with for the slot
        self.forget(slot, 1);
        (self.slots[slot].port, self.slots[slot].context) = (port, context);
        words[3] = if only_ready { 1 << 27 } else { 2 << 27 | (slot as u32 + 1) };
        for (i, word) in words.into_iter().enumerate() {
            known(write32(ram, context + 4 * i as u64, word).map(|_| 0))?;
        }
        self.open(slot, 1, input, ram)
    }

    /// Set an endpoint up as the guest describes it.
    fn open(&mut self, slot: usize, number: usize, input: u64, ram: &mut [u8]) -> Done {
        let (from, to) = (input + 32 * (number as u64 + 1), self.slots[slot].context + 32 * number as u64);
        let mut words = [0; 8];
        for (i, word) in words.iter_mut().enumerate() {
            *word = known(read32(ram, from + 4 * i as u64))?;
        }
        let kind = words[1] >> 3 & 7;
        let expected = match number {
            1 => kind == 4,
            // Kinds from 5 on are inputs.
            _ => kind != 0 && kind != 4 && (kind > 4) == (number & 1 != 0),
        };
        // No streams, and a size that a packet can have
        if !expected || words[0] >> 10 & 31 != 0 || words[1] >> 16 == 0 {
            return Err(PARAMETER);
        }
        // Sound and pictures need times that nobody can promise here.
        if kind & 3 == 1 {
            return Err(NO_BANDWIDTH);
        }
        words[0] = words[0] & !7 | State::Running as u32;
        for (i, word) in words.into_iter().enumerate() {
            known(write32(ram, to + 4 * i as u64, word).map(|_| 0))?;
        }
        let ring = Ring::new(words[2] as u64 | (words[3] as u64) << 32);
        self.slots[slot].endpoints[number] = Some(Endpoint::new(ring));
        Ok(())
    }

    fn configure(&mut self, slot: usize, input: u64, nothing: bool, ram: &mut [u8]) -> Done {
        if self.slots[slot].endpoints[1].is_none() {
            return Err(STATE);
        }
        let context = self.slots[slot].context;
        let (drop, add) = if nothing {
            (!3, 0)
        } else {
            (known(read32(ram, input))?, known(read32(ram, input + 4))?)
        };
        if drop & 3 != 0 {
            return Err(WRONG);
        }
        // Nothing changes if one of them cannot be.
        let bandwidth = |number: u64| {
            read32(ram, input + 32 * (number + 1) + 4).is_some_and(|word| word >> 3 & 3 == 1)
        };
        if (2..32).any(|number| add & 1 << number != 0 && bandwidth(number)) {
            return Err(NO_BANDWIDTH);
        }
        for number in (2..32).filter(|n| (drop | add) & 1 << n != 0) {
            self.drop_work(slot, number);
            self.slots[slot].endpoints[number] = None;
            known(write32(ram, context + 32 * number as u64, 0).map(|_| 0))?;
        }
        for number in (2..32).filter(|n| add & 1 << n != 0) {
            self.open(slot, number, input, ram)?;
        }
        let last = (1..32).rev().find(|n| self.slots[slot].endpoints[*n].is_some()).unwrap_or(1) as u32;
        let first = known(read32(ram, context))?;
        let _ = write32(ram, context, first & !(31 << 27) | last << 27);
        self.set_state(slot, ram, if last > 1 { 3 } else { 2 }, slot as u32 + 1);
        Ok(())
    }

    /// Only the size of the first packets matters, and only to the guest.
    fn evaluate(&mut self, slot: usize, input: u64, ram: &mut [u8]) -> Done {
        if self.slots[slot].endpoints[1].is_none() {
            return Err(STATE);
        }
        if known(read32(ram, input + 4))? & 2 != 0 {
            let at = self.slots[slot].context + 32 + 4;
            let (new, old) = (known(read32(ram, input + 64 + 4))?, known(read32(ram, at))?);
            let _ = write32(ram, at, old & 0xffff | new & 0xffff_0000);
        }
        Ok(())
    }

    /// Stop an endpoint, wake it after an error or send it somewhere else.
    fn steer(&mut self, slot: usize, number: usize, trb: &Trb, ram: &mut [u8]) -> Done {
        let port = self.slots[slot].port;
        let endpoint = self.slots[slot].endpoints[number].as_mut().ok_or(NO_ENDPOINT)?;
        match trb.kind() {
            STOP_ENDPOINT => {
                if endpoint.state != State::Running {
                    return Err(STATE);
                }
                endpoint.state = State::Stopped;
                // The device goes on. Most guests look at the ring and want the
                // same transfer to continue then.
                if let Some(first) = endpoint.work.as_ref().map(|w| w.trbs[0]) {
                    self.report(slot, number, &first, first.length() as u32, STOPPED);
                }
            }
            RESET_ENDPOINT => {
                if endpoint.state != State::Halted {
                    return Err(STATE);
                }
                endpoint.state = State::Stopped;
                if number > 1 {
                    self.ask(port, Ask::Clear { endpoint: address(number) });
                }
            }
            _ => {
                if !matches!(endpoint.state, State::Stopped | State::Error) {
                    return Err(STATE);
                }
                endpoint.ring = Ring::new(trb.parameter & !14);
                endpoint.state = State::Stopped;
                endpoint.sum = 0;
                self.drop_work(slot, number);
            }
        }
        self.show(slot, number, ram);
        Ok(())
    }
}
