//! Registers of the Marvell Yukon 2. Numbers of the first of two ports.

// Whole chip
pub const CONTROL: u32 = 0x0004;
pub const CONTROL_RESET: u16 = 1 << 0;
pub const CONTROL_RUN: u16 = 1 << 1;
pub const CONTROL_MASTER_RUN: u16 = 1 << 3;
pub const CONTROL_LIGHT: u16 = 1 << 9;
pub const CONTROL_NO_MANAGEMENT: u16 = 1 << 12;
pub const CONTROL_WAKE: u16 = 1 << 15;
pub const POWER: u32 = 0x0007;
pub const MASK: u32 = 0x000c;
pub const FAULT_MASK: u32 = 0x0014;
/// Reading holds further interrupts back until `RELEASE`.
pub const EVENTS: u32 = 0x001c;
pub const RELEASE: u32 = 0x002c;
pub const EVENT_REPORT: u32 = 1 << 30;
pub const ADDRESS: u32 = 0x0100;
/// Bytes: address, medium, revision, chip
pub const WHO: u32 = 0x0118;
pub const MEDIUM: u32 = 0x0119;
pub const REVISION: u32 = 0x011a;
pub const CHIP: u32 = 0x011b;
pub const MEMORY: u32 = 0x011c;
pub const CLOCK_GATES: u32 = 0x011d;
pub const CLOCK_DIVIDER: u32 = 0x0120;
pub const TIMER: u32 = 0x0138;
pub const CONFIG_WRITE: u32 = 0x0158;
pub const PINS: u32 = 0x015c;
pub const SERIAL_EVENT: u32 = 0x0168;
pub const LINK_PORT: u32 = 0x0170;
pub const MEMORY_WAIT: u32 = 0x0190;
pub const MEMORY_GATE: u32 = 0x01a0;
pub const SEND_ARBITER: u32 = 0x0210;
pub const POLLING: u32 = 0x0e08;
pub const TIME_STAMPS: u32 = 0x0e18;
pub const WATCHDOG: u32 = 0x0e48;
pub const MANAGEMENT: u32 = 0x0e68;
/// The configuration space of the chip, also its own part
pub const CONFIG: u32 = 0x1c00;

// Report
pub const REPORT: u32 = 0x0e80;
pub const REPORT_RESET: u32 = 1 << 0;
pub const REPORT_RUN: u32 = 1 << 1;
pub const REPORT_ON: u32 = 1 << 3;
pub const REPORT_SEEN: u32 = 1 << 4;
pub const REPORT_LAST: u32 = 0x0e84;
pub const REPORT_PLACE: u32 = 0x0e88;
pub const REPORT_SENT: u32 = 0x0e98;
pub const REPORT_LEVEL: u32 = 0x0eac;
pub const REPORT_EVENT_LEVEL: u32 = 0x0ead;
pub const LEVEL_TIME: u32 = 0x0eb0;
pub const LEVEL_TIMER: u32 = 0x0eb8;
pub const SENT_TIME: u32 = 0x0ec0;
pub const SENT_TIMER: u32 = 0x0ec8;
pub const EVENT_TIME: u32 = 0x0ed0;
pub const EVENT_TIMER: u32 = 0x0ed8;
pub const TIMER_START: u8 = 1 << 2;

/// A queue, and where its three parts are
#[derive(Clone, Copy)]
pub struct Queue(u32);
pub const RECEIVE: Queue = Queue(0);
pub const SEND: Queue = Queue(0x280);
/// Not used
pub const SEND_TIMED: Queue = Queue(0x200);
impl Queue {
    const fn mover(self, at: u32) -> u32 {
        0x0400 + self.0 + at
    }
    pub const fn state(self) -> u32 {
        self.mover(0x34)
    }
    pub const fn test(self) -> u32 {
        self.mover(0x38)
    }
    pub const fn level(self) -> u32 {
        self.mover(0x40)
    }
    pub const fn almost_empty(self) -> u32 {
        self.mover(0x42)
    }
    /// Where the FIFO is read, and how full it is, 8 bits each
    pub const fn fifo_at(self) -> u32 {
        self.mover(0x48)
    }
    pub const fn fifo_level(self) -> u32 {
        self.mover(0x4a)
    }
    const fn fetch(self, at: u32) -> u32 {
        0x0450 + self.0 + at
    }
    pub const fn fetcher(self) -> u32 {
        self.fetch(0)
    }
    pub const fn last(self) -> u32 {
        self.fetch(4)
    }
    pub const fn place(self) -> u32 {
        self.fetch(8)
    }
    /// New end of the ring
    pub const fn put(self) -> u32 {
        self.fetch(0x14)
    }
    pub const fn buffer(self, at: u32) -> u32 {
        0x0800 + self.0 + at
    }
    pub const fn buffer_control(self) -> u32 {
        self.buffer(0x28)
    }
}
pub const MOVER_RESET: u32 = 1 << 0;
pub const MOVER_FIFO_RESET: u32 = 1 << 4;
pub const MOVER_STOP: u32 = 1 << 9;
pub const MOVER_IDLE: u32 = 1 << 31;
pub const BUFFER_RESET: u8 = 1 << 0;
pub const BUFFER_RUN: u8 = 1 << 1;
pub const BUFFER_OFF: u8 = 1 << 2;
pub const BUFFER_ON: u8 = 1 << 3;
pub const BUFFER_WHOLE_FRAMES: u8 = 1 << 5;

// Between the queues and the MAC
pub const RX_FIFO: u32 = 0x0c48;
pub const RX_FLUSH: u32 = 0x0c4c;
pub const RX_FLUSH_LEVEL: u32 = 0x0c50;
pub const RX_CUT: u32 = 0x0c54;
pub const RX_PAUSE_HIGH: u32 = 0x0c58;
pub const RX_PAUSE_LOW: u32 = 0x0c5a;
pub const RX_FIFO_AT: u32 = 0x0c70;
pub const RX_FIFO_LEVEL: u32 = 0x0c78;
pub const TX_FIFO_END: u32 = 0x0d40;
pub const TX_FIFO: u32 = 0x0d48;
pub const FIFO_RESET: u32 = 1 << 0;
pub const FIFO_RUN: u32 = 1 << 1;
pub const FIFO_ON: u32 = 1 << 3;
pub const RX_OVERRUN_SEEN: u32 = 1 << 5;
pub const TX_UNDERRUN_SEEN: u32 = 1 << 6;

pub const MAC_CONTROL: u32 = 0x0f00;
pub const PORT_CONTROL: u32 = 0x0f04;
pub const MAC_EVENTS: u32 = 0x0f08;
pub const MAC_EVENT_MASK: u32 = 0x0f0c;
pub const LINK_CONTROL: u32 = 0x0f10;

// MAC, 16 bits each
pub const MODE: u32 = 0x2804;
pub const MODE_SEND: u16 = 1 << 12;
pub const MODE_RECEIVE: u16 = 1 << 11;
pub const TX_CONTROL: u32 = 0x2808;
pub const RX_CONTROL: u32 = 0x280c;
pub const TX_PAUSE: u32 = 0x2810;
pub const TX_TIMING: u32 = 0x2814;
pub const SERIAL_MODE: u32 = 0x2818;
/// Two addresses of three words, four bytes apart
pub const OWN_ADDRESS: u32 = 0x281c;
pub const FILTER: u32 = 0x2834;
pub const COUNTER_MASKS: u32 = 0x2850;
pub const PORT_COMMAND: u32 = 0x2880;
pub const PORT_DATA: u32 = 0x2884;
