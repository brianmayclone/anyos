//! What the chip code needs from the machine, so tests can take its place.

pub trait Bus {
    fn read8(&self, reg: u32) -> u8;
    fn read16(&self, reg: u32) -> u16;
    fn read32(&self, reg: u32) -> u32;
    fn write8(&mut self, reg: u32, value: u8);
    fn write16(&mut self, reg: u32, value: u16);
    fn write32(&mut self, reg: u32, value: u32);
    fn wait_us(&self, us: u64);

    fn change8(&mut self, reg: u32, clear: u8, set: u8) {
        let value = self.read8(reg) & !clear | set;
        self.write8(reg, value);
    }
    fn change32(&mut self, reg: u32, clear: u32, set: u32) {
        let value = self.read32(reg) & !clear | set;
        self.write32(reg, value);
    }
    /// Ask every `step` microseconds, `tries` times at most.
    fn until(&self, tries: u32, step: u64, done: impl Fn(&Self) -> bool) -> bool
    where
        Self: Sized,
    {
        (0..tries).any(|_| {
            self.wait_us(step);
            done(self)
        })
    }
}

pub type Result<T> = core::result::Result<T, &'static str>;

// Registers both families share.
pub const MAC: u32 = 0x00;
pub const MULTICAST: u32 = 0x08;
pub const TX_RING: u32 = 0x20;
pub const COMMAND: u32 = 0x37;
pub const TX_CONFIG: u32 = 0x40;
pub const RX_CONFIG: u32 = 0x44;
pub const LOCK: u32 = 0x50;
pub const LINK: u32 = 0x6c;
pub const PORT_POWER: u32 = 0x6f;
pub const RX_MAX: u32 = 0xda;
pub const CPLUS: u32 = 0xe0;
pub const RX_RING: u32 = 0xe4;

pub const TX_ON: u8 = 1 << 2;
pub const RX_ON: u8 = 1 << 3;
pub const RESET: u8 = 1 << 4;
pub const STOP: u8 = 1 << 7;
/// Own address, multicast and broadcast.
pub const ACCEPT: u32 = 0x0e;
pub const ACCEPT_MASK: u32 = 0x3f;
pub const UNLOCKED: u8 = 0xc0;

pub fn set_rings<B: Bus>(bus: &mut B, rx: u64, tx: u64) {
    // The upper half goes first, the lower one makes the chip take both.
    bus.write32(RX_RING + 4, (rx >> 32) as u32);
    bus.write32(RX_RING, rx as u32);
    bus.write32(TX_RING + 4, (tx >> 32) as u32);
    bus.write32(TX_RING, tx as u32);
}

pub fn usable(mac: [u8; 6]) -> bool {
    mac[0] & 1 == 0 && mac != [0; 6]
}

pub fn read_mac<B: Bus>(bus: &B, reg: u32) -> [u8; 6] {
    let (low, high) = (bus.read32(reg).to_le_bytes(), bus.read32(reg + 4).to_le_bytes());
    [low[0], low[1], low[2], low[3], high[0], high[1]]
}

pub fn write_mac<B: Bus>(bus: &mut B, mac: [u8; 6]) {
    bus.change8(LOCK, 0, UNLOCKED);
    bus.write32(MAC + 4, u32::from(u16::from_le_bytes([mac[4], mac[5]])));
    bus.write32(MAC, u32::from_le_bytes([mac[0], mac[1], mac[2], mac[3]]));
    bus.change8(LOCK, UNLOCKED, 0);
}
