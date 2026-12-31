//! Start and stop of the NVIDIA nForce network chips.
//!
//! The order of the steps and the known faults were taken from the behaviour
//! that the BSD (nfe) and Linux (forcedeth) drivers document. No code comes
//! from there.
use super::{port::{self, Link}, registers::*};
use crate::drivers::network::bus::{Bus, Result};

/// What differs between the chipsets
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kind {
    pub name: &'static str,
    /// The firmware leaves the address in reverse.
    reversed: bool,
    /// More frames than this at once make the sender stop.
    pub limit: usize,
    gears: bool,
    managed: bool,
    /// Longer gaps for old hubs
    pub stretch: bool,
    /// The RTL8201 at this chip needs a correction.
    pub helps_8201: bool,
    power_bit: bool,
}

const FEW: usize = 16;

pub fn kind(id: u16, revision: u8) -> Option<Kind> {
    let plain = Kind {
        name: "", reversed: false, limit: usize::MAX, gears: false, managed: false,
        stretch: false, helps_8201: false, power_bit: false,
    };
    let few_at_first = if revision < 0xa2 { FEW } else { usize::MAX };
    let late = Kind { gears: true, stretch: true, ..plain };
    Some(match id {
        0x0268 | 0x0269 => Kind { name: "MCP51", reversed: true, power_bit: revision >= 0xa3, ..plain },
        0x0372 | 0x0373 => Kind { name: "MCP55", reversed: true, limit: FEW, managed: true, ..plain },
        0x03e5 | 0x03e6 | 0x03ee | 0x03ef => Kind { name: "MCP61", managed: true, ..plain },
        0x0450..=0x0453 => Kind { name: "MCP65", limit: FEW, gears: true, managed: true, ..plain },
        0x054c..=0x054f => Kind { name: "MCP67", gears: true, managed: true, ..plain },
        0x07dc..=0x07df => Kind { name: "MCP73", managed: true, ..late },
        0x0760..=0x0763 => Kind { name: "MCP77", limit: few_at_first, managed: true, helps_8201: true, ..late },
        0x0ab0..=0x0ab3 => Kind { name: "MCP79", limit: few_at_first, helps_8201: true, ..late },
        0x0d7d => Kind { name: "MCP89", helps_8201: true, ..late },
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug)]
pub struct Chip {
    pub kind: Kind,
    /// Remote management uses the adapter as well.
    pub shared: bool,
    port_ready: bool,
    pub port: port::Port,
}

/// Where the rings are, and their entries
pub struct Places {
    pub receive: u64,
    pub send: u64,
    pub entries: u32,
    pub buffer: u32,
}

pub fn gone<B: Bus>(bus: &B) -> bool {
    bus.read32(ADAPTER) == u32::MAX
}
/// It still runs as it was set up.
pub fn works<B: Bus>(bus: &B) -> bool {
    bus.read32(ADAPTER) & RUNNING != 0 && bus.read32(RECEIVER) & bus.read32(SENDER) & RUN != 0
}

/// Takes the adapter over from the firmware and stops it.
pub fn take_over<B: Bus>(bus: &mut B, kind: Kind) -> Result<Chip> {
    if gone(bus) {
        return Err("no answer");
    }
    // Clocks on, port and chip out of their sleep
    bus.change32(POWER_2, 0x0f15, u32::from(kind.power_bit));
    bus.write32(PORT_EVENT_MASK, 0);
    let (shared, port_ready) = if kind.managed { management(bus) } else { (false, false) };
    let mut chip = Chip { kind, shared, port_ready, port: Default::default() };
    stop(bus, &chip);
    bus.change32(ADAPTER, RUNNING, 0);
    match port::find(bus) {
        Some(port) => chip.port = port,
        None => {
            let_go(bus, &kind);
            return Err("no port found");
        }
    }
    Ok(chip)
}

/// Whether the management uses the adapter, and has set up the port
fn management<B: Bus>(bus: &mut B) -> (bool, bool) {
    const ACTIVE: u32 = 1 << 30 | 1 << 18;
    const THEIRS: u32 = 0x0f00;
    const OURS: u32 = 0xf000;
    const READY: u32 = 1 << 16;
    const FAILED: u32 = 1 << 17;
    /// A second for each question, or starting the computer takes too long
    const PATIENCE: u32 = 100;
    if bus.read32(SENDER) & ACTIVE != ACTIVE {
        return (false, false);
    }
    if !bus.until(PATIENCE, 10_000, |b| b.read32(SENDER) & THEIRS == 0) {
        return (false, false);
    }
    let ours = (0..2).any(|_| {
        bus.change32(SENDER, 0, OURS);
        let got = bus.read32(SENDER) & (OURS | THEIRS) == OURS;
        bus.wait_us(50);
        got
    });
    if !ours {
        return (false, false);
    }
    // It answers by turning a bit over.
    let before = bus.read32(SENDER);
    bus.write32(ASK_VERSION, 1);
    bus.write32(SENDER, before ^ 1 << 20);
    let answered = bus.until(PATIENCE, 10_000, |b| (b.read32(SENDER) ^ before) & READY != 0);
    if !answered || bus.read32(SENDER) & FAILED != 0 {
        return (false, false);
    }
    let shared = bus.read32(VERSION) & 8 == 0 || bus.read32(MANAGEMENT) & 1 << 17 != 0;
    (shared, shared && bus.read32(SENDER) & 0x000f_0000 == 1 << 18)
}

fn engine<B: Bus>(bus: &mut B, chip: &Chip, reg: u32, on: bool) {
    let (clear, set) = match (chip.shared, on) {
        (false, true) => (0, RUN),
        (false, false) => (RUN, 0),
        (true, true) => (PATH_OFF, RUN),
        (true, false) => (0, PATH_OFF),
    };
    bus.change32(reg, clear, set);
    let _ = bus.read32(reg);
}
fn halt<B: Bus>(bus: &mut B, chip: &Chip) {
    engine(bus, chip, SENDER, false);
    bus.until(5_000, 10, |b| b.read32(SENDER_STATE) & 1 == 0);
    engine(bus, chip, RECEIVER, false);
    bus.until(5_000, 10, |b| b.read32(RECEIVER_STATE) & 1 == 0);
    bus.wait_us(100);
}

/// No more access to memory and no interrupts
pub fn stop<B: Bus>(bus: &mut B, chip: &Chip) {
    bus.write32(EVENT_MASK, 0);
    bus.write32(MESSAGE_MASK, 0);
    // A sender that is stopped while it may ask for pauses never starts again.
    bus.write32(PAUSE, 0x0fff_0080);
    bus.change32(DUPLEX, 1, 0);
    halt(bus, chip);
    if !chip.shared {
        bus.write32(SPEED, 0);
        let order = bus.read32(SEND_POLL) & IN_ORDER;
        bus.write32(SEND_POLL, order);
    }
    empty(bus);
    bus.write32(EVENTS, ALL_EVENTS);
}
fn empty<B: Bus>(bus: &mut B) {
    bus.write32(MOVER, FORMAT | 0x14);
    let _ = bus.read32(MOVER);
    bus.wait_us(4);
    bus.write32(MOVER, FORMAT | 0x04);
    let _ = bus.read32(MOVER);
}

/// The address the firmware left here
pub fn address<B: Bus>(bus: &B, kind: &Kind) -> Option<[u8; 6]> {
    let (low, high) = (bus.read32(ADDRESS).to_le_bytes(), bus.read32(ADDRESS + 4).to_le_bytes());
    let mut mac = [low[0], low[1], low[2], low[3], high[0], high[1]];
    if kind.reversed && bus.read32(SEND_POLL) & IN_ORDER == 0 {
        mac.reverse();
    }
    (mac[0] & 1 == 0 && mac != [0; 6]).then_some(mac)
}
fn set_address<B: Bus>(bus: &mut B, mac: [u8; 6]) {
    bus.write32(ADDRESS, u32::from_le_bytes([mac[0], mac[1], mac[2], mac[3]]));
    bus.write32(ADDRESS + 4, u32::from_le_bytes([mac[4], mac[5], 0, 0]));
}

/// The management may use the adapter alone again.
pub fn let_go<B: Bus>(bus: &mut B, kind: &Kind) {
    if kind.managed {
        bus.change32(SENDER, 0xf000, 0);
    }
}

/// Leaves the address as the next driver expects it.
pub fn hand_back<B: Bus>(bus: &mut B, chip: &Chip, mut mac: [u8; 6]) {
    if chip.kind.reversed {
        mac.reverse();
        set_address(bus, mac);
        bus.change32(SEND_POLL, IN_ORDER, 0);
    }
    let_go(bus, &chip.kind);
}

fn everyone<B: Bus>(bus: &mut B, filter: u32) {
    // Any group address, which the network code sorts out
    bus.write32(GROUP, 1);
    bus.write32(GROUP + 4, 0);
    bus.write32(GROUP_MASK, u32::MAX);
    bus.write32(GROUP_MASK + 4, 0xffff);
    bus.write32(FILTER, filter);
}

/// From a stopped chip to one that sends and receives. Interrupts stay off.
pub fn start<B: Bus>(bus: &mut B, chip: &Chip, places: &Places, mac: [u8; 6]) -> Result<()> {
    bus.change32(POWER_2, 0x0f15, u32::from(chip.kind.power_bit));
    if !chip.port_ready {
        port::set_up(bus, chip).ok_or("the port does not answer")?;
    }
    bus.write32(MOVER, FORMAT | 0x14);
    for value in [0xf3, 0] {
        bus.write32(RESET, value);
        let _ = bus.read32(RESET);
        bus.wait_us(64);
    }
    set_address(bus, mac);
    bus.write32(SEND_POLL, if chip.kind.reversed { IN_ORDER } else { 0 });
    everyone(bus, 0);
    for reg in [SENDER, RECEIVER, ADAPTER, SPEED, WAKING] {
        bus.write32(reg, 0);
    }
    bus.write32(PAUSE, 0x0fff_0080);
    empty(bus);
    bus.write32(UNNAMED_6, 0);

    bus.write32(RECEIVE_RING, places.receive as u32);
    bus.write32(RECEIVE_RING_HIGH, (places.receive >> 32) as u32);
    bus.write32(SEND_RING, places.send as u32);
    bus.write32(SEND_RING_HIGH, (places.send >> 32) as u32);
    bus.write32(RING_SIZES, (places.entries - 1) << 16 | (places.entries - 1));
    bus.write32(SPEED, port::word(None));
    bus.write32(WATERMARK, 0x1e0_8000);
    bus.write32(MOVER, FORMAT);
    bus.write32(TAGS, 0);
    let _ = bus.read32(TAGS);
    bus.write32(MOVER, FORMAT | 2);
    if !bus.until(10_000, 5, |b| b.read32(UNNAMED_5) & 1 << 31 != 0) {
        return Err("the rings were not accepted");
    }

    bus.write32(DUPLEX, 0x3b_0f3e);
    for reg in [SENDER_STATE, RECEIVER_STATE] {
        let state = bus.read32(reg);
        bus.write32(reg, state);
    }
    bus.write32(BUFFER, places.buffer);
    // Waiting times after a collision differ between computers.
    let mut seed = mac.iter().fold(0x2b5, |s, b| (s * 31 + u32::from(*b)) & 0xffff);
    if chip.kind.gears {
        bus.write32(SLOT, 0x7f00);
        for i in 0..16 {
            let mut some = || {
                seed = (seed * 75 + 74) % 65537;
                (seed & 0x3ff).max(1)
            };
            let (first, second) = (some(), some());
            bus.write32(BACKOFF, 0x7000_0000 | i << 24 | second << 12 | first);
        }
    } else {
        bus.write32(SLOT, 1 << 31 | 0x7f00 | seed & 0xff);
    }
    bus.write32(SEND_GAP, 0x15_050f);
    bus.write32(RECEIVE_GAP, 0x16);
    bus.write32(TIMER, 0xffff);
    bus.write32(UNNAMED_6, 3);
    bus.write32(ADAPTER, chip.port.address << 24 | 1 << 18 | RUNNING);
    bus.write32(PORT_CLOCK, 0x105);
    bus.change32(POWER, 0, 1 << 15);
    bus.wait_us(10);
    bus.change32(POWER, 0, 1 << 8);
    bus.write32(PORT_EVENTS, 0xf);
    bus.write32(EVENTS, ALL_EVENTS);
    everyone(bus, 0x7f_0020);
    follow(bus, chip, None);
    if works(bus) { Ok(()) } else { Err("the chip did not start") }
}

/// Set the chip to what the port has agreed on.
pub fn follow<B: Bus>(bus: &mut B, chip: &Chip, link: Option<Link>) {
    halt(bus, chip);
    let (speed, full) = link.map_or((10, false), |l| (l.speed, l.full));
    let fast = speed == 1000;
    if chip.port.gigabit {
        bus.change32(SLOT, 0x3_ff00, if fast { 0x3_ff00 } else { 0x7f00 });
    }
    let kind = u32::from(!full) << 8 | match speed { 1000 => 2, 100 => 1, _ => 0 };
    bus.change32(PORT_KIND, 0x103, kind);
    let stretch = chip.kind.stretch && link.is_some_and(|l| !l.full && !l.agreed);
    let gap = match (bus.read32(PORT_KIND) & RGMII != 0, fast, stretch) {
        (true, true, _) => 0x14_050f,
        (true, false, true) if speed == 10 => 0x16_190f,
        (true, false, true) => 0x16_300f,
        (true, false, false) => 0x16_070f,
        (false, _, true) => 0x15_2000,
        (false, _, false) => 0x15_050f,
    };
    bus.write32(SEND_GAP, gap);
    bus.write32(WATERMARK, if fast { 0xfe0_8000 } else { 0x1e0_8000 });
    bus.write32(DUPLEX, 0x3b_0f3c | u32::from(!full) << 1);
    let _ = bus.read32(DUPLEX);
    bus.write32(SPEED, port::word(link));
    let _ = bus.read32(SPEED);
    engine(bus, chip, SENDER, true);
    engine(bus, chip, RECEIVER, true);
    // Frames may have come in the meantime.
    bus.write32(MOVER, FORMAT | KICK);
}

/// Interrupts from now on
pub fn listen<B: Bus>(bus: &mut B) {
    bus.write32(EVENTS, ALL_EVENTS);
    bus.write32(EVENT_MASK, WANTED);
    let _ = bus.read32(EVENT_MASK);
}
/// What has happened, 0 if the interrupt came from another device
pub fn event<B: Bus>(bus: &mut B) -> u32 {
    let events = bus.read32(EVENTS);
    if events == u32::MAX || events & (WANTED | BROKEN) == 0 {
        return 0;
    }
    bus.write32(EVENTS, events & ALL_EVENTS);
    let _ = bus.read32(EVENTS);
    events & (WANTED | BROKEN)
}
