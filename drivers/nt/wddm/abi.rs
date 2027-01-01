// SPDX-License-Identifier: MIT
//! Layouts of the display driver interface for x64, from Microsoft's
//! documentation of dispmprt.h. The offsets that the open driver viogpudo
//! uses were compared with its compiled code. Works on plain bytes, so the
//! same code runs in host tests.

/// What anyOS claims to be: WDDM 2.7 of build 19041, as `memory::BUILD`
pub const INTERFACE: u32 = 0xc004;

/// Request for the registration function of a display-only driver
pub const REGISTER_DISPLAY_ONLY: u32 = 0x23_0043;

/// The same for a driver with 3D: the first number up to Windows 7, the
/// second one since. Open source rebuilds of the driver kit's part agree on it.
pub const REGISTER_FULL: [u32; 2] = [0x23_003f, 0x23_0047];

/// NVIDIA's driver asks for this first. What it means is not proven. It may be
/// the query for features before the registration, which came after the
/// Windows version that drivers see, so it gets a no.
pub const FEATURES: u32 = 0x23_004f;

/// `KMDDOD_INITIALIZATION_DATA`: a version, then 41 functions
pub const DISPLAY_ONLY_ENTRIES: usize = 41;

/// Places in that table
pub mod ddi {
    pub const ADD: usize = 0;
    pub const START: usize = 1;
    pub const STOP: usize = 2;
    pub const REMOVE: usize = 3;
    pub const INTERRUPT: usize = 5;
    pub const DPC: usize = 6;
    pub const CHILD_RELATIONS: usize = 7;
    pub const CHILD_STATUS: usize = 8;
    pub const DEVICE_DESCRIPTOR: usize = 9;
    pub const UNLOAD: usize = 13;
    pub const ADAPTER_INFO: usize = 16;
    pub const VIDPN_SUPPORTED: usize = 22;
    pub const VIDPN_MODALITY: usize = 24;
    pub const VIDPN_VISIBILITY: usize = 25;
    pub const VIDPN_COMMIT: usize = 26;
    pub const PRESENT: usize = 31;
    pub const STOP_AND_RELEASE: usize = 32;
    /// Without these a display-only driver cannot show a picture.
    pub const REQUIRED: [usize; 13] = [
        ADD, START, STOP, REMOVE, INTERRUPT, DPC, CHILD_RELATIONS, CHILD_STATUS, ADAPTER_INFO,
        VIDPN_SUPPORTED, VIDPN_MODALITY, VIDPN_COMMIT, PRESENT,
    ];
}

/// Interface versions of Microsoft's d3dukmdt.h up to the one offered here
const VERSIONS: [u32; 14] = [
    0x1052, 0x1053, 0x2005, 0x300e, 0x4002, 0x4003, 0x5023, 0x6003, 0x6010, 0x6011, 0x700a, 0x8001, 0x9006, 0xa00b,
];
const NEWER: [u32; 2] = [0xb004, INTERFACE];

/// Functions of a display-only driver. `code` tells whether an address lies in
/// executable memory of the driver.
pub fn display_only(
    version: u32,
    table: &[u64; DISPLAY_ONLY_ENTRIES],
    code: impl Fn(u64) -> bool,
) -> Result<(), &'static str> {
    // A display-only driver exists since Windows 8.
    if version < 0x300e || !(VERSIONS.contains(&version) || NEWER.contains(&version)) {
        return Err("unknown interface version");
    }
    if ddi::REQUIRED.iter().any(|i| table[*i] == 0) {
        return Err("a required function is missing");
    }
    if table.iter().any(|f| *f != 0 && !code(*f)) {
        return Err("a function lies outside the driver");
    }
    Ok(())
}

/// `DXGKRNL_INTERFACE`: size, version, handle, then the functions
pub mod interface {
    pub const HANDLE: usize = 0x08;
    pub const FUNCTIONS: usize = 0x10;
    pub const ENTRIES: usize = 70;
    pub const BYTES: usize = FUNCTIONS + ENTRIES * 8;
    pub const EVAL_ACPI_METHOD: usize = 0;
    pub const GET_DEVICE_INFORMATION: usize = 1;
    pub const INDICATE_CHILD_STATUS: usize = 2;
    pub const MAP_MEMORY: usize = 3;
    pub const QUEUE_DPC: usize = 4;
    pub const READ_DEVICE_SPACE: usize = 6;
    pub const SYNCHRONIZE: usize = 7;
    pub const UNMAP_MEMORY: usize = 8;
    pub const WRITE_DEVICE_SPACE: usize = 9;
    pub const NOTIFY_INTERRUPT: usize = 14;
    pub const NOTIFY_DPC: usize = 15;
    pub const QUERY_VIDPN: usize = 16;
    pub const QUERY_MONITOR: usize = 17;
    pub const ACQUIRE_POST_DISPLAY: usize = 25;
    // See services.rs
    pub const QUERY_SERVICES: usize = 5;
    pub const IS_DEVICE_PRESENT: usize = 10;
    pub const LOG_EVENT: usize = 19;
    /// Active, idle, latency, residency, and the ends of both transitions
    pub const POWER: [usize; 6] = [23, 24, 27, 28, 29, 30];
    pub const POWER_REQUEST: usize = 26;
    pub const OVERLAY_OFF: usize = 37;
    pub const CONNECTOR_CHANGE: usize = 40;
    pub const ACQUIRE_POST_DISPLAY_2: usize = 42;
    /// End of content protection, frame buffer of the firmware, state of
    /// protected sessions, diagnosis, form of the mouse pointer: only notices
    pub const NOTICES: [usize; 5] = [36, 41, 43, 54, 58];
    pub const NEW_PIECE: usize = 44;
    pub const FREE_PIECE: usize = 45;
    pub const NEW_PAGES: usize = 46;
    pub const FREE_PAGES: usize = 47;
    pub const MAP_FOR_CARD: usize = 52;
    pub const UNMAP_FOR_CARD: usize = 53;
    pub const IS_FEATURE_ENABLED: usize = 56;
    // For drivers with 3D, see requests.rs
    pub const GET_HANDLE_DATA: usize = 11;
    pub const NEW_ALLOCATION: usize = 21;
    pub const END_ALLOCATION: usize = 22;
    pub const MAP_ALLOCATION: usize = 31;
    pub const UPDATE_ALLOCATION: usize = 32;
    pub const RESERVE_RANGE: usize = 33;
    pub const ACQUIRE_HANDLE_DATA: usize = 34;
    pub const RELEASE_HANDLE_DATA: usize = 35;
}

/// `DXGK_CHILD_DESCRIPTOR`: kind, connector, orientation, television,
/// detection, ACPI number, number
pub const CHILD: usize = 28;
pub const VIDEO_OUTPUT: u32 = 1;
/// `DXGK_CHILD_STATUS` for a connection
pub const STATUS_CONNECTION: u32 = 1;

/// Colour of the test picture at a place: blue, green, red
pub fn test_point(x: u32, y: u32) -> u32 {
    x & 255 | (y & 255) << 8 | ((x ^ y) & 255) << 16
}
/// How far the second test picture is moved to the left. No point keeps its colour,
/// so a picture of an earlier start cannot pass for it.
pub const MOVED: u32 = 64;

/// Order for one start: place, device, subsystem, revision, SHA-256 of the
/// driver file. Written as `bb:dd.f vvvv:dddd ssss:vvvv rr hash`, then `look`
/// for a start that only asks the driver about its card and gives it no work.
/// `trace` gives it work and names all calls, `live` is for the running system,
/// `second` shows the other test picture, and `first` the usual one. Both need a monitor
/// and ask longer for it. They may follow `live`, and `first` may also follow `trace`.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    pub place: (u8, u8, u8),
    pub device: (u16, u16),
    /// Subsystem and its vendor
    pub subsystem: (u16, u16),
    pub revision: u8,
    pub hash: [u8; 32],
    pub look: bool,
    /// Name all calls of the driver. `look` does that too.
    pub trace: bool,
    /// For the running system. The next start of the computer ignores it.
    pub live: bool,
    /// A monitor is needed for the usual test picture.
    pub first: bool,
    /// The same for the moved one
    pub second: bool,
    /// No test picture, also with a monitor: the driver is not asked about modes.
    pub none: bool,
}

/// Whether this kernel starts drivers of such a card at all. It is the last word on
/// every start, however it was asked for. The makers are the same ones as in
/// `attempts::rule` of libwindrivers.
pub fn may_start(vendor: u16) -> bool {
    matches!(vendor, 0x10de | 0x1002 | 0x8086 | 0x1234 | 0x1414 | 0x15ad | 0x1af4 | 0x1b36 | 0x80ee)
}

/// So long may a large card take until its first picture. NVIDIA's driver needs 15 to 17
/// seconds until its card is started.
pub const FIRST_MS: u32 = if cfg!(feature = "display-stages-test") { 180_000 } else { 30_000 };
/// The same for a card of this maker. Those of virtual machines are there at once.
pub fn first_picture(vendor: u16) -> u32 {
    if matches!(vendor, 0x10de | 0x1002 | 0x8086) { FIRST_MS } else { 6_000 }
}

pub fn order(text: &str) -> Option<Order> {
    fn hex(text: &str, digits: usize) -> Option<u32> {
        let valid = text.len() == digits && text.bytes().all(|b| b.is_ascii_hexdigit());
        valid.then(|| u32::from_str_radix(text, 16).ok()).flatten()
    }
    fn pair(text: &str) -> Option<(u16, u16)> {
        let (a, b) = text.split_once(':')?;
        Some((hex(a, 4)? as u16, hex(b, 4)? as u16))
    }
    let mut words = text.split_ascii_whitespace();
    let (bus, rest) = words.next()?.split_once(':')?;
    let (device, function) = rest.split_once('.')?;
    let place = (hex(bus, 2)? as u8, hex(device, 2)? as u8, hex(function, 1)? as u8);
    if place.1 > 31 || place.2 > 7 {
        return None;
    }
    let (device, subsystem) = (pair(words.next()?)?, pair(words.next()?)?);
    let revision = hex(words.next()?, 2)? as u8;
    let digits = words.next()?;
    if digits.len() != 64 || !digits.is_ascii() {
        return None;
    }
    let (mut how, mut picture) = (words.next(), words.next());
    if picture.is_none() && matches!(how, Some("first" | "second" | "none")) {
        (how, picture) = (None, how);
    }
    let (look, trace, live) = match how {
        None => (false, false, false),
        Some("look") if picture.is_none() => (true, true, false),
        Some("trace") if picture != Some("second") => (false, true, false),
        Some("live") => (false, false, true),
        _ => return None,
    };
    let (first, second, none) = match picture {
        None => (false, false, false),
        Some("first") => (true, false, false),
        Some("second") => (false, true, false),
        Some("none") => (false, false, true),
        _ => return None,
    };
    if words.next().is_some() {
        return None;
    }
    let mut hash = [0; 32];
    for (i, byte) in hash.iter_mut().enumerate() {
        *byte = hex(&digits[i * 2..i * 2 + 2], 2)? as u8;
    }
    Some(Order { place, device, subsystem, revision, hash, look, trace, live, first, second, none })
}
