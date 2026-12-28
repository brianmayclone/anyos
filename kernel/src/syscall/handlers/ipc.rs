//! Inter-process communication syscall handlers.
//!
//! Covers named pipes, the event bus (system + channel events),
//! shared memory, and compositor wake helper.

use super::helpers::{copy_to_user_bytes, copy_user_bytes, is_valid_user_ptr, read_user_str};

use super::current_space;
use crate::fs::vfs::{DOCK, NOTIFYD, RDPD, SESSIONHOST, VDAGENT, VNCD};
use crate::ipc::event_bus::{self, EventData};
use crate::ipc::shared_memory;
use crate::task::scheduler;
use core::sync::atomic::Ordering;

// =========================================================================
// Pipes (SYS_PIPE_*)
// =========================================================================

// Most polling reads are empty and most UI commands are short. Keep the
// common transfer on the kernel stack regardless of the user's buffer size.
const PIPE_INLINE: usize = 256;

/// sys_pipe_create - Create a new named pipe. arg1=name_ptr (null-terminated).
/// Returns pipe_id (always > 0).
pub fn sys_pipe_create(name_ptr: u64) -> u32 {
    let name = if name_ptr != 0 {
        unsafe { read_user_str(name_ptr) }
    } else {
        "unnamed"
    };
    crate::ipc::pipe::create(name)
}

/// sys_pipe_read - Read from a pipe. Returns bytes read, or u32::MAX if not found.
pub fn sys_pipe_read(pipe_id: u32, buf_ptr: u64, len: u32) -> u32 {
    if buf_ptr == 0 || len == 0 || !is_valid_user_ptr(buf_ptr as u64, len as u64) {
        return 0;
    }
    let cap = (len as usize).min(64 * 1024);
    let mut inline = [0; PIPE_INLINE];
    let mut large;
    let (ret, bytes) = match crate::ipc::pipe::read_if_fits(pipe_id, &mut inline, cap) {
        Some(n) => (n, &inline[..]),
        None => {
            // No data was consumed. Another reader may win the race or the
            // pipe may close, so use the result of the retry even if empty.
            large = alloc::vec![0u8; cap];
            (crate::ipc::pipe::read(pipe_id, &mut large), &large[..])
        }
    };
    if ret == 0 {
        // A terminal takes its input out of the pipe at once.
        let n = crate::ipc::pty::take_unread(pipe_id, &mut inline[..cap.min(PIPE_INLINE)]);
        if n != 0 && !copy_to_user_bytes(buf_ptr, &inline[..n as usize], cap) {
            return 0;
        }
        return n;
    }
    if ret == u32::MAX {
        return ret;
    }
    // Validate the actual output range after releasing the pipe lock.
    if !copy_to_user_bytes(buf_ptr, &bytes[..ret as usize], cap) {
        return 0;
    }
    ret
}

/// sys_pipe_close - Destroy a pipe and free its buffer.
pub fn sys_pipe_close(pipe_id: u32) -> u32 {
    crate::ipc::pipe::close(pipe_id);
    0
}

/// sys_pipe_set_eof - Mark a pipe as having no more data (EOF for readers).
pub fn sys_pipe_set_eof(pipe_id: u32) -> u32 {
    crate::ipc::pipe::set_eof(pipe_id);
    0
}

/// sys_pipe_write - Write data to a pipe. Returns bytes written.
pub fn sys_pipe_write(pipe_id: u32, buf_ptr: u64, len: u32) -> u32 {
    if buf_ptr == 0 || len == 0 || !is_valid_user_ptr(buf_ptr as u64, len as u64) {
        return 0;
    }
    let cap = (len as usize).min(64 * 1024);
    if cap <= PIPE_INLINE {
        if !super::helpers::is_user_range_accessible(buf_ptr, cap as u64) {
            return 0;
        }
        let mut inline = [0u8; PIPE_INLINE];
        // Copy the entire checked range before acquiring the pipe lock.
        unsafe {
            core::ptr::copy_nonoverlapping(buf_ptr as *const u8, inline.as_mut_ptr(), cap);
        }
        return crate::ipc::pipe::write(pipe_id, &inline[..cap]);
    }
    let Some(kbuf) = copy_user_bytes(buf_ptr, cap, cap) else {
        return 0;
    };
    crate::ipc::pipe::write(pipe_id, &kbuf)
}

/// sys_pipe_open - Open an existing pipe by name. Returns pipe_id or 0 if not found.
pub fn sys_pipe_open(name_ptr: u64) -> u32 {
    if name_ptr == 0 {
        return 0;
    }
    let name = unsafe { read_user_str(name_ptr) };
    crate::ipc::pipe::open(name)
}

/// sys_pipe_list - List all open pipes. Each entry is 80 bytes:
///   [0..4]   pipe_id (u32 LE)
///   [4..8]   buffered_bytes (u32 LE)
///   [8..72]  name (64 bytes, null-terminated)
///   [72..80] padding (zeroed)
/// Returns total pipe count.
pub fn sys_pipe_list(buf_ptr: u64, buf_size: u32) -> u32 {
    let pipes = crate::ipc::pipe::list();
    let count = pipes.len();
    if buf_ptr != 0 && buf_size > 0 && is_valid_user_ptr(buf_ptr as u64, buf_size as u64) {
        let entry_size = 80usize;
        let max_entries = buf_size as usize / entry_size;
        let write = max_entries.min(count);
        let total = write * entry_size;
        if total > 0 {
            // Assemble all entries in a kernel-owned buffer (zero-initialized),
            // then copy out once via the mapping-validated helper.
            let mut out = alloc::vec![0u8; total];
            for (i, pipe) in pipes.iter().enumerate().take(write) {
                let offset = i * entry_size;
                // pipe_id [0..4]
                out[offset..offset + 4].copy_from_slice(&pipe.id.to_le_bytes());
                // buffered [4..8]
                out[offset + 4..offset + 8].copy_from_slice(&(pipe.buffered as u32).to_le_bytes());
                // name [8..72]
                let nlen = pipe.name_len.min(63);
                out[offset + 8..offset + 8 + nlen].copy_from_slice(&pipe.name[..nlen]);
            }
            // On failure, fall through and still return the total pipe count
            // (matches the prior best-effort write semantics).
            let _ = copy_to_user_bytes(buf_ptr, &out, total);
        }
    }
    count as u32
}

/// Set the window size for the PTY attached to a named input pipe.
///
/// arg1=input_pipe_id, arg2=(cols<<16)|rows. This is intentionally scoped to
/// the pipe endpoint owned by terminal frontends, so apps can update their PTY
/// size without needing direct access to the slave fd.
pub fn sys_pty_set_winsize(input_pipe: u32, packed: u32) -> u32 {
    let rows = (packed & 0xFFFF) as u16;
    let cols = (packed >> 16) as u16;
    if crate::ipc::pty::set_winsize_by_input_pipe(input_pipe, rows, cols) {
        packed
    } else {
        0
    }
}

/// Whether Ctrl+C belongs into the input of the PTY with this named pipe.
///
/// arg1=input_pipe_id. 1 while a Linux or Windows console program runs there:
/// it gets SIGINT or CTRL_C_EVENT or reads the key. Also 1 after SYS_PTY_KEYS. Other native programs do neither,
/// so their terminal ends them.
pub fn sys_pty_takes_interrupt(input_pipe: u32) -> u32 {
    crate::ipc::pty::takes_interrupt(input_pipe) as u32
}

/// The window of a terminal closes. Windows programs in it get
/// CTRL_CLOSE_EVENT and some time to end, which their terminal measures.
///
/// arg1=input_pipe_id, arg2=1 sends the event, 0 only asks. Returns how many of
/// them still run, 0xFFFFFFFF if the terminal belongs to another process.
pub fn sys_pty_hang_up(input_pipe: u32, tell: u32) -> u32 {
    crate::ipc::pty::hang_up(input_pipe, tell != 0).unwrap_or(u32::MAX)
}

/// Read single keys without echo from the caller's own terminal.
///
/// arg1=1 on, 0 off. Returns its size as (cols<<16)|rows, 0 without a PTY.
/// Ends by itself when the calling thread ends.
pub fn sys_pty_keys(on: u32) -> u32 {
    let id = crate::task::scheduler::current_thread_pty_id();
    if !crate::ipc::pty::set_keys(id, crate::task::scheduler::current_tid(), on != 0) {
        return 0;
    }
    let (rows, cols) = crate::ipc::pty::get_winsize(id).unwrap_or((25, 80));
    (cols as u32) << 16 | rows as u32
}

// =========================================================================
// Event bus (SYS_EVT_*)
// =========================================================================

/// Subscribe to system events. ebx=filter (0=all). Returns sub_id.
pub fn sys_evt_sys_subscribe(filter: u32) -> u32 {
    event_bus::system_subscribe(filter)
}

/// Poll system event. ebx=sub_id, ecx=buf_ptr (20 bytes). Returns 1 if event, 0 if empty.
pub fn sys_evt_sys_poll(sub_id: u32, buf_ptr: u64) -> u32 {
    if let Some(evt) = event_bus::system_poll(sub_id) {
        if buf_ptr != 0 {
            let mut bytes = [0u8; 20];
            for (i, word) in evt.words.iter().enumerate() {
                let off = i * 4;
                bytes[off..off + 4].copy_from_slice(&word.to_ne_bytes());
            }
            if !copy_to_user_bytes(buf_ptr, &bytes, 20) {
                return u32::MAX;
            }
        }
        1
    } else {
        0
    }
}

/// Unsubscribe from system events. ebx=sub_id.
pub fn sys_evt_sys_unsubscribe(sub_id: u32) -> u32 {
    event_bus::system_unsubscribe(sub_id);
    0
}

/// Create a module channel. ebx=name_ptr, ecx=name_len. Returns channel_id.
pub fn sys_evt_chan_create(name_ptr: u64, name_len: u32) -> u32 {
    let len = (name_len as usize).min(256);
    let Some(name_bytes) = copy_user_bytes(name_ptr, len, 256) else {
        return 0;
    };
    event_bus::channel_create(&name_bytes)
}

/// Subscribe to module channel. ebx=chan_id, ecx=filter. Returns sub_id.
pub fn sys_evt_chan_subscribe(chan_id: u32, filter: u32) -> u32 {
    let service = event_bus::is_service_channel(chan_id)
        && (scheduler::current_thread_uid() == 0
            || [DOCK, SESSIONHOST, NOTIFYD].contains(&scheduler::current_system_image()));
    event_bus::channel_subscribe(chan_id, filter, current_space(), service)
}

/// The desktop believes what these requests say, so check it here.
fn may_request(words: &[u32; 5]) -> bool {
    const REGISTER_SUB: u32 = 0x100C;
    const INJECT_KEY: u32 = 0x1022;
    const INJECT_POINTER: u32 = 0x1023;
    const WINDOW_PREVIEWS: u32 = 0x1047;
    match words[0] {
        // Where the input for a thread goes.
        REGISTER_SUB => scheduler::thread_page_directory(words[1]).is_some_and(|pd| pd.as_u64() == current_space()),
        // Input of somebody at another computer. It could answer any question.
        INJECT_KEY | INJECT_POINTER => {
            [VNCD, RDPD, VDAGENT].contains(&scheduler::current_system_image())
        }
        WINDOW_PREVIEWS => scheduler::current_system_image() == DOCK,
        _ => true,
    }
}

/// Copy the ABI's five native-endian words without allocating a temporary
/// vector. The record may be unaligned and straddle two user pages.
fn read_event(channel: u32, ptr: u64) -> Option<EventData> {
    type Words = [u32; 5];
    if !super::helpers::is_user_range_accessible(ptr, core::mem::size_of::<Words>() as u64) {
        return None;
    }
    let mut words = unsafe { (ptr as *const Words).read_unaligned() };
    // Dock progress carries no owner-bound SHM. Authenticate both broadcast
    // and unicast metadata here before the event reaches the consumer.
    if words[0] == 4 && channel == event_bus::DOCK {
        words[1] = scheduler::current_tid();
    }
    if channel == event_bus::COMPOSITOR && !may_request(&words) {
        return None;
    }
    Some(EventData { words })
}

/// Emit to module channel. ebx=chan_id, ecx=event_ptr (20 bytes). Returns 0.
pub fn sys_evt_chan_emit(chan_id: u32, event_ptr: u64) -> u32 {
    let Some(evt) = read_event(chan_id, event_ptr) else {
        return u32::MAX;
    };
    event_bus::channel_emit(chan_id, current_space(), evt);
    0
}

/// Poll module channel. ebx=chan_id, ecx=sub_id, edx=buf_ptr. Returns 1/0.
pub fn sys_evt_chan_poll(chan_id: u32, sub_id: u32, buf_ptr: u64) -> u32 {
    if let Some(evt) = event_bus::channel_poll(chan_id, sub_id, current_space()) {
        if buf_ptr != 0 {
            let mut bytes = [0u8; 20];
            for (i, word) in evt.words.iter().enumerate() {
                let off = i * 4;
                bytes[off..off + 4].copy_from_slice(&word.to_ne_bytes());
            }
            if !copy_to_user_bytes(buf_ptr, &bytes, 20) {
                return u32::MAX;
            }
        }
        1
    } else {
        0
    }
}

/// Unsubscribe from module channel. ebx=chan_id, ecx=sub_id.
pub fn sys_evt_chan_unsubscribe(chan_id: u32, sub_id: u32) -> u32 {
    event_bus::channel_unsubscribe(chan_id, sub_id, current_space());
    0
}

/// Destroy a module channel. ebx=chan_id.
pub fn sys_evt_chan_destroy(chan_id: u32) -> u32 {
    event_bus::channel_destroy(chan_id, current_space());
    0
}

/// Emit to a specific subscriber (unicast). ebx=chan_id, r10=sub_id, rdx=event_ptr.
pub fn sys_evt_chan_emit_to(chan_id: u32, sub_id: u32, event_ptr: u64) -> u32 {
    let Some(evt) = read_event(chan_id, event_ptr) else {
        return u32::MAX;
    };
    event_bus::channel_emit_to(chan_id, sub_id, evt);
    0
}

/// Block until an event is available on a channel subscription, or timeout.
///
/// Returns 1 if events are available, 0 on timeout/spurious wake.
/// `timeout_ms` = `u32::MAX` means wait indefinitely (capped at 60s safety net).
pub fn sys_evt_chan_wait(chan_id: u32, sub_id: u32, timeout_ms: u32) -> u32 {
    if timeout_ms == 0 {
        return event_bus::channel_has_events(chan_id, sub_id, current_space()) as u32;
    }
    let tid = crate::task::scheduler::current_tid();

    // Compute wake tick. Cap indefinite waits at 60 seconds as safety net.
    let effective_ms = if timeout_ms == u32::MAX {
        60_000
    } else {
        timeout_ms
    };
    let pit_hz = crate::arch::hal::timer_frequency_hz() as u32;
    let ticks = (effective_ms as u64 * pit_hz as u64 / 1000) as u32;
    let ticks = if ticks == 0 { 1 } else { ticks };
    let now = crate::arch::hal::timer_current_ticks();
    let wake_at = now.wrapping_add(ticks);

    match event_bus::channel_register_waiter_and_block(chan_id, sub_id, current_space(), tid, wake_at) {
        event_bus::WaitStatus::Ready => 1,
        event_bus::WaitStatus::Unavailable => 0,
        event_bus::WaitStatus::Blocked => {
            crate::task::scheduler::schedule();
            event_bus::channel_finish_wait(chan_id, sub_id, current_space(), tid) as u32
        }
    }
}

/// Wake the compositor's management thread if it is blocked.
///
/// Uses a two-tier approach for IRQ safety:
///   1. `try_wake_thread()` — non-blocking attempt (succeeds if SCHEDULER lock
///      is uncontended, which is the common case).
///   2. `deferred_wake()` — lock-free atomic enqueue; the next timer tick drains
///      deferred wakes under the already-held SCHEDULER lock.
///
/// This avoids ever calling the blocking `SCHEDULER.lock()` from IRQ context,
/// which could stall the IRQ handler on a contended lock and interact badly
/// with SMP context-switch timing (observed as GPF at irq_iret_done with
/// RSP outside kernel stack bounds).
pub fn wake_compositor_if_blocked() {
    let tid = super::COMPOSITOR_TID.load(Ordering::Relaxed);
    if tid != 0 {
        if !crate::task::scheduler::try_wake_thread(tid) {
            // Lock contended — defer to next timer tick (≤1ms latency).
            crate::task::scheduler::deferred_wake(tid);
        }
    }
}

// =========================================================================
// Shared memory (SYS_SHM_CREATE, SYS_SHM_MAP, SYS_SHM_UNMAP, SYS_SHM_DESTROY)
// =========================================================================

/// Create a shared memory region. ebx=size (bytes, rounded up to page).
/// Returns shm_id (>0) on success, 0 on failure.
pub fn sys_shm_create(size: u32) -> u32 {
    let tid = crate::task::scheduler::current_tid();
    match crate::ipc::shared_memory::create(size as usize, tid) {
        Some(id) => id,
        None => 0,
    }
}

/// Byte capacity of an existing shared memory region. Zero means unavailable.
pub fn sys_shm_size(shm_id: u32) -> u32 {
    let size = u32::try_from(shared_memory::region_size(shm_id)).unwrap_or(0);
    if size == 0 {
        shared_memory::guess::missed(shm_id);
    }
    size
}

/// Map a shared memory region into the caller's address space.
/// ebx=shm_id. Returns virtual address (u32) or 0 on failure.
pub fn sys_shm_map(shm_id: u32) -> u32 {
    let address = shared_memory::map_into_current(shm_id) as u32;
    if address == 0 {
        shared_memory::guess::missed(shm_id);
    }
    address
}

/// Map a fresh, size-checked IPC transfer from the expected creator.
pub fn sys_shm_map_transfer(shm_id: u32, owner_tid: u32, bytes: u32) -> u32 {
    let address = shared_memory::map_transfer(shm_id, owner_tid, bytes as usize) as u32;
    if address == 0 {
        shared_memory::guess::missed(shm_id);
    }
    address
}

/// Unmap a shared memory region from the caller's address space.
/// ebx=shm_id. Returns 0 on success, u32::MAX on failure.
pub fn sys_shm_unmap(shm_id: u32) -> u32 {
    if crate::ipc::shared_memory::unmap_from_current(shm_id) {
        0
    } else {
        u32::MAX
    }
}

/// Destroy a shared memory region (owner only).
/// ebx=shm_id. Returns 0 on success, u32::MAX on failure.
pub fn sys_shm_destroy(shm_id: u32) -> u32 {
    let tid = crate::task::scheduler::current_tid();
    if crate::ipc::shared_memory::destroy(shm_id, tid) {
        0
    } else {
        u32::MAX
    }
}
