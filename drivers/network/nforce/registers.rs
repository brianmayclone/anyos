//! Registers of the NVIDIA nForce network chips
pub const EVENTS: u32 = 0x000;
pub const EVENT_MASK: u32 = 0x004;
pub const UNNAMED_6: u32 = 0x008;
pub const TIMER: u32 = 0x00c;
pub const MESSAGE_MASK: u32 = 0x030;
pub const RESET: u32 = 0x034;
pub const DUPLEX: u32 = 0x080;
pub const SENDER: u32 = 0x084;
pub const SENDER_STATE: u32 = 0x088;
pub const FILTER: u32 = 0x08c;
pub const BUFFER: u32 = 0x090;
pub const RECEIVER: u32 = 0x094;
pub const RECEIVER_STATE: u32 = 0x098;
pub const SLOT: u32 = 0x09c;
pub const SEND_GAP: u32 = 0x0a0;
pub const RECEIVE_GAP: u32 = 0x0a4;
pub const ADDRESS: u32 = 0x0a8;
pub const GROUP: u32 = 0x0b0;
pub const GROUP_MASK: u32 = 0x0b8;
pub const PORT_KIND: u32 = 0x0c0;
pub const BACKOFF: u32 = 0x0c4;
pub const SEND_RING: u32 = 0x100;
pub const RECEIVE_RING: u32 = 0x104;
pub const RING_SIZES: u32 = 0x108;
pub const SEND_POLL: u32 = 0x10c;
pub const SPEED: u32 = 0x110;
pub const UNNAMED_5: u32 = 0x130;
pub const WATERMARK: u32 = 0x13c;
pub const MOVER: u32 = 0x144;
pub const SEND_RING_HIGH: u32 = 0x148;
pub const RECEIVE_RING_HIGH: u32 = 0x14c;
pub const PAUSE: u32 = 0x170;
pub const PORT_EVENTS: u32 = 0x180;
pub const PORT_EVENT_MASK: u32 = 0x184;
pub const ADAPTER: u32 = 0x188;
pub const PORT_CLOCK: u32 = 0x18c;
pub const PORT_COMMAND: u32 = 0x190;
pub const PORT_DATA: u32 = 0x194;
pub const WAKING: u32 = 0x200;
pub const ASK_VERSION: u32 = 0x204;
pub const VERSION: u32 = 0x208;
pub const POWER: u32 = 0x26c;
pub const MANAGEMENT: u32 = 0x278;
pub const TAGS: u32 = 0x300;
pub const POWER_2: u32 = 0x600;

/// Sender and receiver
pub const RUN: u32 = 1;
/// Keeps the frames of anyOS out while the management goes on
pub const PATH_OFF: u32 = 1 << 24;
/// Receive errors, frames, no buffer, send errors, sent, forced
pub const WANTED: u32 = 0x9f;
pub const ALL_EVENTS: u32 = 0x83ff;
/// The chip has to be set up again.
pub const BROKEN: u32 = 0x8200;
/// The address is in the usual order.
pub const IN_ORDER: u32 = 1 << 15;
/// Entries of four words
pub const FORMAT: u32 = 0xc0_2200;
pub const KICK: u32 = 1;
pub const RUNNING: u32 = 1 << 20;
pub const PORT_BUSY: u32 = 1 << 15;
pub const RGMII: u32 = 1 << 28;
