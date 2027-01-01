//! Vulkan for programs of every kind, see docs/graphics-api.md.
//!
//! A program's Vulkan library writes its commands into shared memory. The
//! kernel hands out that memory, keeps programs apart and passes on control
//! packets. It never sees a shader and never tells a program which card works.
//! Each personality keeps its own way in and decides who may use it; what
//! happens after that is the same for all and lives here.
//!
//! Zero means unavailable or rejected. Instances and mappings belong to one
//! address space and are not inherited. Closing an instance retires its rings.
//! Memory goes back when the program frees it, at the latest once its last
//! thread has ended.
use super::{handlers::{self, helpers}, linux::vulkan_service};
use crate::drivers::gpu::{self, service, service_fences, service_start};
use crate::task::{abi::AbiPersonality, capabilities::CAP_DISPLAY, scheduler};

const OPEN: u64 = 0;
const CLOSE: u64 = 1;
/// Memory for commands and answers.
const MAP: u64 = 2;
const CONTROL: u64 = 3;
/// Memory that a Vulkan object of the caller's own instance describes.
const MEMORY: u64 = 4;
/// What the renderer can do, 256 bytes.
const CAPS: u64 = 7;
/// Give memory back: its address and the number of its resource.
const FREE: u64 = 8;
/// Memory whose number the caller chooses, for virtual machines: the guest has
/// already written that number into its commands. b is the number, c the object
/// or zero. Only for the graphics service. On a virtual card all programs share
/// the numbers, so there the kernel gives them out.
const NUMBERED: u64 = 9;
/// Report progress in an event channel of native programs. Returns the address
/// of a page with the last number of each timeline.
const WATCH: u64 = 10;
/// Ask for a report: timeline and number.
const FENCE: u64 = 11;
/// Commands as a guest has written them.
const COMMANDS: u64 = 12;
/// Memory that the program already had becomes memory of a Vulkan object,
/// without a copy: a is an address in what MEMORY gave, b the program's own
/// memory, c the size. The pages of both change places, and the contents move
/// along, also what other threads write meanwhile. The same call undoes it,
/// which has to come before FREE. Only on a virtual card, instance is zero. The lowest bit of c allows
/// memory of a file that only this program has mapped. The file keeps its old
/// contents meanwhile. Pages of a card are not inherited, so a child does not
/// have memory that is exchanged at a fork. mprotect does not change it, and
/// munmap or madvise throws the pages of the card away, after which FREE fails.
/// So undo the exchange before all of these. No futex, and no input or output
/// that still runs, may use the memory at the time of a call.
const EXCHANGE: u64 = 13;
/// The answer to commands that are longer than `service::COMMANDS`.
const TOO_LONG: u64 = 2;
/// For CAPS: only if a card does the work. May start the Windows service to
/// identify the device. Programs can bring their own driver for the processor.
pub(super) const ONLY_A_CARD: u64 = 1;
/// CAPS with a=b=0. Current card service registration in this boot, or zero.
/// Does not start the service or return a device handle.
const CARD_GENERATION: u64 = 2;

/// Windows services report a processor driver after the Venus capset and wakeup word.
/// Older services leave this word zero.
const CPU_DRIVER: usize = 41 * 4;

const MAP_LIMIT: u64 = 4 << 20;
const MEMORY_LIMIT: u64 = 256 << 20;
/// Like MAP_LIMIT for NUMBERED. The driver in a guest is not ours. Mesa takes
/// 8 MiB at once for its commands, and more for a longer one.
const GUEST_LIMIT: u64 = 64 << 20;
/// The longest control packet: a new ring.
const PACKET: usize = 140;

/// Only programs that may show windows reach the graphics card.
fn permitted() -> bool {
    scheduler::current_thread_capabilities() & CAP_DISPLAY != 0
        && scheduler::current_thread_page_directory().is_some_and(|pd| {
            pd.as_u64() != 0
                && pd.as_u64() == crate::memory::virtual_mem::current_cr3() & !0xfff
        })
}

pub(super) fn call([a, b, c, instance, op, reserved]: [u64; 6]) -> u64 {
    if reserved != 0 || !permitted() {
        return 0;
    }
    let Ok(instance) = u32::try_from(instance) else {
        return 0;
    };
    // The renderer of a virtual card comes first. An instance remembers in its
    // number who made it.
    let in_service = if instance == 0 {
        gpu::probe_renderer(|g| g.venus_version()).unwrap_or(0) == 0
    } else {
        instance & service::MARK != 0
    };
    match (op, instance) {
        (CAPS, 0) if in_service && [a, b, c] == [0, 0, CARD_GENERATION] => service::card_generation(),
        (CAPS, 0) if in_service && b == service::CAPS_BYTES as u64 && matches!(c, 0 | ONLY_A_CARD) => match
            (if c == 0 { service_start::ready() } else { service_start::on_a_card() }).then(service::caps).flatten()
        {
            Some(caps) if c == ONLY_A_CARD && caps[CPU_DRIVER..CPU_DRIVER + 4] == 1u32.to_le_bytes() => 0,
            Some(caps) if helpers::copy_to_user_bytes(a, &caps, caps.len()) => b,
            _ => 0,
        },
        (OPEN, 0) if in_service && [a, b, c] == [0; 3] => {
            (service_start::ready() && service_start::room()).then(service::open).flatten().unwrap_or(0) as u64
        }
        (CLOSE, 1..) if in_service && [a, b, c] == [0; 3] => service::close(instance) as u64,
        (CAPS, 0) if !in_service && b == 256 && matches!(c, 0 | ONLY_A_CARD) => handlers::sys_gpu_3d_query(6, a, b) as u64,
        (OPEN, 0) | (CLOSE, 1..) if [a, b, c] == [0; 3] => {
            gpu::with_renderer(|g| g.venus_instance(instance)).unwrap_or(0) as u64
        }
        (MAP, 1..) if c == 0 && a <= MAP_LIMIT => map(instance, a as u32, 0, b),
        (MEMORY, 1..) if c != 0 && a <= MEMORY_LIMIT => map(instance, a as u32, c, b),
        (NUMBERED, 1..) if in_service && a != 0 && a <= if c == 0 { GUEST_LIMIT } else { MEMORY_LIMIT } => {
            let Some(number) = u32::try_from(b).ok().and_then(core::num::NonZeroU32::new) else { return 0 };
            pages(instance, a, c, Some(number)).map_or(0, |(addr, _)| addr)
        }
        (WATCH, 1..) if in_service && [b, c] == [0; 2] && scheduler::current_thread_abi() == AbiPersonality::AnyOs => {
            u32::try_from(a).ok().and_then(|channel| watch(instance, channel)).unwrap_or(0)
        }
        (FENCE, 1..) if in_service && c == 0 => u32::try_from(a).is_ok_and(|line| service::fence(instance, line, b)) as u64,
        (COMMANDS, 1..) if in_service && c == 0 && b > service::COMMANDS as u64 => TOO_LONG,
        (COMMANDS, 1..) if in_service && c == 0 => {
            helpers::copy_user_bytes(a, b as usize, service::COMMANDS).is_some_and(|data| service::commands(instance, data)) as u64
        }
        // The page of WATCH, also after the instance is closed.
        (FREE, 1..) if in_service && [b, c] == [0; 2] && a != 0 && a % 4096 == 0 => {
            vulkan_service::hide(a, service_fences::BOARD_BYTES) as u64
        }
        (FREE, 1..) if c == 0 && a != 0 && a % 4096 == 0 => free(instance, a, b),
        (EXCHANGE, 0) if !in_service && c > 1 && c <= MEMORY_LIMIT + 1 => exchange(a, b, c & !1, c & 1 != 0) as u64,
        (CONTROL, 1..) if c == 0 && matches!(b, 16 | 24 | 140) => control(instance, a, b as usize),
        _ => 0,
    }
}

/// Returns the address and writes the number of the resource to `id_at`.
fn map(instance: u32, bytes: u32, memory: u64, id_at: u64) -> u64 {
    if bytes == 0 || !helpers::is_user_range_writable(id_at, 4) {
        return 0;
    }
    let mapped = if instance & service::MARK != 0 {
        pages(instance, bytes as u64, memory, None)
    } else {
        gpu::with_renderer(|g| g.venus_map(instance, bytes, memory, None)).flatten()
    };
    match mapped {
        Some((addr, id)) if helpers::copy_to_user_bytes(id_at, &id.to_le_bytes(), 4) => addr,
        _ => 0,
    }
}

/// Memory of the graphics service in the calling program: address and number.
fn pages(instance: u32, bytes: u64, memory: u64, number: Option<core::num::NonZeroU32>) -> Option<(u64, u32)> {
    let size = bytes.next_multiple_of(4096);
    let (pages, id) = service::memory(instance, size, memory, number)?;
    let addr = vulkan_service::show(pages, size);
    match addr {
        Some(addr) => service::placed(instance, id, addr),
        None => drop(service::free(instance, id, 0)),
    }
    Some((addr?, id))
}

fn watch(instance: u32, channel: u32) -> Option<u64> {
    let board = service_fences::Board::new()?;
    let addr = vulkan_service::show_board(&board)?;
    if !service::watch(instance, channel, board) {
        vulkan_service::hide(addr, service_fences::BOARD_BYTES);
        return None;
    }
    Some(addr)
}

fn free(instance: u32, at: u64, resource: u64) -> u64 {
    let Ok(resource) = u32::try_from(resource) else { return 0 };
    if instance & service::MARK == 0 {
        // The place in the card's window goes to other programs next. The
        // driver compares the address, and only a complete removal counts.
        let Some((phys, bytes)) = gpu::with_renderer(|g| g.venus_leave(instance, resource, at)).flatten() else {
            return 0;
        };
        let gone = vulkan_service::hide_window(at, phys, bytes);
        return (gpu::with_renderer(|g| g.venus_drop(resource, gone)) == Some(true)) as u64;
    }
    service::free(instance, resource, at).is_some_and(|bytes| vulkan_service::hide(at, bytes)) as u64
}

fn exchange(at: u64, memory: u64, bytes: u64, of_file: bool) -> bool {
    let Some((phys, size)) = gpu::with_renderer(|g| g.venus_place(at)).flatten() else { return false };
    // Brings pages in that were never used.
    bytes <= size
        && helpers::is_user_range_writable(at, bytes)
        && helpers::is_user_range_writable(memory, bytes)
        && crate::memory::virtual_mem::device_pages::exchange_window(at, memory, phys, bytes, of_file)
}

fn control(instance: u32, at: u64, bytes: usize) -> u64 {
    // Snapshot before taking the GPU lock. The transport checks opcode,
    // layout, ring, resource and context ownership.
    let Some(data) = helpers::copy_user_bytes(at, bytes, PACKET) else {
        return 0;
    };
    let mut words = [0u32; PACKET / 4];
    for (word, data) in words.iter_mut().zip(data.chunks_exact(4)) {
        *word = u32::from_le_bytes(data.try_into().unwrap());
    }
    let words = &words[..bytes / 4];
    if instance & service::MARK != 0 {
        return service::control(instance, words) as u64;
    }
    (gpu::with_renderer(|g| g.venus_control(instance, words)) == Some(true)) as u64
}
