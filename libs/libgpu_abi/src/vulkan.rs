//! Vulkan for native programs: 525(a, b, c, instance, operation).
//! What the operations do and who owns the memory: docs/graphics-api.md.
//! Linux and Windows programs use the same operations through calls of their own.
pub const SYS_GPU_VULKAN: u32 = 525;

pub const OPEN: u64 = 0;
pub const CLOSE: u64 = 1;
/// a: bytes, b: address for the number of the resource. Returns the address.
pub const MAP: u64 = 2;
/// a: address of the packet, b: its bytes.
pub const CONTROL: u64 = 3;
/// Like MAP, c: the Vulkan object that the memory belongs to.
pub const MEMORY: u64 = 4;
/// a: address for 256 bytes, b: 256.
pub const CAPS: u64 = 7;
/// For CAPS: only if a card does the work. Starts the service only for a card.
pub const ONLY_A_CARD: u64 = 1;
/// CAPS with a=b=0. Current card service registration in this boot, or zero.
/// Does not start the service or return a device handle.
pub const CARD_GENERATION: u64 = 2;
/// a: address of the memory, b: number of its resource, 0 for the page of WATCH.
pub const FREE: u64 = 8;
/// a: bytes, b: a number that this program does not use yet, c: object or zero.
/// Zero on a virtual card, which has one set of numbers for all programs.
pub const NUMBERED: u64 = 9;

// For programs that carry the commands of others, such as virtual machines.
// Only with the graphics service.

/// a: event channel. Returns the address of a page that can only be read:
/// `TIMELINES` numbers of 64 bits, then the word `LOST`.
pub const WATCH: u64 = 10;
/// a: timeline, b: number, higher than the last one of this timeline. The page
/// shows it, and an event comes, once everything handed in before is done.
pub const FENCE: u64 = 11;
/// a: address of the commands, b: their bytes, a multiple of 4. `TOO_LONG` if
/// there are more than `COMMANDS_LIMIT`.
pub const COMMANDS: u64 = 12;

pub const COMMANDS_LIMIT: u64 = 64 << 10;
pub const TOO_LONG: u64 = 2;
/// Timeline 0 follows the commands, the guest binds each other one to a queue.
pub const TIMELINES: usize = 64;
/// Index of the word on the page that is 1 once the instance is lost.
pub const LOST: usize = 64;
/// First word of the event. Then: instance, timeline (all bits set if the
/// instance is lost), low and high half of the number.
pub const EVENT: u32 = 0x0104;
