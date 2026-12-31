//! Registers of the Broadcom NetXtreme and NetLink chips from the 5755 on.
#![allow(dead_code)]

/// Registers in PCI configuration space
pub mod config {
    pub const COMMAND: u8 = 0x04;
    pub const CACHE_LINE: u8 = 0x0c;
    pub const HOST: u8 = 0x68;
    pub const DMA: u8 = 0x6c;
    pub const STATE: u8 = 0x70;
    pub const WINDOW: u8 = 0x7c;
    pub const WINDOW_DATA: u8 = 0x84;
    pub const CHIP: u8 = 0xbc;
    /// The same for the 57765 and its relatives
    pub const CHIP_57765: u8 = 0xfc;
}

pub const HOST_CLEAR: u32 = 1 << 0;
pub const HOST_MASK: u32 = 1 << 1;
pub const HOST_WORD_SWAP: u32 = 1 << 3;
pub const HOST_STATE_WRITE: u32 = 1 << 4;
pub const HOST_INDIRECT: u32 = 1 << 7;
pub const HOST_TAGGED: u32 = 1 << 9;

/// As in configuration space. Bit 1: this chip has not raised the line.
pub const STATE: u32 = 0x70;
pub const STATE_QUIET: u32 = 1 << 1;

// Mailboxes
pub const BOX_EVENTS: u32 = 0x204;
pub const BOX_FREE: u32 = 0x26c;
pub const BOX_TAKEN: u32 = 0x284;
pub const BOX_SEND: u32 = 0x304;
pub const BOX_SEND_CHIP: u32 = 0x384;

pub const MAC_MODE: u32 = 0x400;
pub const MAC_HALF: u32 = 1 << 1;
pub const MAC_PORT: u32 = 3 << 2;
pub const MAC_MII: u32 = 1 << 2;
pub const MAC_GMII: u32 = 2 << 2;
/// Counters cleared and on, both directions and the frame headers through DMA
pub const MAC_ON: u32 = 0x00e0_d800;
pub const MAC_STATUS: u32 = 0x404;
/// Link, configuration, synchronisation and port access
pub const MAC_CHANGES: u32 = 0x0040_1018;
pub const ADDRESS: u32 = 0x410;
pub const BACKOFF: u32 = 0x438;
pub const RX_LARGEST: u32 = 0x43c;
pub const PORT_ACCESS: u32 = 0x44c;
pub const PORT_MODE: u32 = 0x454;
pub const TX_MODE: u32 = 0x45c;
pub const TX_LENGTHS: u32 = 0x464;
pub const RX_MODE: u32 = 0x468;
pub const HASH: u32 = 0x470;
pub const RX_RULES: u32 = 0x500;
pub const RX_LOW_FRAMES: u32 = 0x504;

pub const SEND_DATA: u32 = 0xc00;
pub const SEND_COUNT: u32 = 0xc08;
pub const SEND_COUNT_MASK: u32 = 0xc0c;
pub const SEND_DATA_DONE: u32 = 0x1000;
pub const SEND_SELECT: u32 = 0x1400;
pub const SEND_ENTRY: u32 = 0x1800;
pub const SEND_ENTRY_DONE: u32 = 0x1c00;
pub const LIST: u32 = 0x2000;
pub const LIST_CONFIG: u32 = 0x2010;
pub const LIST_COUNT: u32 = 0x2014;
pub const LIST_COUNT_MASK: u32 = 0x2018;
pub const RECEIVE_BOTH: u32 = 0x2400;
/// Address high and low, size, place in the chip
pub const FREE_RING: u32 = 0x2450;
pub const RECEIVE_DATA_DONE: u32 = 0x2800;
pub const RECEIVE_ENTRY: u32 = 0x2c00;
pub const FREE_THRESHOLD: u32 = 0x2c18;
pub const FREE_LOW: u32 = 0x2d00;
pub const RECEIVE_ENTRY_DONE: u32 = 0x3000;

pub const CLOCKS: u32 = 0x3600;
pub const CLOCK_10: u32 = 0x3604;
pub const CLOCK_AWARE: u32 = 0x3610;
pub const CLOCK_HOST: u32 = 0x361c;
pub const CLOCK_MASK: u32 = 0x1f << 16;
pub const CLOCK_6_25: u32 = 0x13 << 16;
pub const PADS: u32 = 0x3668;
pub const PADS_DIVIDE: u32 = 1 << 18;
pub const SAVING: u32 = 0x36b0;
pub const SAVING_ON: u32 = 1 << 7;

pub const REPORT: u32 = 0x3c00;
pub const REPORT_RX_TIME: u32 = 0x3c08;
pub const REPORT_TX_TIME: u32 = 0x3c0c;
pub const REPORT_RX_COUNT: u32 = 0x3c10;
pub const REPORT_TX_COUNT: u32 = 0x3c14;
pub const REPORT_RX_BUSY: u32 = 0x3c20;
pub const REPORT_TX_BUSY: u32 = 0x3c24;
pub const REPORT_ADDRESS: u32 = 0x3c38;
pub const REPORT_SHORT: u32 = 1 << 8;

pub const ARBITER: u32 = 0x4000;
pub const BUFFERS: u32 = 0x4400;
pub const BUFFERS_DMA_LOW: u32 = 0x4410;
pub const BUFFERS_RX_LOW: u32 = 0x4414;
pub const BUFFERS_HIGH: u32 = 0x4418;
pub const ENTRIES_LOW: u32 = 0x4434;
pub const ENTRIES_HIGH: u32 = 0x4438;
pub const READER: u32 = 0x4800;
pub const READER_LIMIT: u32 = 0x4900;
pub const WRITER: u32 = 0x4c00;
/// Attention on every kind of error
pub const DMA_ERRORS: u32 = 0x3fc;
pub const QUEUES: u32 = 0x5c00;
pub const MODE: u32 = 0x6800;
/// Words of descriptors swapped, frames in the order of the bytes
pub const MODE_ORDER: u32 = 0x34;
pub const MODE_HOST_UP: u32 = 1 << 16;
pub const MODE_HOST_RING: u32 = 1 << 17;
pub const MODE_NO_PSEUDO: u32 = 1 << 20;
pub const MODE_ATTENTION: u32 = 1 << 26;
/// Which registers of the PCI Express unit appear at `EXPRESS`
pub const MODE_EXPRESS: u32 = 0xa040_0000;
pub const MODE_EXPRESS_LINK: u32 = 1 << 29;
pub const GENERAL: u32 = 0x6804;
pub const GENERAL_RESET: u32 = 1 << 0;
/// Timer for 66 MHz
pub const GENERAL_TIMER: u32 = 0x41 << 1;
pub const GENERAL_KEEP_PORT: u32 = 1 << 26;
pub const GENERAL_KEEP_LINK: u32 = 1 << 29;
pub const LOCAL: u32 = 0x6808;
pub const LOCAL_ATTENTION: u32 = 1 << 3;
pub const FAST_BOOT: u32 = 0x6894;
pub const FLASH: u32 = 0x7000;
pub const FLASH_ADDRESS: u32 = 0x700c;
pub const FLASH_DATA: u32 = 0x7010;
pub const FLASH_LOCK: u32 = 0x7020;
pub const FLASH_ACCESS: u32 = 0x7024;
pub const EXPRESS: u32 = 0x7c00;
pub const EXPRESS_GUARD: u32 = 1 << 25;
pub const EXPRESS_TEST: u32 = 0x7e2c;

/// The memory of the chip appears here from `config::WINDOW` on.
pub const MEMORY: u32 = 0x8000;
pub mod memory {
    pub const SEND_RING: u32 = 0x100;
    pub const RETURN_RING: u32 = 0x200;
    pub const COUNTERS: u32 = 0x300;
    pub const COUNTERS_END: u32 = 0xb50;
    pub const GREETING: u32 = 0xb50;
    pub const SETTINGS_MARK: u32 = 0xb54;
    pub const SETTINGS: u32 = 0xb58;
    pub const ADDRESS: u32 = 0xc14;
    pub const SEND_ENTRIES: u32 = 0x4000;
    pub const FREE_ENTRIES: u32 = 0x6000;
}
/// Written before a reset. The program of the chip answers with the opposite.
pub const GREETING: u32 = 0x4b65_7654;

/// Turns a unit on, in the first register of each
pub const ON: u32 = 1 << 1;
