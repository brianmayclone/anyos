//! Registers of the first AQtion generation. `Field` is a part of one, given
//! by its mask.
use super::bus::Bus;

#[derive(Clone, Copy)]
pub struct Field(pub u32, pub u32);

pub trait Fields: Bus {
    fn set(&mut self, Field(reg, mask): Field, value: u32) {
        self.change32(reg, mask, value << mask.trailing_zeros() & mask);
    }
}
impl<B: Bus> Fields for B {}

// Start and firmware
pub const SOFT_RESET: u32 = 0x0000;
pub const RESET_OFF: u32 = 1 << 14;
pub const RESET: u32 = 1 << 15;
pub const FIRMWARE: u32 = 0x0018;
pub const REVISION: u32 = 0x001c;
pub const FLASH_COMMAND: u32 = 0x0100;
pub const FLASH_SETTING: u32 = 0x0534;
pub const PROVISIONING_9: u32 = 0x0520;
pub const MEMORY_COMMAND: u32 = 0x0200;
pub const EXECUTE: u32 = 1 << 15;
pub const BUSY: u32 = 1 << 8;
pub const MEMORY_ADDRESS: u32 = 0x0208;
pub const MEMORY_VALUE: u32 = 0x020c;
pub const FUSES: u32 = 0x0364;
/// Wanted link and the present one, 64 bits each
pub const WANTED: u32 = 0x0368;
pub const PRESENT: u32 = 0x0370;
pub const BOOT_RESULT: u32 = 0x0388;
pub const PROCESSOR_LOCK: u32 = 0x03a0;
pub const MEMORY_LOCK: u32 = 0x03a8;
pub const PROCESSOR: u32 = 0x0404;
pub const CHAIN: u32 = 0x0704;
pub const PCI_CONTROL_6: u32 = 0x1014;
pub const MAILBOX_POWER: u32 = 0x32a8;
pub const FIRMWARE_RESET_OFF: Field = Field(0x4000, 1 << 29);
pub const RX_RESET_OFF: Field = Field(0x5000, 1 << 29);
pub const TX_RESET_OFF: Field = Field(0x7000, 1 << 29);

// Interrupts
pub const EVENTS: u32 = 0x2000;
pub const EVENTS_CLEAR: u32 = 0x2050;
pub const ALLOW: u32 = 0x2060;
pub const FORBID: u32 = 0x2070;
pub const MASK_ITSELF: u32 = 0x2090;
/// Line of the first pair of rings
pub const RING_LINES: u32 = 0x2100;
pub const INTERRUPTS: u32 = 0x2300;
pub const INTERRUPT_RESET_OFF: u32 = 1 << 29;
pub const INTERRUPT_RESET: u32 = 1 << 31;

// Receiving
pub const RSS_HASH: u32 = 0x5040;
pub const BROADCAST: u32 = 0x5100;
pub const ADDRESS_LOW: u32 = 0x5110;
pub const ADDRESS_HIGH: u32 = 0x5114;
pub const ADDRESSES: u32 = 34;
pub const TO_HOST: u32 = 1 << 16;
pub const FILTER_ON: u32 = 1 << 31;
pub const MULTICAST: u32 = 0x5250;
pub const MULTICAST_MASK: u32 = 0x5270;
pub const VLAN_MODE: u32 = 0x5280;
pub const VLAN_TYPES: u32 = 0x5284;
pub const TYPE_FILTERS: u32 = 0x5300;
pub const RSS_CONTROL: u32 = 0x54c0;
pub const RX_CLASSES: u32 = 0x54c4;
pub const RX_SUMS: u32 = 0x5580;
pub const RX_BUFFER: u32 = 0x5700;
pub const RX_BUFFER_ON: Field = Field(RX_BUFFER, 1);
pub const RX_SIZE: Field = Field(0x5710, 0x1ff);
pub const RX_PAUSE: u32 = 0x5714;
pub const RX_CACHE: u32 = 0x5a00;
pub const RX_BASE: u32 = 0x5b00;
pub const RX_RING: u32 = 0x5b08;
pub const RX_HEAD: u32 = 0x5b0c;
pub const RX_TAIL: u32 = 0x5b10;
pub const RX_BUFFER_SIZE: u32 = 0x5b18;
pub const RX_HINTS: u32 = 0x6100;
pub const RX_HINTS_ON: u32 = 0x6180;

// Sending
pub const TX_DATA_ORDER: Field = Field(0x7100, 1);
pub const TX_DATA_SHARE: u32 = 0x7110;
pub const TX_CLASS_ORDER: Field = Field(0x7200, 3);
pub const TX_CLASS_SHARE: u32 = 0x7210;
pub const TX_MACHINE_ORDER: Field = Field(0x7300, 1);
pub const TX_RATE: u32 = 0x7310;
pub const TX_SPLIT: u32 = 0x7040;
pub const TX_SUMS: u32 = 0x7800;
pub const BURST_FLAGS: u32 = 0x7820;
pub const BURST_LAST_FLAGS: Field = Field(0x7824, 0xfff);
pub const TX_BUFFER: u32 = 0x7900;
pub const TX_BUFFER_ON: Field = Field(TX_BUFFER, 1);
pub const TX_SIZE: Field = Field(0x7910, 0xff);
pub const TX_LIMITS: u32 = 0x7914;
pub const TX_REQUESTS: u32 = 0x7b20;
pub const TX_BASE: u32 = 0x7c00;
pub const TX_RING: u32 = 0x7c08;
pub const TX_HEAD: u32 = 0x7c0c;
pub const TX_TAIL: u32 = 0x7c10;
pub const TX_THRESHOLD: u32 = 0x7c18;
pub const TX_HINTS: u32 = 0x8400;
pub const TX_HINTS_ON: u32 = 0x8480;

pub const RING_ON: u32 = 1 << 31;
pub const PLACE: u32 = 0xfff;
