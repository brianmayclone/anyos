// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! SPICE vdagent daemon for anyOS.
//!
//! Bridges the SPICE vdagent clipboard protocol between the QEMU host and the
//! anyOS compositor, enabling bidirectional clipboard synchronization.
//!
//! Communicates with the host via a VirtIO serial port (`/dev/vport0`) using
//! the VDAgent protocol, and with the compositor via SHM-based IPC.
//!
//! # Usage
//!
//! QEMU must be started with SPICE and virtio-serial:
//! ```
//! qemu-system-x86_64 ... \
//!   -spice port=5930,addr=127.0.0.1,disable-ticketing=on \
//!   -device virtio-serial \
//!   -chardev spicevmc,id=vdagent,debug=0,name=vdagent \
//!   -device virtserialport,chardev=vdagent,name=com.redhat.spice.0
//! ```

#![no_std]
#![no_main]

anyos_std::entry!(main);

mod config;

use alloc::string::String;
use anyos_std::{fs, ipc, process, Vec};
use config::{LogLevel, VdAgentConfig};
use core::sync::atomic::AtomicU32;
use libsvc::ServiceLifecycle;

static MOUSE_LOG_COUNT: AtomicU32 = AtomicU32::new(0);

// ── Logging helpers ──────────────────────────────────────────────────────────

static mut CURRENT_LOG_LEVEL: LogLevel = LogLevel::Info;

fn log_level() -> LogLevel {
    unsafe { CURRENT_LOG_LEVEL }
}

fn set_log_level(lvl: LogLevel) {
    unsafe {
        CURRENT_LOG_LEVEL = lvl;
    }
}

macro_rules! vd_log {
    ($lvl:expr, $tag:expr, $($arg:tt)*) => {
        if log_level().enabled($lvl) {
            anyos_std::println!("vdagent[{}]: {}", $tag, format_args!($($arg)*));
        }
    };
}
macro_rules! vd_error { ($($a:tt)*) => { vd_log!(LogLevel::Error, "ERROR", $($a)*) } }
macro_rules! vd_warn  { ($($a:tt)*) => { vd_log!(LogLevel::Warn,  "WARN",  $($a)*) } }
macro_rules! vd_info  { ($($a:tt)*) => { vd_log!(LogLevel::Info,  "INFO",  $($a)*) } }
macro_rules! vd_debug { ($($a:tt)*) => { vd_log!(LogLevel::Debug, "DEBUG", $($a)*) } }

// ── VDAgent Protocol Constants ───────────────────────────────────────────────

/// VDAgent protocol version.
const VD_AGENT_PROTOCOL: u32 = 1;

/// SPICE forwards agent messages to the viewer only on the client port.
const VDP_CLIENT_PORT: u32 = 1;
const VDP_SERVER_PORT: u32 = 2;

/// VDAgent message types.
const VD_AGENT_MOUSE_STATE: u32 = 1;
const VD_AGENT_MONITORS_CONFIG: u32 = 2;
const VD_AGENT_REPLY: u32 = 3;
const VD_AGENT_CLIPBOARD: u32 = 4;
const VD_AGENT_ANNOUNCE_CAPABILITIES: u32 = 6;
const VD_AGENT_CLIPBOARD_GRAB: u32 = 7;
const VD_AGENT_CLIPBOARD_REQUEST: u32 = 8;

/// Clipboard data types.
const VD_AGENT_CLIPBOARD_UTF8_TEXT: u32 = 1;

/// Agent capability bit indices, per upstream `spice-protocol/spice/vd_agent.h`.
/// Earlier versions of this file used wrong values (2/3) for the clipboard
/// caps, which caused QEMU's SPICE server to think we couldn't do clipboard
/// at all (bit 2 is REPLY, bit 3 is the deprecated legacy CLIPBOARD).
#[allow(dead_code)]
const VD_AGENT_CAP_MOUSE_STATE: u32 = 0;
#[allow(dead_code)]
const VD_AGENT_CAP_MONITORS_CONFIG: u32 = 1;
#[allow(dead_code)]
const VD_AGENT_CAP_REPLY: u32 = 2;
#[allow(dead_code)]
const VD_AGENT_CAP_CLIPBOARD: u32 = 3; // legacy, deprecated
#[allow(dead_code)]
const VD_AGENT_CAP_DISPLAY_CONFIG: u32 = 4;
#[allow(dead_code)]
const VD_AGENT_CAP_CLIPBOARD_BY_DEMAND: u32 = 5;
#[allow(dead_code)]
const VD_AGENT_CAP_CLIPBOARD_SELECTION: u32 = 6;
#[allow(dead_code)]
const VD_AGENT_CAP_SPARSE_MONITORS_CONFIG: u32 = 7;
#[allow(dead_code)]
const VD_AGENT_CAP_GUEST_LINEEND_LF: u32 = 8;
#[allow(dead_code)]
const VD_AGENT_CAP_GUEST_LINEEND_CRLF: u32 = 9;
#[allow(dead_code)]
const VD_AGENT_CAP_MAX_CLIPBOARD: u32 = 10;

// QEMU's SPICE server actually serialises mouse buttons as `1 << SpiceMouseButton`,
// not `SpiceMouseButtonMask`: LEFT (enum=1) -> bit 1, MIDDLE (2) -> bit 2,
// RIGHT (3) -> bit 3, wheel-UP (4) -> bit 4, wheel-DOWN (5) -> bit 5. The
// `SpiceMouseButtonMask` typedef in spice/enums.h reads bit-for-bit RFB-like,
// but tracing real packets shows that QEMU does not use those mask values.
// The compositor's CMD_INJECT_POINTER follows the RFB convention (LEFT bit 0,
// MIDDLE bit 1, RIGHT bit 2, wheel-up bit 3, wheel-down bit 4), so we shift
// the SPICE mask right by one bit before forwarding.

// ── Compositor IPC Constants ─────────────────────────────────────────────────

const CMD_SET_CLIPBOARD: u32 = 0x1011;
const CMD_GET_CLIPBOARD: u32 = 0x1012;
const CMD_REGISTER_SUB: u32 = 0x100C;
const CMD_INJECT_POINTER: u32 = 0x1023;
const RESP_CLIPBOARD_DATA: u32 = 0x2010;
/// The compositor accepts at most 64 KiB.
const MAX_CLIPBOARD_SIZE: usize = 65536;

// ── Wire Format Structures ───────────────────────────────────────────────────

// VDI chunk header: [port:u32, size:u32] = 8 bytes
// VDAgent message header: [protocol:u32, type:u32, opaque:u64, size:u32] = 20 bytes

const VDI_CHUNK_HDR_SIZE: usize = 8; // port(4) + size(4)
const VD_AGENT_MSG_HDR_SIZE: usize = 20; // protocol(4) + type(4) + opaque(8) + size(4)

// ── Clipboard IPC (same as vncd/clipboard.rs) ────────────────────────────────

fn set_compositor_clipboard(comp_chan: u32, text: &[u8]) {
    if text.is_empty() || text.len() > MAX_CLIPBOARD_SIZE {
        return;
    }
    let data_len = text.len() as u32;
    let shm_id = ipc::shm_create(data_len);
    if shm_id == 0 {
        return;
    }
    let shm_addr = ipc::shm_map(shm_id);
    if shm_addr == 0 {
        ipc::shm_destroy(shm_id);
        return;
    }
    unsafe {
        core::ptr::copy_nonoverlapping(text.as_ptr(), shm_addr as *mut u8, text.len());
    }
    let cmd: [u32; 5] = [CMD_SET_CLIPBOARD, shm_id, data_len, 0, 0];
    ipc::evt_chan_emit(comp_chan, &cmd);
    process::sleep(32);
    ipc::shm_unmap(shm_id);
    ipc::shm_destroy(shm_id);
}

fn get_compositor_clipboard(comp_chan: u32, reply_chan: u32, sub_id: u32, buf: &mut [u8]) -> usize {
    if buf.is_empty() {
        return 0;
    }
    let cap = buf.len().min(MAX_CLIPBOARD_SIZE) as u32;
    let tid = process::getpid();
    // shm_id field is 0 — compositor provides its own persistent SHM.
    let cmd: [u32; 5] = [CMD_GET_CLIPBOARD, 0, cap, tid, 0];
    ipc::evt_chan_emit(comp_chan, &cmd);

    let mut response = [0u32; 5];
    for _ in 0..50 {
        while ipc::evt_chan_poll(reply_chan, sub_id, &mut response) {
            if response[0] == RESP_CLIPBOARD_DATA && response[4] == tid {
                if response[3] != 0 {
                    return 0;
                } // Only share text.
                let comp_shm_id = response[1];
                let result_len = response[2] as usize;
                let copy_len = result_len.min(buf.len());
                if copy_len > 0 && comp_shm_id != 0 {
                    // Map compositor-owned SHM, copy, unmap (do NOT destroy).
                    let shm_addr = ipc::shm_map(comp_shm_id);
                    if shm_addr != 0 {
                        unsafe {
                            core::ptr::copy_nonoverlapping(
                                shm_addr as *const u8,
                                buf.as_mut_ptr(),
                                copy_len,
                            );
                        }
                        ipc::shm_unmap(comp_shm_id);
                    } else {
                        return 0;
                    }
                }
                return copy_len;
            }
        }
        process::sleep(5);
    }
    0
}

// ── VDAgent Message Construction ─────────────────────────────────────────────

/// A VDAgent message may span multiple 2 KiB VDI chunks. Never log the payload.
fn send_message(fd: u32, msg_type: u32, payload: &[u8]) {
    let mut msg = Vec::with_capacity(VD_AGENT_MSG_HDR_SIZE + payload.len());
    msg.extend_from_slice(&VD_AGENT_PROTOCOL.to_le_bytes());
    msg.extend_from_slice(&msg_type.to_le_bytes());
    msg.extend_from_slice(&0u64.to_le_bytes());
    msg.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    msg.extend_from_slice(payload);

    let mut chunk = Vec::with_capacity(VDI_CHUNK_HDR_SIZE + 2048);
    for part in msg.chunks(2048) {
        chunk.clear();
        chunk.extend_from_slice(&VDP_CLIENT_PORT.to_le_bytes());
        chunk.extend_from_slice(&(part.len() as u32).to_le_bytes());
        chunk.extend_from_slice(part);
        let mut pending = chunk.as_slice();
        while !pending.is_empty() {
            let n = fs::write(fd, pending) as usize;
            if n == 0 || n > pending.len() {
                vd_warn!("virtio-serial write failed (message type {})", msg_type);
                return;
            }
            pending = &pending[n..];
        }
    }
}

/// Send an ANNOUNCE_CAPABILITIES message to the host.
fn send_capabilities(fd: u32, request: bool) {
    // Bit layout: u32 request flag, then u32[] capability words.
    let mut payload = Vec::with_capacity(8);
    payload.extend_from_slice(&(request as u32).to_le_bytes());
    // Capability word 0: clipboard + input. MOUSE_STATE / MONITORS_CONFIG must
    // be advertised before the SPICE host will route mouse events through the
    // vdagent channel — without these bits the host falls back to delivering
    // pointer events via the SPICE inputs channel (vmmouse / virtio-mouse-pci).
    let cap_word: u32 = (1 << VD_AGENT_CAP_MOUSE_STATE)
        | (1 << VD_AGENT_CAP_MONITORS_CONFIG)
        | (1 << VD_AGENT_CAP_REPLY)
        | (1 << VD_AGENT_CAP_CLIPBOARD_BY_DEMAND)
        | (1 << VD_AGENT_CAP_CLIPBOARD_SELECTION)
        | (1 << VD_AGENT_CAP_MAX_CLIPBOARD);
    payload.extend_from_slice(&cap_word.to_le_bytes());

    send_message(fd, VD_AGENT_ANNOUNCE_CAPABILITIES, &payload);
}

struct Clipboard {
    selection: bool,
    advertised: bool,
    last: Vec<u8>,
    limit: usize,
}

impl Clipboard {
    fn send(&self, fd: u32, kind: u32, data: &[u8]) {
        let mut payload = Vec::with_capacity(8 + data.len());
        if self.selection {
            payload.extend_from_slice(&[0; 4]);
        }
        payload.extend_from_slice(&VD_AGENT_CLIPBOARD_UTF8_TEXT.to_le_bytes());
        payload.extend_from_slice(data);
        send_message(fd, kind, &payload);
    }

    fn receive(&mut self, fd: u32, comp_chan: u32, kind: u32, payload: &[u8]) {
        // X11 PRIMARY changes on selection alone. It must not replace CLIPBOARD.
        let payload = if self.selection {
            if payload.len() < 4 || payload[0] != 0 {
                return;
            }
            &payload[4..]
        } else {
            payload
        };
        if kind == VD_AGENT_CLIPBOARD_GRAB {
            if payload
                .chunks_exact(4)
                .any(|t| read_u32_le(t, 0) == VD_AGENT_CLIPBOARD_UTF8_TEXT)
            {
                vd_debug!("host grabbed clipboard");
                self.advertised = false;
                self.send(fd, VD_AGENT_CLIPBOARD_REQUEST, &[]);
            }
        } else if read_u32_le(payload, 0) == VD_AGENT_CLIPBOARD_UTF8_TEXT {
            if kind == VD_AGENT_CLIPBOARD_REQUEST {
                // Return the text we advertised, never a later unrelated selection.
                if self.advertised {
                    self.send(fd, VD_AGENT_CLIPBOARD, &self.last);
                }
            } else {
                let text = &payload[4..];
                if !text.is_empty()
                    && text.len() <= self.limit
                    && core::str::from_utf8(text).is_ok()
                {
                    vd_debug!("received clipboard data ({} bytes) <- host", text.len());
                    set_compositor_clipboard(comp_chan, text);
                    // Do not grab the host clipboard back on the next compositor poll.
                    self.last.clear();
                    self.last.extend_from_slice(text);
                }
            }
        }
    }
}

fn send_reply(fd: u32, reply_to: u32, error: u32) {
    let mut payload = Vec::with_capacity(8);
    payload.extend_from_slice(&reply_to.to_le_bytes());
    payload.extend_from_slice(&error.to_le_bytes());
    send_message(fd, VD_AGENT_REPLY, &payload);
}

/// Inject an absolute-positioned pointer event. We shift the SPICE button
/// mask right by one bit so QEMU's `1 << SpiceMouseButton` encoding lines up
/// with the compositor's RFB-style mask (LEFT bit 0, etc.). Wheel ticks are
/// edge-triggered — a bit toggle within one frame is one scroll notch.
///
/// `is_virtual_desktop`: when 1, x/y are already translated to global
/// virtual-desktop coords (per-output offset added) and the compositor
/// must bypass its single-output / vmmouse edge-guard. When 0, behaviour
/// is the legacy vncd path (single-output absolute).
fn inject_mouse(comp_chan: u32, x: u32, y: u32, buttons: u32, is_virtual_desktop: u32) {
    let mask = (buttons >> 1) & 0x1F;
    let evt = [CMD_INJECT_POINTER, x, y, mask, is_virtual_desktop];
    ipc::evt_chan_emit(comp_chan, &evt);
}

// ── Message Parsing ──────────────────────────────────────────────────────────

fn read_u32_le(buf: &[u8], offset: usize) -> u32 {
    if offset + 4 > buf.len() {
        return 0;
    }
    u32::from_le_bytes([
        buf[offset],
        buf[offset + 1],
        buf[offset + 2],
        buf[offset + 3],
    ])
}

/// Tracks the last absolute pointer state we forwarded to the compositor so
/// we can skip redundant identical samples (SPICE sometimes streams the same
/// position multiple times when the wire latency is low).
struct PointerState {
    x: u32,
    y: u32,
    buttons: u32,
    initialized: bool,
}

/// Cached per-display offset/size from the most recent VD_AGENT_MONITORS_CONFIG.
/// SPICE's `VDAgentMouseState.display_id` (offset 12 in the 13-byte packed
/// payload) is the index into this table — x/y arrive in *local* pixel
/// coordinates of display N and we translate to virtual-desktop coords by
/// adding (offset_x, offset_y) of that display, mirroring what upstream
/// linux-vdagentd does in `vdagentd/uinput.c`. Without this translation the
/// compositor's per-output edge-guard would either reject clicks on the
/// secondary display (stale-vmmouse path) or place them inside output 0.
#[derive(Clone, Copy, Default)]
struct MonitorRect {
    offset_x: i32,
    offset_y: i32,
    width: u32,
    height: u32,
}
const MAX_MONITORS: usize = 16;
static mut MONITOR_TABLE: [MonitorRect; MAX_MONITORS] = [MonitorRect {
    offset_x: 0,
    offset_y: 0,
    width: 0,
    height: 0,
}; MAX_MONITORS];
static mut MONITOR_COUNT: usize = 0;

fn set_monitor_table(entries: &[(i32, i32, u32, u32)]) {
    unsafe {
        let n = entries.len().min(MAX_MONITORS);
        for (i, e) in entries.iter().take(n).enumerate() {
            MONITOR_TABLE[i] = MonitorRect {
                offset_x: e.0,
                offset_y: e.1,
                width: e.2,
                height: e.3,
            };
        }
        MONITOR_COUNT = n;
    }
}

fn lookup_monitor(display_id: u8) -> Option<MonitorRect> {
    unsafe {
        let idx = display_id as usize;
        if idx < MONITOR_COUNT {
            Some(MONITOR_TABLE[idx])
        } else {
            None
        }
    }
}

/// Bootstrap the monitor offset table by querying the kernel display list.
/// SPICE only sends VD_AGENT_MONITORS_CONFIG in response to a host-side
/// layout change (resize, hotplug, …); for the initial state we have to
/// derive the layout ourselves — exactly like upstream linux-vdagentd does
/// from Xorg/Wayland, just we read from `anyos_std::display::list()` and
/// assume the compositor's default horizontal stacking (output N at
/// virtual_x = sum of widths of outputs 0..N).
///
/// Called lazily from the MOUSE_STATE handler when the cache is empty so
/// the cost is paid only once, on the first mouse event after boot.
fn bootstrap_monitor_table_from_kernel() {
    let displays = anyos_std::display::list(16);
    if displays.is_empty() {
        return;
    }
    let mut table: Vec<(i32, i32, u32, u32)> = Vec::with_capacity(displays.len());
    let mut x_cursor: i32 = 0;
    for d in displays.iter() {
        if !d.is_connected() {
            continue;
        }
        let w = if d.current_w > 0 {
            d.current_w
        } else {
            d.preferred_w
        };
        let h = if d.current_h > 0 {
            d.current_h
        } else {
            d.preferred_h
        };
        if w == 0 || h == 0 {
            continue;
        }
        table.push((x_cursor, 0, w, h));
        x_cursor += w as i32;
    }
    if table.is_empty() {
        return;
    }
    set_monitor_table(&table);
    vd_info!(
        "bootstrap: cached {} monitor offsets from kernel display list",
        table.len()
    );
}

/// Parse a SPICE VDAgentMonitorsConfig payload and push the resulting
/// layout to displayd. Errors are logged but do not propagate — SPICE
/// always wants a `VD_AGENT_REPLY` regardless of whether we could
/// honour the request.
fn handle_monitors_config(payload: &[u8]) {
    if payload.len() < 8 {
        vd_debug!("monitors_config: short payload ({} bytes)", payload.len());
        return;
    }
    let num = read_u32_le(payload, 0) as usize;
    let _flags = read_u32_le(payload, 4);
    const ENTRY_SIZE: usize = 20;
    if payload.len() < 8 + num * ENTRY_SIZE {
        vd_debug!(
            "monitors_config: payload too short for {} monitors ({} bytes)",
            num,
            payload.len()
        );
        return;
    }
    if num == 0 || num > 16 {
        vd_debug!("monitors_config: implausible num_monitors={}", num);
        return;
    }
    let mut entries: Vec<anyos_std::display::LayoutEntry> = Vec::with_capacity(num);
    let mut table: Vec<(i32, i32, u32, u32)> = Vec::with_capacity(num);
    for i in 0..num {
        let off = 8 + i * ENTRY_SIZE;
        let height = read_u32_le(payload, off);
        let width = read_u32_le(payload, off + 4);
        let _depth = read_u32_le(payload, off + 8);
        let x = read_u32_le(payload, off + 12) as i32;
        let y = read_u32_le(payload, off + 16) as i32;
        // Always populate the table slot so display_id lookup is dense even
        // when a slot is "disabled" (width=0). Downstream MOUSE_STATE
        // translation falls back to identity for zero-size entries.
        table.push((x, y, width, height));
        if width == 0 || height == 0 {
            // Disabled monitor — skip from the LayoutEntry list pushed to
            // displayd, but keep the slot in the translation table.
            continue;
        }
        let mut entry = if entries.is_empty() {
            anyos_std::display::LayoutEntry::primary(i as u32, x, y, width, height)
        } else {
            anyos_std::display::LayoutEntry::secondary(i as u32, x, y, width, height)
        };
        entry.mode_refresh_mhz = 60_000;
        entries.push(entry);
    }
    set_monitor_table(&table);
    vd_debug!("monitors_config: cached {} monitor offsets", table.len());
    if entries.is_empty() {
        vd_debug!("monitors_config: no enabled monitors after parse");
        return;
    }
    if let Some(client) = libdisplay_client::DisplaydClient::connect() {
        match client.push_layout(&entries) {
            Some(0) => vd_debug!(
                "monitors_config: pushed {} entries to displayd",
                entries.len()
            ),
            Some(code) => vd_debug!("monitors_config: displayd rejected layout (code {})", code),
            None => vd_debug!("monitors_config: timeout waiting for displayd"),
        }
        client.disconnect();
    } else {
        vd_debug!("monitors_config: cannot reach displayd channel");
    }
}

/// Process a complete VDAgent message from the receive buffer.
fn handle_agent_message(
    fd: u32,
    comp_chan: u32,
    msg_type: u32,
    payload: &[u8],
    clipboard: &mut Clipboard,
    last_pointer: &mut PointerState,
) {
    match msg_type {
        VD_AGENT_ANNOUNCE_CAPABILITIES => {
            // payload: u32 request, then u32 cap_word_0 (and possibly more).
            // request=1 means the host wants us to reply with our own caps
            // (with request=0). If we don't reply, SPICE eventually drops us
            // with CLIENT_DISCONNECTED and reconnects in an infinite loop.
            let request = if payload.len() >= 4 {
                read_u32_le(payload, 0)
            } else {
                0
            };
            let cap0 = if payload.len() >= 8 {
                read_u32_le(payload, 4)
            } else {
                0
            };
            let has_clip_demand = (cap0 & (1 << VD_AGENT_CAP_CLIPBOARD_BY_DEMAND)) != 0;
            let has_clip_sel = (cap0 & (1 << VD_AGENT_CAP_CLIPBOARD_SELECTION)) != 0;
            vd_debug!(
                "host caps: payload={}B request={} cap0=0x{:x} by_demand={} sel={}",
                payload.len(),
                request,
                cap0,
                has_clip_demand,
                has_clip_sel
            );
            clipboard.selection = has_clip_sel;
            if request == 1 {
                send_capabilities(fd, false);
                vd_debug!("sent caps reply");
            }
        }

        VD_AGENT_CLIPBOARD_GRAB | VD_AGENT_CLIPBOARD_REQUEST | VD_AGENT_CLIPBOARD => {
            clipboard.receive(fd, comp_chan, msg_type, payload);
        }

        VD_AGENT_MOUSE_STATE => {
            // VDAgentMouseState wire layout (SPICE_ATTR_PACKED, 13 bytes):
            //   u32 x          @0
            //   u32 y          @4
            //   u32 buttons    @8
            //   u8  display_id @12
            //
            // x/y arrive in the *local* pixel coordinates of `display_id`
            // — SPICE's qemu-side server tags them with whichever client
            // SPICE-display window the host pointer is currently in. We
            // translate to virtual-desktop coords by looking up the
            // monitor offset cached from the most recent
            // VD_AGENT_MONITORS_CONFIG. This mirrors what upstream
            // linux-vdagentd (vdagentd/uinput.c) does before pushing
            // events to uinput. Without translation, secondary-display
            // clicks would land on the primary because the compositor's
            // edge-guard treats them as stale-vmmouse samples.
            if payload.len() >= 13 {
                let x = read_u32_le(payload, 0);
                let y = read_u32_le(payload, 4);
                let buttons = read_u32_le(payload, 8);
                let display_id = payload[12];

                // Lazy-bootstrap on the first MOUSE_STATE event we ever
                // see if the host hasn't sent us a MONITORS_CONFIG yet.
                // The SPICE host typically only sends MONITORS_CONFIG in
                // response to a host-side layout change, never on startup
                // — without this, display_id > 0 events would not be
                // translated at all (local==virt) and clicks on the
                // secondary display would be silently routed to display 0.
                if unsafe { MONITOR_COUNT } == 0 {
                    bootstrap_monitor_table_from_kernel();
                }

                let (vx, vy, used_translation) = if let Some(rect) = lookup_monitor(display_id) {
                    if rect.width != 0 && rect.height != 0 {
                        (
                            (x as i32 + rect.offset_x) as u32,
                            (y as i32 + rect.offset_y) as u32,
                            true,
                        )
                    } else {
                        (x, y, false)
                    }
                } else {
                    (x, y, false)
                };

                // Dedup identical samples on the translated coords; emit
                // on every position OR button change. Always log button
                // transitions at info level so the path stays observable.
                let same = last_pointer.initialized
                    && last_pointer.x == vx
                    && last_pointer.y == vy
                    && last_pointer.buttons == buttons;
                if same {
                    return;
                }
                let button_change = !last_pointer.initialized || last_pointer.buttons != buttons;
                if button_change {
                    vd_info!(
                        "mouse buttons 0x{:x} -> 0x{:x} at display={} local=({},{}) virt=({},{})",
                        last_pointer.buttons,
                        buttons,
                        display_id,
                        x,
                        y,
                        vx,
                        vy
                    );
                } else {
                    let count = MOUSE_LOG_COUNT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                    if count < 4 {
                        vd_info!(
                            "mouse #{} display={} local=({},{}) virt=({},{}) buttons=0x{:x}",
                            count,
                            display_id,
                            x,
                            y,
                            vx,
                            vy,
                            buttons
                        );
                    }
                }
                last_pointer.x = vx;
                last_pointer.y = vy;
                last_pointer.buttons = buttons;
                last_pointer.initialized = true;
                let virt_flag = if used_translation { 1 } else { 0 };
                inject_mouse(comp_chan, vx, vy, buttons, virt_flag);
            }
        }

        VD_AGENT_MONITORS_CONFIG => {
            // Host pushes the desired monitor layout (resize, add/remove
            // monitor, …). Wire format (SPICE protocol):
            //
            //   uint32 num_monitors
            //   uint32 flags
            //   VDAgentMonConfig monitors[num_monitors] {
            //     uint32 height
            //     uint32 width
            //     uint32 depth
            //     uint32 x
            //     uint32 y
            //   }       // 20 bytes per monitor
            //
            // Translate to anyos_std::display::LayoutEntry and forward
            // to displayd via libdisplay_client::push_layout. displayd
            // owns the layout-owner privilege and can call
            // SYS_DISPLAY_SET_LAYOUT atomically.
            vd_debug!("host monitors_config (payload {} bytes)", payload.len());
            handle_monitors_config(payload);
            send_reply(fd, VD_AGENT_MONITORS_CONFIG, 0);
        }

        _ => {
            // Unknown message type — ignore.
        }
    }
}

// ── Main Entry Point ─────────────────────────────────────────────────────────

/// Try to open the configured port, with documented fallbacks.
///
/// Resolution order:
///   1. `cfg.effective_device_path()` — `/dev/virtio-ports/<port_name>`
///   2. `cfg.alias_device_path()`    — `/dev/vport-spice` etc. (well-known names)
///   3. `/dev/vport0`                 — last-resort fallback for legacy single-port
fn open_port(cfg: &VdAgentConfig) -> (u32, String) {
    let candidates: Vec<String> = {
        let mut v = Vec::new();
        v.push(cfg.effective_device_path());
        if let Some(a) = cfg.alias_device_path() {
            v.push(a);
        }
        v.push(String::from("/dev/vport0"));
        v
    };
    for path in candidates.iter() {
        let fd = fs::open(path.as_str(), fs::O_WRITE);
        if fd != u32::MAX {
            return (fd, path.clone());
        }
        vd_debug!("port {} unavailable", path);
    }
    (u32::MAX, String::new())
}

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    if raw.contains("--help") {
        anyos_std::println!(
            "vdagent - SPICE clipboard agent\n\
             \n\
             Usage: vdagent\n\
             \n\
             Configuration is read from confd at services/vdagent/config.\n\
             See docs/spice-vdagent.md for details."
        );
        return;
    }

    let mut lifecycle = ServiceLifecycle::connect("vdagent").ok();
    if let Some(lifecycle) = lifecycle.as_mut() {
        let _ = lifecycle.notify_starting();
        let _ = lifecycle.set_health("starting");
    }

    // Register schema with confd (idempotent) so that the runtime keys
    // — port_name, log_level, clipboard_poll_ms, etc. — are visible at
    // /services/vdagent/config/* and overridable via confctl. Failure is
    // logged but non-fatal: we proceed with built-in defaults.
    let _registered = config::register_manifest();
    let cfg = config::load();
    set_log_level(cfg.log_level);

    if !cfg.enabled {
        vd_info!("disabled via config (services/vdagent/config/enabled=false) — exiting");
        if let Some(lifecycle) = lifecycle.as_mut() {
            let _ = lifecycle.set_health("disabled");
            let _ = lifecycle.notify_ready();
        }
        return;
    }

    vd_info!(
        "starting (port_name={}, poll={}ms, idle={}ms)",
        cfg.port_name,
        cfg.clipboard_poll_ms,
        cfg.idle_sleep_ms
    );

    // Open the VirtIO serial port (named, alias, or fallback).
    let (fd, opened_path) = open_port(&cfg);
    if fd == u32::MAX {
        // Normal on a real computer and in most virtual machines.
        vd_info!(
            "not needed, no virtio-serial port found (tried /dev/virtio-ports/{}, alias, /dev/vport0)",
            cfg.port_name
        );
        if let Some(lifecycle) = lifecycle.as_mut() {
            let _ = lifecycle.set_health("not_needed");
            let _ = lifecycle.notify_ready();
        }
        return;
    }
    vd_info!("opened {}", opened_path);

    // Connect to compositor event channel.
    let comp_chan = ipc::evt_chan_create("compositor");
    let reply_chan = ipc::evt_chan_create("vdagent.reply");
    let sub_id = ipc::evt_chan_subscribe(reply_chan, 0);
    let tid = process::getpid();
    ipc::evt_chan_emit(comp_chan, &[CMD_REGISTER_SUB, tid, sub_id, reply_chan, 0]);
    vd_debug!("connected to compositor");

    // Announce our capabilities to the host.
    send_capabilities(fd, true);
    vd_debug!("announced capabilities");
    if let Some(lifecycle) = lifecycle.as_mut() {
        let _ = lifecycle.notify_ready();
        let _ = lifecycle.set_health("ready");
    }

    // State
    let mut clipboard = Clipboard {
        selection: false,
        advertised: false,
        last: Vec::new(),
        limit: cfg.max_clipboard_bytes.min(MAX_CLIPBOARD_SIZE),
    };
    let mut last_pointer = PointerState {
        x: 0,
        y: 0,
        buttons: 0,
        initialized: false,
    };
    // Pre-load the compositor's existing clipboard so we don't immediately
    // fire a GRAB on the first poll. If we did, spice-gtk would mark the
    // guest as the clipboard owner before any user action, and host->guest
    // sync would be blocked until the agent observed an explicit RELEASE.
    let mut clip_buf = alloc::vec![0u8; MAX_CLIPBOARD_SIZE];
    let len = get_compositor_clipboard(comp_chan, reply_chan, sub_id, &mut clip_buf);
    if len <= clipboard.limit {
        clipboard.last.extend_from_slice(&clip_buf[..len]);
    }
    let mut last_clipboard_check: u32 = 0;

    // Reassembly buffer for partial VDI chunk reads.
    let mut reassembly_buf: Vec<u8> = Vec::new();
    // Server pointer messages may arrive between client clipboard chunks.
    let mut client = Vec::new();
    let mut server = Vec::new();

    loop {
        // ── Read from virtio-serial (non-blocking) ───────────────────────
        let mut read_buf = [0u8; 4096];
        let n = fs::read(fd, &mut read_buf);
        if n > 0 && n != u32::MAX {
            let n = n as usize;
            reassembly_buf.extend_from_slice(&read_buf[..n]);

            // Process complete messages from the reassembly buffer.
            loop {
                if reassembly_buf.len() < VDI_CHUNK_HDR_SIZE {
                    break; // Need more data for chunk header.
                }

                let chunk_size = read_u32_le(&reassembly_buf, 4) as usize;
                if chunk_size > MAX_CLIPBOARD_SIZE + 64 {
                    vd_error!("invalid VDI chunk size");
                    return;
                }
                let end = VDI_CHUNK_HDR_SIZE + chunk_size;
                if reassembly_buf.len() < end {
                    break;
                }
                let message = match read_u32_le(&reassembly_buf, 0) {
                    VDP_CLIENT_PORT => &mut client,
                    VDP_SERVER_PORT => &mut server,
                    _ => {
                        reassembly_buf.drain(..end);
                        continue;
                    }
                };
                message.extend_from_slice(&reassembly_buf[VDI_CHUNK_HDR_SIZE..end]);
                reassembly_buf.drain(..end);
                while message.len() >= VD_AGENT_MSG_HDR_SIZE {
                    let msg_size = read_u32_le(message, 16) as usize;
                    if read_u32_le(message, 0) != VD_AGENT_PROTOCOL
                        || msg_size > 4 * 1024 * 1024 + 8
                    {
                        vd_error!("invalid VDAgent message header");
                        return;
                    }
                    let end = VD_AGENT_MSG_HDR_SIZE + msg_size;
                    if message.len() < end {
                        break;
                    }
                    handle_agent_message(
                        fd,
                        comp_chan,
                        read_u32_le(message, 4),
                        &message[VD_AGENT_MSG_HDR_SIZE..end],
                        &mut clipboard,
                        &mut last_pointer,
                    );
                    message.drain(..end);
                }
            }
        }

        // ── Poll compositor clipboard for changes → notify host ──────────
        let now = anyos_std::sys::uptime_ms();
        if now.wrapping_sub(last_clipboard_check) >= cfg.clipboard_poll_ms {
            last_clipboard_check = now;

            let clip_len = get_compositor_clipboard(comp_chan, reply_chan, sub_id, &mut clip_buf);
            if clip_len > 0 && clip_len <= clipboard.limit {
                let clip_data = &clip_buf[..clip_len];
                if clip_data != clipboard.last.as_slice() && core::str::from_utf8(clip_data).is_ok()
                {
                    clipboard.last.clear();
                    clipboard.last.extend_from_slice(clip_data);
                    vd_debug!(
                        "local clipboard changed ({} bytes) -> host",
                        clip_data.len()
                    );
                    clipboard.advertised = true;
                    clipboard.send(fd, VD_AGENT_CLIPBOARD_GRAB, &[]);
                }
            }
        }

        // Sleep briefly to avoid busy-spinning.
        process::sleep(cfg.idle_sleep_ms);
    }
}
