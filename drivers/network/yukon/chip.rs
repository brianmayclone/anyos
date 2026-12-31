//! Start and stop of the Marvell Yukon 2 on PCI Express.
//!
//! The order of the steps and the known faults were taken from the behaviour
//! that the BSD and Linux drivers document. No code comes from there.
use super::{
    port::{self, Link},
    registers::*,
};
use crate::drivers::network::bus::{Bus, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// 88E8055, 88E8056
    EcUltra,
    /// 88E8058, 88E8070, 88E8071 and 88E8072
    Extreme,
    /// 88E8050, 88E8052, 88E8053
    Ec,
    /// 88E8035 to 88E8039
    Fe,
    /// 88E8040, 88E8042, 88E8048
    FePlus,
    Supreme,
    /// 88E8057
    Ultra2,
    /// 88E8059
    Optima,
}
use Family::*;

#[derive(Clone, Copy, Debug)]
pub struct Kind {
    pub family: Family,
    pub revision: u8,
}

impl Kind {
    /// 100 Mbit/s at most
    pub fn slow(&self) -> bool {
        matches!(self.family, Fe | FePlus)
    }
    /// The state of a received frame may be wrong.
    pub fn unsure(&self) -> bool {
        self.family == FePlus && self.revision == 0
    }
    /// Ticks in a microsecond
    fn clock(&self) -> u32 {
        match self.family {
            Fe => 100,
            FePlus => 50,
            _ => 125,
        }
    }
    /// Units for power saving and encryption of the newer ones
    fn newer(&self) -> bool {
        !matches!(self.family, Ec | Fe)
    }
    fn encrypts(&self) -> bool {
        matches!(self.family, Extreme | Supreme)
    }
}

/// Bus addresses of the rings, and the last entry of each
#[derive(Clone, Copy)]
pub struct Places {
    pub receive: (u64, u16),
    pub send: (u64, u16),
    pub report: (u64, u16),
}

pub fn identify<B: Bus>(bus: &mut B) -> Result<Kind> {
    if gone(bus) {
        return Err("the chip does not answer");
    }
    // Without its clocks no other register tells the truth.
    bus.write8(CONFIG_WRITE, 2);
    bus.write32(CONFIG + 0x80, 0);
    bus.write8(CONFIG_WRITE, 1);
    bus.write16(CONTROL, CONTROL_RUN);
    let revision = bus.read8(REVISION) >> 4;
    let family = match bus.read8(CHIP) {
        0xb4 => EcUltra,
        0xb5 => Extreme,
        0xb6 if revision == 0 => return Err("the first revision of this chip is not supported"),
        0xb6 => Ec,
        0xb7 => Fe,
        0xb8 => FePlus,
        0xb9 => Supreme,
        0xba => Ultra2,
        0xbc => Optima,
        _ => return Err("this chip is not known"),
    };
    if matches!(bus.read8(MEDIUM), b'L' | b'S' | b'P') {
        return Err("adapters for fibre are not supported");
    }
    Ok(Kind { family, revision })
}

pub fn gone<B: Bus>(bus: &B) -> bool {
    bus.read32(WHO) == u32::MAX
}

fn no_management<B: Bus>(bus: &mut B, kind: &Kind) {
    if matches!(kind.family, Ultra2 | Optima) {
        return;
    }
    if kind.encrypts() {
        bus.write32(WATCHDOG, 0);
        let state = bus.read16(MANAGEMENT);
        bus.write16(MANAGEMENT, state & !(3 << 8 | 3 << 3 | 3));
        bus.write32(WATCHDOG, 0);
    } else {
        bus.write8(MANAGEMENT, 1 << 3);
    }
    bus.write16(CONTROL, CONTROL_NO_MANAGEMENT);
}

fn power<B: Bus>(bus: &mut B, kind: &Kind) {
    // From the main supply, not from the one for sleep
    bus.write8(POWER, 1 << 7 | 1 << 5 | 1 << 2 | 1 << 1);
    bus.write32(CLOCK_DIVIDER, 1);
    bus.write8(CLOCK_GATES, 0);
    if kind.newer() {
        bus.write32(CONFIG + 0x80, 0);
        let saving = bus.read32(CONFIG + 0x84);
        bus.write32(CONFIG + 0x84, saving & 0xf000);
        let supply = bus.read32(CONFIG + 0x88);
        bus.write32(CONFIG + 0x88, supply & 3 << 27);
        bus.write32(CONFIG + 0x94, 0);
        bus.write16(CONTROL, CONTROL_WAKE);
        // The report may overtake the frame otherwise.
        bus.change32(PINS, 0, 1 << 13);
        bus.read32(PINS);
    }
    // Wake both ports: neither powered down nor in deep sleep
    bus.change32(CONFIG + 0x40, 0xf << 26, 0);
    bus.write16(LINK_CONTROL, 1);
    bus.write16(LINK_CONTROL, 2);
}

fn reset_mac<B: Bus>(bus: &mut B, kind: &Kind) {
    bus.write32(MAC_CONTROL, 1);
    bus.write32(MAC_CONTROL, 2);
    bus.write32(MAC_CONTROL, 1 << 4 | 1 << 2);
    if kind.encrypts() {
        bus.write32(MAC_CONTROL, 1 << 13 | 1 << 11 | 1 << 9);
    }
}

fn reset<B: Bus>(bus: &mut B, kind: &Kind) -> Result<()> {
    no_management(bus, kind);
    bus.write16(CONTROL, CONTROL_RESET);
    bus.wait_us(10);
    bus.write16(CONTROL, CONTROL_RUN);
    bus.write8(CONFIG_WRITE, 2);
    bus.write16(CONTROL, CONTROL_MASTER_RUN);
    // Faults of the link in the past
    bus.write32(CONFIG + 0x104, u32::MAX);
    power(bus, kind);
    bus.write8(PORT_CONTROL, 1);
    bus.wait_us(1000);
    bus.write8(PORT_CONTROL, 2);
    reset_mac(bus, kind);
    if kind.family == Supreme && kind.revision > 1 {
        bus.write32(CONFIG + 0x80, 1 << 17);
    }
    if kind.family == Optima && kind.revision == 0 {
        // The port of the link must not lose its power.
        bus.write32(LINK_PORT, 0x0080_0080);
    }
    if kind.family == Optima {
        // How long the port looks for a cable before it saves power
        bus.write16(CONFIG + 0x168, if kind.revision == 0 { 0xa1 } else { 0x31 });
        bus.write32(LINK_PORT, 1 << 30 | 8 << 16);
    }
    bus.write8(CONFIG_WRITE, 1);
    bus.write16(CONTROL, CONTROL_LIGHT);

    // Timers and helpers that are not used
    bus.write32(SERIAL_EVENT, 1);
    for (at, stop) in [(TIMER, 2), (TIMER, 1), (POLLING, 1), (TIME_STAMPS, 2), (TIME_STAMPS, 1)] {
        bus.write8(at, stop);
    }
    if !kind.newer() {
        bus.write16(MEMORY_GATE, 1);
        bus.write16(MEMORY_GATE, 2);
        for at in 0..12 {
            bus.write8(MEMORY_WAIT + at, 36);
        }
    }
    silence(bus);
    if gone(bus) { Err("the chip does not leave its reset") } else { Ok(()) }
}

/// No interrupts
pub fn silence<B: Bus>(bus: &mut B) {
    bus.write32(FAULT_MASK, 0);
    bus.write32(MASK, 0);
    bus.read32(MASK);
}
/// Interrupts for new entries in the report
pub fn listen<B: Bus>(bus: &mut B) {
    bus.write32(MASK, EVENT_REPORT);
    bus.read32(MASK);
    bus.write32(RELEASE, 2);
}

fn put_place<B: Bus>(bus: &mut B, at: u32, address: u64) {
    bus.write32(at, address as u32);
    bus.write32(at + 4, (address >> 32) as u32);
}

fn open_report<B: Bus>(bus: &mut B, kind: &Kind, (address, last): (u64, u16)) {
    bus.write32(REPORT, REPORT_RESET);
    bus.write32(REPORT, REPORT_RUN);
    put_place(bus, REPORT_PLACE, address);
    bus.write16(REPORT_LAST, last);
    bus.write16(REPORT_SENT, 10);
    bus.write8(REPORT_LEVEL, 16);
    bus.write8(REPORT_EVENT_LEVEL, 16);
    // Microseconds until a few entries are reported as well
    for (at, time) in [(SENT_TIME, 1000), (EVENT_TIME, 20), (LEVEL_TIME, 100)] {
        bus.write32(at, kind.clock() * time);
    }
    bus.write32(REPORT, REPORT_ON);
    for timer in [SENT_TIMER, LEVEL_TIMER, EVENT_TIMER] {
        bus.write8(timer, TIMER_START);
    }
}

fn open_mac<B: Bus>(bus: &mut B, kind: &Kind, mac: [u8; 6]) {
    reset_mac(bus, kind);
    bus.write16(MODE, 0);
    bus.read8(MAC_EVENTS);
    bus.write8(MAC_EVENT_MASK, 0);
    // Only frames for this address, all groups. The checksum is cut off.
    for at in 0..4 {
        bus.write16(FILTER + at * 4, u16::MAX);
    }
    bus.write16(RX_CONTROL, 7 << 13);
    bus.write16(TX_CONTROL, 4 << 10);
    bus.write16(TX_PAUSE, u16::MAX);
    bus.write16(TX_TIMING, 3 << 14 | 0xb << 9 | 0x1c << 4 | 4);
    bus.write16(SERIAL_MODE, SERIAL | GAP_GIGABIT);
    for at in 0..6 {
        let pair = at as usize % 3 * 2;
        bus.write16(OWN_ADDRESS + at * 4, u16::from_le_bytes([mac[pair], mac[pair + 1]]));
    }
    for at in 0..3 {
        bus.write16(COUNTER_MASKS + at * 4, 0);
    }
}

const SERIAL: u16 = 4 << 11 | 1 << 9;
/// Between two frames
const GAP_GIGABIT: u16 = 0x1e;
const GAP: u16 = 0x18;
/// Longest frame with a tag, rounded up to 8 bytes
const LONGEST: u16 = 1520;

fn open_fifos<B: Bus>(bus: &mut B, kind: &Kind, memory: bool) {
    bus.write32(RX_FIFO, FIFO_RESET);
    bus.write32(RX_FIFO, FIFO_RUN);
    let overrun = if matches!(kind.family, FePlus | Extreme) { 1 << 19 } else { 0 };
    bus.write32(RX_FIFO, FIFO_ON | 1 << 7 | overrun);
    // Frames with an error end here.
    bus.write16(RX_FLUSH, RX_BAD as u16);
    // One word more than usual, or a pause frame hangs the receiver.
    bus.write16(RX_FLUSH_LEVEL, if kind.unsure() { 0x178 } else { 11 });
    // A frame longer than its buffer hangs the receiver, so cut it. The report
    // shows that it is not whole.
    bus.write16(RX_CUT, (LONGEST - 8) / 4);
    bus.write32(RX_FIFO, 1 << 27);
    bus.write32(TX_FIFO, FIFO_RESET);
    bus.write32(TX_FIFO, FIFO_RUN);
    bus.write32(TX_FIFO, FIFO_ON);
    // Tags of virtual networks stay in the frame.
    bus.write32(RX_FIFO, 1 << 24);
    bus.write32(TX_FIFO, 1 << 24);
    if !memory {
        bus.write16(RX_PAUSE_LOW, 0x60);
        bus.write16(RX_PAUSE_HIGH, 0x80);
        // Send only once the whole frame has arrived.
        bus.write32(TX_FIFO, 1 << 30);
    }
    if kind.unsure() {
        bus.change32(TX_FIFO_END, 3, 0);
    }
    if kind.encrypts() {
        bus.write32(RX_FIFO, 1 << 22);
    }
}

/// Two thirds of the memory for receiving. Places count in 8 bytes.
fn divide<B: Bus>(bus: &mut B, size: u32) {
    let receive = size * 2 / 3 & !1023;
    for (queue, from, to) in [(RECEIVE, 0, receive), (SEND, receive, size)] {
        bus.write8(queue.buffer_control(), BUFFER_RUN);
        for (at, value) in [(0, from / 8), (4, to / 8 - 1), (8, from / 8), (12, from / 8)] {
            bus.write32(queue.buffer(at), value);
        }
        if from == 0 {
            bus.write32(queue.buffer(0x10), to / 8 * 3 / 4);
            bus.write32(queue.buffer(0x14), to / 8 / 2);
            // Receiving goes first while there is little room.
            bus.write32(queue.buffer(0x18), to / 8 * 3 / 4);
            bus.write32(queue.buffer(0x1c), to / 8 / 2);
        } else {
            bus.write8(queue.buffer_control(), BUFFER_WHOLE_FRAMES);
        }
        bus.write8(queue.buffer_control(), BUFFER_ON);
        bus.read8(queue.buffer_control());
    }
}

fn open_queue<B: Bus>(bus: &mut B, queue: Queue, (address, last): (u64, u16)) {
    bus.write32(queue.fetcher(), 1);
    bus.write32(queue.fetcher(), 2);
    put_place(bus, queue.place(), address);
    bus.write16(queue.last(), last);
    bus.write32(queue.fetcher(), 1 << 3);
    bus.read32(queue.fetcher());
}

/// The result of a frame as the MAC reports it
pub const RX_BAD: u32 = 0x18fb;
pub const RX_GOOD: u32 = 1 << 8;

/// From an unknown state to one that waits for a partner on the cable
pub fn start<B: Bus>(bus: &mut B, kind: &Kind, places: Places) -> Result<[u8; 6]> {
    stop(bus);
    bus.write16(CONTROL, CONTROL_RUN);
    reset(bus, kind)?;
    let mac = core::array::from_fn(|i| bus.read8(ADDRESS + i as u32));
    if mac[0] & 1 != 0 || mac == [0; 6] {
        return Err("no usable hardware address");
    }
    let memory = u32::from(bus.read8(MEMORY)) * 4096;
    open_report(bus, kind, places.report);
    open_mac(bus, kind, mac);
    open_fifos(bus, kind, memory != 0);
    bus.write8(SEND_ARBITER, 1 << 6 | 1 << 4 | 1 << 2);
    bus.write8(SEND_ARBITER, 1 << 1);
    if memory != 0 {
        divide(bus, memory);
    }
    bus.write8(SEND_TIMED.buffer_control(), BUFFER_RESET);
    for queue in [SEND, RECEIVE] {
        for step in [0x16, 0xd28, 0x80] {
            bus.write32(queue.state(), step);
        }
        bus.write16(queue.level(), 0x600);
    }
    match (kind.family, kind.revision) {
        (EcUltra, 1) => bus.write16(SEND.almost_empty(), 0x1a0),
        (EcUltra, 2..) => bus.write32(RECEIVE.test(), 1 << 24),
        (Extreme, 2) => bus.write32(SEND.test(), 1 << 31),
        _ => {}
    }
    // Neither checksums nor hashes
    bus.write32(RECEIVE.state(), 1 << 14 | 1 << 12);
    open_queue(bus, SEND, places.send);
    open_queue(bus, RECEIVE, places.receive);
    port::start(bus, kind)?;
    Ok(mac)
}

/// After this the chip no longer writes into memory.
pub fn stop<B: Bus>(bus: &mut B) {
    if gone(bus) {
        return;
    }
    // Registers of a chip in its reset cannot be used.
    bus.write16(CONTROL, CONTROL_RUN);
    silence(bus);
    mac_off(bus);
    bus.write32(SEND.state(), MOVER_STOP);
    bus.until(1000, 1, |b| b.read32(SEND.state()) & (MOVER_STOP | MOVER_IDLE) != 0);
    bus.write8(SEND.buffer_control(), BUFFER_RESET | BUFFER_OFF);
    bus.write8(SEND_ARBITER, 1);
    // Reception stops in front of its memory. What has been fetched from
    // there still has to arrive.
    bus.write8(RECEIVE.buffer_control(), BUFFER_OFF);
    bus.until(1000, 1, |b| b.read8(RECEIVE.buffer(0x46)) == b.read8(RECEIVE.buffer(0x4a)));
    for (queue, fifo) in [(SEND, TX_FIFO), (RECEIVE, RX_FIFO)] {
        bus.write32(queue.state(), MOVER_RESET | MOVER_FIFO_RESET);
        bus.write32(queue.fetcher(), 1);
        bus.write8(queue.buffer_control(), BUFFER_RESET);
        bus.write32(fifo, FIFO_RESET);
    }
    bus.write32(REPORT, REPORT_RESET);
    bus.read32(REPORT);
    bus.write16(CONTROL, CONTROL_RESET);
    bus.read16(CONTROL);
    bus.wait_us(100);
}

fn mac_off<B: Bus>(bus: &mut B) {
    let mode = bus.read16(MODE);
    bus.write16(MODE, mode & !(MODE_SEND | MODE_RECEIVE));
    bus.read16(MODE);
}

/// Set speed and duplex, or stop without a partner.
pub fn follow<B: Bus>(bus: &mut B, link: Option<Link>) {
    let Some(link) = link else { return mac_off(bus) };
    let speed = match link.speed {
        1000 => 1 << 7 | 1 << 3,
        100 => 1 << 3,
        _ => 0,
    };
    bus.write16(SERIAL_MODE, SERIAL | if link.speed == 1000 { GAP_GIGABIT } else { GAP });
    // No pause frames, and nothing the MAC decides by itself
    let fixed = 1 << 13 | 1 << 4 | 7;
    bus.write16(MODE, fixed | speed | u16::from(link.full) << 5 | MODE_SEND | MODE_RECEIVE);
    bus.read16(MODE);
    bus.write32(MAC_CONTROL, 1 << 2);
}

/// Both directions are on.
pub fn works<B: Bus>(bus: &B) -> bool {
    let on = MODE_SEND | MODE_RECEIVE;
    bus.read16(MODE) & on == on
}

/// What waits inside the receiver: place and level of its two stores
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held([(u32, u8); 2]);

pub fn held<B: Bus>(bus: &B) -> Held {
    Held([
        (bus.read32(RX_FIFO_AT), bus.read8(RX_FIFO_LEVEL)),
        (bus.read8(RECEIVE.fifo_at()).into(), bus.read8(RECEIVE.fifo_level())),
    ])
}
impl Held {
    /// Frames lie there and nobody fetches them. For two looks between which
    /// no frame arrived.
    pub fn stuck_since(&self, before: &Held) -> bool {
        self.0.iter().zip(&before.0).any(|(now, old)| now.0 == old.0 && now.1 != 0 && now.1 >= old.1)
    }
}
/// Only chips with a memory of their own are known to stop receiving.
pub fn may_stall<B: Bus>(bus: &B) -> bool {
    bus.read8(MEMORY) != 0
}

/// Without this a memory that ran over or empty stays so.
pub fn clear_faults<B: Bus>(bus: &mut B) {
    let seen = bus.read8(MAC_EVENTS);
    if seen & 1 << 1 != 0 {
        bus.write32(RX_FIFO, RX_OVERRUN_SEEN);
    }
    if seen & 1 << 3 != 0 {
        bus.write32(TX_FIFO, TX_UNDERRUN_SEEN);
    }
}

/// For the interrupt. Holds the next one back until `release` if it is ours.
pub fn event<B: Bus>(bus: &mut B) -> bool {
    let seen = bus.read32(EVENTS);
    if seen == u32::MAX {
        return false;
    }
    if seen & EVENT_REPORT == 0 {
        release(bus);
        return false;
    }
    // Before the report is read: a later entry raises the next event.
    bus.write32(REPORT, REPORT_SEEN);
    true
}
pub fn release<B: Bus>(bus: &mut B) {
    bus.write32(RELEASE, 2);
}
