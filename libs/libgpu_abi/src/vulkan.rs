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
/// a: address of the memory, b: number of its resource.
pub const FREE: u64 = 8;
/// a: bytes, b: a number that this program does not use yet, c: object or zero.
/// Zero on a virtual card, which has one set of numbers for all programs.
pub const NUMBERED: u64 = 9;
