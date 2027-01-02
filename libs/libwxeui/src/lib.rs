//! Shared WXE ABI. The kernel handles Win64 arguments and process ownership,
//! the window host handles compositor objects and input. Only numbers and
//! pixels cross this boundary, never host handles or pointers.
#![no_std]
pub mod change;
pub mod fixed_colors;
pub mod mnemonic;
use core::sync::atomic::{AtomicU32, AtomicU64, AtomicU8, Ordering};

pub const REGISTER: u32 = 0x0110;
pub const CREATE_A: u32 = 0x0111;
pub const CONTROL_LIMIT: u32 = 128;
pub const CREATE_W: u32 = 0x0112;
pub const GET_MESSAGE: u32 = 0x0113;
pub const PROCEDURE: u32 = 0x0114;
pub const BLIT: u32 = 0x0115;
pub const QUIT: u32 = 0x0116;
pub const SHOW: u32 = 0x0117;
pub const GET_DC: u32 = 0x0118;
pub const DESTROY: u32 = 0x0119;
pub const METRICS: u32 = 0x011a;
pub const REGISTER_W: u32 = 0x011b;
pub const CREATE_PROC: u32 = 0x011c;
pub const GET_RECT: u32 = 0x011d;
pub const GET_WINDOW_RECT: u32 = 0x011e;
pub const LOAD_STRING_W: u32 = 0x011f;
pub const SET_TEXT_W: u32 = 0x0120;
pub const SET_TEXT_A: u32 = 0x0121;
pub const GET_TEXT_W: u32 = 0x0122;
pub const GET_TEXT_A: u32 = 0x0123;
pub const TEXT_LENGTH_W: u32 = 0x0124;
pub const TEXT_LENGTH_A: u32 = 0x0125;
pub const SET_FOCUS: u32 = 0x0126;
pub const GET_DLG_ITEM: u32 = 0x0127;
pub const SET_POS: u32 = 0x0128;
pub const MOVE_WINDOW: u32 = 0x0129;
pub const SEND_W: u32 = 0x012a;
pub const SEND_A: u32 = 0x012b;
pub const GET_PARENT: u32 = 0x012c;
pub const GET_WINDOW: u32 = 0x012d;
pub const TRANSLATE: u32 = 0x012e;
pub const IS_VISIBLE: u32 = 0x0130;
pub const LOAD_ACCEL_W: u32 = 0x0131;
pub const TRANSLATE_ACCEL: u32 = 0x0132;
pub const STREAM_IN: u32 = 0x0133;
pub const STREAM_OUT: u32 = 0x0134;
pub const EDIT_LOAD_FAILED: u32 = 0x0135;
pub const OPEN_FILE_W: u32 = 0x0136;
pub const SAVE_FILE_W: u32 = 0x0137;
/// The text of OPEN_FILE_W and SAVE_FILE_W: the fields of an anyUI file panel,
/// which are flags, folder, file name, title, label of the button, extensions,
/// drive C, file types (label, DIALOG_LABEL, extensions with commas, each type
/// ending with DIALOG_NEXT) and the number of the first type.
/// The answer has one path or, with DIALOG_MANY, several, then DIALOG_FIELD and
/// the number of the chosen type or 0.
pub const DIALOG_FIELD: char = '\x1f';
pub const DIALOG_NEXT: char = '\x1e';
pub const DIALOG_LABEL: char = '\x1d';
pub const DIALOG_FILES: u32 = 1;
pub const DIALOG_FOLDERS: u32 = 2;
pub const DIALOG_MANY: u32 = 4;
pub const DIALOG_HIDDEN: u32 = 16;
/// A name without an extension gets that of the chosen type.
pub const DIALOG_COMPLETE: u32 = 64;
/// OPENFILENAME.lStructSize of a private request for a folder.
pub const FOLDER_REQUEST: u32 = 0x4657_5845;
pub const DIALOG_ERROR: u32 = 0x0138;
pub const MESSAGE_BOX_INDIRECT_W: u32 = 0x0139;
pub const INVALIDATE: u32 = 0x013a;
pub const KEY_STATE: u32 = 0x013b;
pub const CURSOR_POS: u32 = 0x013c;
pub const SCREEN_TO_CLIENT: u32 = 0x013d;
pub const SYSTEM_DPI: u32 = 0x013e;
pub const WINDOW_DPI: u32 = 0x013f;
pub const DPI_METRICS: u32 = 0x0140;
pub const SET_DPI_AWARE: u32 = 0x0141;
pub const SET_DPI_CONTEXT: u32 = 0x0142;
pub const IS_DPI_AWARE: u32 = 0x0143;
pub const DISPLAY_CAPS: u32 = 0x0144;
/// Private DISPLAY_CAPS queries, packed as width | height << 16.
/// CAP_MODE takes a mode index, or CAP_MODE_NATIVE for the desktop size.
/// CAP_SET_MODE takes a packed mode for this process, zero to restore.
pub const CAP_MODE: u32 = 0x10000;
pub const CAP_SET_MODE: u32 = 0x10001;
pub const CAP_MODE_NATIVE: u32 = 0xffff_ffff;
/// CAP_CARD names the graphics card on the PCI bus. The value selects the
/// answer: 0 vendor | device << 16, 1 the same of the board, 2 the revision.
pub const CAP_CARD: u32 = 0x10002;
pub const REGISTER_CLIPBOARD_FORMAT_W: u32 = 0x0145;
pub const CLIPBOARD_FORMAT_NAME_W: u32 = 0x0146;
pub const ENABLE_WINDOW: u32 = 0x0147;
pub const IS_ENABLED: u32 = 0x0148;
pub const FONT_SIZE: u32 = 0x0149;
pub const UNREGISTER_A: u32 = 0x014a;
pub const UNREGISTER_W: u32 = 0x014b;
pub const TRY_MESSAGE: u32 = 0x014c;
pub const WINDOW_OWNER: u32 = 0x014d;
pub const WINDOW_ICON: u32 = 0x014e;
pub const WINDOW_CLASS_ATOM: u32 = 0x014f;
pub const WINDOW_CURSOR: u32 = 0x0150;
pub const BRING_TO_TOP: u32 = 0x0151;
/// args: format, font size, rect width/height, first scanline, row count.
/// Reply: measured width, height, bottom offset and a bounded coverage mask.
pub const DRAW_TEXT: u32 = 0x0152;
/// A separate command queue for native status icons, including HWND_MESSAGE.
pub const NOTIFY_ICON: u32 = 0x0153;
pub const PRIMARY_INSETS: u32 = 0x0154;
pub const NEXT_DLG_TAB: u32 = 0x0155;
pub const GET_FOCUS: u32 = 0x0156;
pub const SYSTEM_COLOR: u32 = 0x0157;
pub const ALLOW_FOREGROUND: u32 = 0x0158;
pub const SESSION_REGISTER: u32 = 0x0159;
pub const SESSION_UNREGISTER: u32 = 0x015a;
pub const SESSION_REGISTER_EX: u32 = 0x015b;
pub const SESSION_UNREGISTER_EX: u32 = 0x015c;
pub const LOOKUP_CLASS_W: u32 = 0x015d;
pub const POINTER_REGISTER: u32 = 0x015e;
pub const GPU_FILL: u32 = 0x015f;
/// Top-down BGRA rows from a private owner-draw DC. Arguments: width, height,
/// first scanline, row count. The receiving control owns its pixel store.
pub const CONTROL_PIXELS: u32 = 0x0160;
pub const TOP_WINDOW: u32 = 0x0161;
pub const RELATED_WINDOW: u32 = 0x0162;
pub const GET_FOREGROUND: u32 = 0x0163;
pub const ASYNC_KEY_STATE: u32 = 0x0164;
pub const CLIENT_TO_SCREEN: u32 = 0x0165;
pub const WINDOW_REGION: u32 = 0x0166;
pub const FIND_WINDOW_W: u32 = 0x0167;
pub const FIND_WINDOW_A: u32 = 0x0168;
pub const THREAD_DPI_CONTEXT: u32 = 0x0169;
pub const SET_THREAD_DPI_CONTEXT: u32 = 0x016a;
pub const WINDOW_DPI_CONTEXT: u32 = 0x016b;
pub const VALIDATE_RECT: u32 = 0x016c;
/// Window owner progress. Args are TBPFLAG and thousandths. A flag of
/// 0xffffffff updates the value while preserving paused or error states.
pub const WINDOW_PROGRESS: u32 = 0x016d;
/// Snapshot the client update region or mark its queued WM_PAINT delivered.
pub const UPDATE_REGION: u32 = 0x016e;
pub const FIND_WINDOW_EX_W: u32 = 0x016f;
pub const FIND_WINDOW_EX_A: u32 = 0x0170;
pub const POINTER_DEVICES: u32 = 0x0171;
pub const CLIPBOARD_LISTEN: u32 = 0x0172;
pub const CLIPBOARD_UNLISTEN: u32 = 0x0173;
pub const CLIPBOARD_SEQUENCE: u32 = 0x0174;
pub const REPARENT_CHILD: u32 = 0x0175;
// 0x0176 was MapVirtualKey, now in libs/libwxecore/win32/key_map.c.
pub const VIRGL_OPEN: u32 = 0x0177;
pub const CLIENT_FRAME: u32 = 0x0178;
pub const VENUS_CAPS: u32 = 0x0179;
pub const VENUS_OPEN: u32 = 0x017a;
pub const VENUS_VERSION: u32 = 0x017b;
pub const VENUS_DEVICES: u32 = 0x017c;
pub const VENUS_TEST_QUEUE: u32 = 0x017d;
pub const VENUS_MAP: u32 = 0x017e;
pub const VENUS_CONTROL: u32 = 0x017f;
pub const VENUS_MEMORY: u32 = 0x0180;
pub const VENUS_EXPORT: u32 = 0x0181;
pub const VENUS_IMPORT: u32 = 0x0182;
pub const VENUS_SEMAPHORE: u32 = 0x0183;
pub const CHILD_LAYER: u32 = 0x0184;
pub const CHILD_SPRITES: u32 = 0x0185;
/// Synchronous SVG rasterization on the calling thread's UI host.
pub const SVG_RENDER: u32 = 0x0186;
/// Per-instance Venus transport. Arguments 1..3 retain the operation's
/// normal signature. Argument 4 identifies the renderer, 5 the operation.
pub const VENUS_INSTANCE: u32 = 0x0187;
/// Subscribe with cursor zero, then fetch one native USB change at a time.
/// The return value is the next cursor. A zero return denotes an error.
pub const DEVICE_CHANGE: u32 = 0x0188;
/// The menu of a window for the menu bar of the desktop: size and bytes in
/// the format of `MenuBarBuilder`, size 0 removes it.
pub const WINDOW_MENU: u32 = 0x0189;
/// Like BLIT, for a window whose pixels carry their own opacity (straight
/// alpha). From then on BLIT no longer changes the window.
pub const LAYER_PIXELS: u32 = 0x018a;
/// The style (low half) and extended style of a top-level window changed.
/// Computes the frame again and keeps the outer bounds.
pub const WINDOW_STYLE: u32 = 0x018b;
/// Text of the anyOS clipboard: direction, UTF-16 buffer and its units.
pub const CLIPBOARD_TEXT: u32 = 0x018c;
/// Owner (0, window handle) or lock (1, 0 or 1) of a top-level window.
pub const WINDOW_RELATION: u32 = 0x018d;
pub const LAST_SERVICE: u32 = WINDOW_RELATION;
/// One parent index, size and offset pairs (absolute and relative), opacity
/// and an optional solid ARGB brush. All coordinates use IEEE-754 binary32.
pub const SPRITE_BYTES: usize = 44;
pub const SPRITE_LIMIT: usize = 256;
pub const TRAY_PACKET_BYTES: usize = 1960;
pub const TRAY_RELEASE_WINDOW: u32 = 6;
pub mod clipboard;
pub mod display;
pub mod virgl;
pub const WM_CHAR: u32 = 0x102;
pub const WM_CLOSE: u32 = 0x10;
/// Marks a WM_CLOSE that comes from the close button.
pub const SC_CLOSE: u32 = 0xf060;
pub const WM_PAINT: u32 = 15;
pub const WM_ACTIVATE: u32 = 0x06;
pub const WM_SHOWWINDOW: u32 = 0x18;
pub const WS_VISIBLE: u32 = 0x10000000;
pub const WM_KEYDOWN: u32 = 0x100;
pub const WM_KEYUP: u32 = 0x101;
pub const WM_SYSKEYDOWN: u32 = 0x104;
pub const WM_SYSKEYUP: u32 = 0x105;
pub const WM_SYSCHAR: u32 = 0x106;
pub const WM_MOUSEMOVE: u32 = 0x200;
pub const WM_LBUTTONDOWN: u32 = 0x201;
pub const WM_LBUTTONUP: u32 = 0x202;
pub const WM_RBUTTONDOWN: u32 = 0x204;
pub const WM_RBUTTONUP: u32 = 0x205;
pub const WM_MBUTTONDOWN: u32 = 0x207;
pub const WM_MBUTTONUP: u32 = 0x208;
/// The host sends client coordinates. The kernel converts them to screen.
pub const WM_MOUSEWHEEL: u32 = 0x20a;
pub const WM_COMMAND: u32 = 0x111;
pub const WM_SIZE: u32 = 5;
/// Native client-area resize. Consume inside the Windows service before
/// delivering WM_SIZE so redraws and GetClientRect see the new dimensions.
pub const NATIVE_RESIZE: u32 = 0x10001;
pub const WS_THICKFRAME: u32 = 0x40000;
pub const WS_MAXIMIZEBOX: u32 = 0x10000;
pub const CREATE_CONTROL: u32 = 1;
// CREATE_CONTROL packs the class, common flags and class-specific style
// bits in the first command word. The other five words hold ID and bounds.
pub const CHILD_TABSTOP: u32 = 1 << 8;
pub const CHILD_DISABLED: u32 = 1 << 9;
pub const CHILD_HIDDEN: u32 = 1 << 10;
pub const CHILD_GROUP: u32 = 1 << 11;
pub const CONTROL_KIND: u32 = 2;
pub const COMBO_PARAM: u32 = 7;
pub const SHOW_DIALOG: u32 = 8;
pub const DIALOG_PENDING: u32 = u32::MAX;

pub const EDIT: u32 = 1;
pub const BUTTON: u32 = 2;
pub const STATIC: u32 = 3;
pub const COMBO: u32 = 6;
pub const RICHEDIT: u32 = 7;
pub const PROGRESS: u32 = 8;
pub const SYSLINK: u32 = 9;
pub const CUSTOM_CHILD: u32 = 10;
pub const TAB_CONTROL: u32 = 11;
pub const TOOLTIP: u32 = 12;
pub const CB_ADDSTRING: u32 = 0x143;
pub const CB_DELETESTRING: u32 = 0x144;
pub const CB_GETCOUNT: u32 = 0x146;
pub const CB_GETCURSEL: u32 = 0x147;
pub const CB_GETLBTEXT: u32 = 0x148;
pub const CB_GETLBTEXTLEN: u32 = 0x149;
pub const CB_INSERTSTRING: u32 = 0x14a;
pub const CB_RESETCONTENT: u32 = 0x14b;
pub const CB_FINDSTRING: u32 = 0x14c;
pub const CB_SELECTSTRING: u32 = 0x14d;
pub const CB_SETCURSEL: u32 = 0x14e;
pub const CB_GETITEMDATA: u32 = 0x150;
pub const CB_SETITEMDATA: u32 = 0x151;
pub const CB_FINDSTRINGEXACT: u32 = 0x158;
pub const TTM_ADDTOOLA: u32 = 0x404;
pub const TTM_DELTOOLA: u32 = 0x405;
pub const TTM_UPDATETIPTEXTA: u32 = 0x40c;
pub const TTM_GETTOOLCOUNT: u32 = 0x40d;
pub const TTM_ADDTOOLW: u32 = 0x432;
pub const TTM_DELTOOLW: u32 = 0x433;
pub const TTM_UPDATETIPTEXTW: u32 = 0x439;
pub const TCM_GETITEMCOUNT: u32 = 0x1304;
pub const TCM_GETITEMA: u32 = 0x1305;
pub const TCM_SETITEMA: u32 = 0x1306;
pub const TCM_INSERTITEMA: u32 = 0x1307;
pub const TCM_DELETEITEM: u32 = 0x1308;
pub const TCM_DELETEALLITEMS: u32 = 0x1309;
pub const TCM_GETITEMRECT: u32 = 0x130a;
pub const TCM_ADJUSTRECT: u32 = 0x1328;
pub const TCM_GETCURSEL: u32 = 0x130b;
pub const TCM_SETCURSEL: u32 = 0x130c;
pub const TCM_GETROWCOUNT: u32 = 0x132c;
pub const TCM_GETITEMW: u32 = 0x133c;
pub const TCM_SETITEMW: u32 = 0x133d;
pub const TCM_INSERTITEMW: u32 = 0x133e;
pub const WM_NOTIFY: u32 = 0x4e;
/// The user gave the keys to the native control in lParam.
pub const WM_SETFOCUS: u32 = 7;
pub const LM_GETIDEALHEIGHT: u32 = 0x701;
pub const LM_SETITEM: u32 = 0x702;
pub const LM_GETITEM: u32 = 0x703;
pub const LINK_ID_BYTES: usize = 48 * 2;
pub const LINK_TEXT_BYTES: usize = LINK_ID_BYTES + 2084 * 2;
/// Long enough for a license in many languages.
pub const TEXT_CAP: usize = 256 * 1024;
pub const PIXELS: usize = 4096 + TEXT_CAP;

/// One request at a time from the owning PE thread. The host writes the
/// result and clears op with release ordering, after consuming the input.
/// No length, handle or index from a shared page is trusted.
#[repr(C)]
pub struct Command {
    pub op: AtomicU32,
    pub target: AtomicU32,
    pub args: [AtomicU32; 6],
    pub result: AtomicU32,
    len: AtomicU32,
    text: [AtomicU8; TEXT_CAP],
}

impl Command {
    pub fn args(&self) -> [u32; 6] {
        core::array::from_fn(|i| self.args[i].load(Ordering::Relaxed))
    }

    pub fn set_args(&self, args: &[u32]) {
        for (attr, n) in self.args.iter().zip(args) {
            attr.store(*n, Ordering::Relaxed);
        }
    }

    pub fn set_text(&self, text: &str) -> bool {
        self.set_bytes(text.as_bytes())
    }

    pub fn set_bytes(&self, text: &[u8]) -> bool {
        if text.len() > TEXT_CAP {
            return false;
        }
        for (b, value) in self.text.iter().zip(text.iter().copied()) {
            b.store(value, Ordering::Relaxed);
        }
        self.len.store(text.len() as u32, Ordering::Relaxed);
        true
    }

    pub fn read_text<'a>(&self, buf: &'a mut [u8]) -> Option<&'a str> {
        core::str::from_utf8(self.read_bytes(buf)?).ok()
    }

    pub fn read_bytes<'a>(&self, buf: &'a mut [u8]) -> Option<&'a [u8]> {
        let n = self.len.load(Ordering::Relaxed) as usize;
        if n > self.text.len() || n > buf.len() {
            return None;
        }
        for (b, value) in buf[..n].iter_mut().zip(&self.text) {
            *b = value.load(Ordering::Relaxed);
        }
        Some(&buf[..n])
    }
}

const CAPACITY: u32 = 128;

pub const SYSTEM_COLOR_COUNT: usize = 31;

// State of a child window for all threads of the program
const CHILD_KNOWN: u8 = 1;
const CHILD_VISIBLE: u8 = 2;
const CHILD_DISABLED_NOW: u8 = 4;
const CHILD_EXACT: u8 = 8;
const CHILD_COVERED: u8 = 16; // a window around it is hidden

#[repr(C)]
pub struct SystemColors {
    /// Zero while uninitialized, one for dark, two for light.
    pub mode: AtomicU32,
    pub values: [AtomicU32; SYSTEM_COLOR_COUNT],
}

#[repr(C)]
struct Event {
    message: AtomicU32,
    wparam: AtomicU32,
    lparam: AtomicU32,
}

/// Single producer (native input loop), single consumer (Windows UI thread).
/// Frames are transferred in the other direction, one at a time.
#[repr(C)]
pub struct Surface {
    pub command: Command,
    pub frame_ready: AtomicU32,
    pub closed: AtomicU32,
    write: AtomicU32,
    read: AtomicU32,
    queue: [Event; CAPACITY as usize],
    pub dialog_result: AtomicU32,
    /// At least one native edit control rejected a document. The owner
    /// may have ignored the failing Win32 return value.
    pub incomplete_edit: AtomicU32,
    /// Scale of Win32 coordinates relative to the AnyUI logical window.
    /// Zero in older hosts, 100 for DPI-virtualized programs.
    pub coordinate_scale: AtomicU32,
    /// Per-process range allocated by the Windows UI service.
    pub control_base: AtomicU32,
    /// Only a tray host routes events to several HWNDs on a single queue.
    targets: [AtomicU32; CAPACITY as usize],
    pub palette: SystemColors,
    /// CreateWindowEx style, with WS_VISIBLE updated by ShowWindow/SetWindowPos.
    pub window_style: AtomicU32,
    /// Signed x/y in Win32 desktop coordinates. Never expose the compositor's
    /// temporary off-screen location while hidden.
    pub window_position: AtomicU64,
    pub move_pending: AtomicU32,
    /// Written by the native window host on compositor focus transitions.
    pub foreground: AtomicU32,
    pub keys: AsyncKeys,
    /// Appended for compatibility with existing surfaces (zero means unowned).
    pub window_ex_style: AtomicU32,
    pub window_owned: AtomicU32,
    /// Mode selected by the process, width | height << 16, or zero.
    pub display_mode: AtomicU32,
    /// Host advertises support for publishing frames to registered children
    /// on the root pixel buffer, independently of synchronous UI commands.
    pub frame_protocol: AtomicU32,
    pub frame_child: AtomicU32,
    pub frame_size: AtomicU32,
    // Zero for an older host or an unused slot. The native host is the
    // only writer, including rebar-driven visibility changes.
    children: [AtomicU8; CONTROL_LIMIT as usize],
    // Root-relative coordinates. Zero means the host must resolve the
    // geometry again (including on older hosts). Publish all four values
    // as one snapshot so a concurrent resize cannot tear a rectangle.
    child_rects: [AtomicU64; CONTROL_LIMIT as usize],
    /// 0 native, 1 awaiting WM_NCCALCSIZE, otherwise a full-client
    /// width and height packed as two unsigned 16-bit integers.
    pub client_frame: AtomicU32,
    /// One-shot Win32 show request, consumed by the native window host.
    pub show_request: AtomicU32,
    /// Height reserved by the client for a system menu and caption buttons.
    pub caption_height: AtomicU32,
    // Appended snapshots. Each value carries the full child handle in its
    // upper half. Zero (including an older host) always takes the IPC path.
    root_item: AtomicU64,
    progress_pos: AtomicU64,
    // Queue position at which the program last chose the client size.
    // Zero in older hosts, where every native resize stays current.
    placed: AtomicU32,
    /// Nonzero while the window lives inside a window of another process.
    /// The kernel keeps the relation, the compositor asks it for the place.
    pub embedded: AtomicU32,
    /// The child that is there in place of its hidden top-level window.
    pub lent: AtomicU32,
    /// The compositor shows the window maximized.
    pub maximized: AtomicU32,
    /// The program supplies the opacity of each pixel, see LAYER_PIXELS.
    pub layered: AtomicU32,
    /// The last call that showed the window asked not to activate it.
    pub passive: AtomicU32,
    /// Native host of the window that owns this one, or zero.
    pub owner_host: AtomicU32,
    /// Size of the root picture that the pixel buffer holds, or zero after a
    /// child used the buffer. Only the kernel compares with it.
    pub frame_base: AtomicU32,
    /// Changed part of a FRAME_ROOT, see `change::unpack`. The buffer always
    /// holds the whole picture for a host that missed the one before.
    pub frame_area: AtomicU64,
    /// Rows of the child picture that the buffer holds, first | number << 16.
    /// A child larger than the buffer sends its picture in several parts.
    pub frame_rows: AtomicU32,
    /// What SetLayeredWindowAttributes asked for the whole window: 1 a
    /// transparent color, 2 one opacity, which is in the second byte.
    /// Zero shows the picture as it is.
    pub layer_mode: AtomicU32,
    /// The transparent color as 0xRRGGBB.
    pub layer_key: AtomicU32,
    /// The window of a service: it is there for its program, but never on the
    /// desktop of the user.
    pub background: AtomicU32,
}
const _: () = assert!(core::mem::size_of::<Surface>() <= PIXELS);
pub const FRAME_ROOT: u32 = 1;
pub const FRAME_WRITING: u32 = 2;
pub const FRAME_CHILD: u32 = 3;
/// Like FRAME_CHILD, for pixels with premultiplied opacity.
pub const FRAME_CHILD_ALPHA: u32 = 4;

const WS_EX_TOOLWINDOW: u32 = 0x80;
pub const WS_CAPTION: u32 = 0x00c0_0000;

/// Popups and tool windows often paint their own frame. Keep the system
/// title bar when explicitly requested, including captioned tool palettes.
pub fn borderless_window(style: u32, extended: u32) -> bool {
    const WS_POPUP: u32 = 0x80000000;
    style & WS_CAPTION != WS_CAPTION
        && (style & WS_POPUP != 0 || extended & WS_EX_TOOLWINDOW != 0)
}

#[test]
fn popup_and_tool_frames_follow_the_requested_caption() {
    assert!(borderless_window(0, 0x84));
    assert!(borderless_window(WS_VISIBLE, 0x80));
    assert!(borderless_window(0x80000000, 0));
    assert!(!borderless_window(0x80c00000, 0));
    assert!(!borderless_window(0x00c00000, 0x80));
    assert!(!borderless_window(0, 0));
}

/// A visible owned window needs an explicit taskbar entry request.
/// Tool palettes stay out of the task switcher even while visible.
pub fn task_visible(style: u32, extended: u32, owned: bool) -> bool {
    const WS_EX_APPWINDOW: u32 = 0x40000;
    style & WS_VISIBLE != 0
        && extended & WS_EX_TOOLWINDOW == 0
        && (!owned || extended & WS_EX_APPWINDOW != 0)
}

#[test]
fn task_visibility_follows_show_owner_and_tool_style() {
    assert!(!task_visible(0, 0x40000, false));
    assert!(task_visible(WS_VISIBLE, 0, false));
    assert!(!task_visible(WS_VISIBLE, 0, true));
    assert!(task_visible(WS_VISIBLE, 0x40001, true));
    assert!(!task_visible(WS_VISIBLE, 0x80, false));
}

/// Some clients measure their controls after CreateWindowEx and set a
/// missing extent later. Reserve space only along an initially empty axis.
/// The host and the PE service derive this limit independently from launch
/// dimensions, never from a guest-writable command.
pub fn window_capacity(w: u32, h: u32) -> Option<usize> {
    surface_size(if w == 0 { 2048 } else { w }, if h == 0 { 2048 } else { h })
}

pub fn surface_size(w: u32, h: u32) -> Option<usize> {
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return None;
    }
    Some(PIXELS + (w * h * 4) as usize)
}

/// Rows of a child picture that fit into the buffer of its root at once. Both
/// endpoints use their own mapping capacity, never a guest-reported limit.
pub fn child_frame_rows(w: u32, h: u32, capacity: usize) -> Option<u32> {
    surface_size(w, h)?;
    let rows = (capacity.checked_sub(PIXELS)? / (w as usize * 4)).min(h as usize) as u32;
    (rows != 0).then_some(rows)
}

#[test]
fn child_frames_of_every_size_fit_in_parts() {
    let full = surface_size(1920, 1080).unwrap();
    assert_eq!(child_frame_rows(1920, 920, full), Some(920));
    assert_eq!(child_frame_rows(1920, 1080, full), Some(1080));
    assert_eq!(child_frame_rows(1920, 1080, full - 1), Some(1079));
    assert_eq!(child_frame_rows(1024, 4096, full), Some(2025));
    assert_eq!(child_frame_rows(4096, 4096, PIXELS + 4096 * 4), Some(1));
    assert_eq!(child_frame_rows(4096, 4096, PIXELS + 4096 * 4 - 1), None);
    assert_eq!(child_frame_rows(4097, 1, full), None);
    assert_eq!(child_frame_rows(0, 1080, full), None);
    assert_eq!(child_frame_rows(u32::MAX, u32::MAX, usize::MAX), None);
    assert_eq!(child_frame_rows(1, 1, 0), None);
}

/// Only updated by the native host of this surface. A single atomic byte
/// keeps the held bit and the consumable press edge consistent on release.
#[repr(transparent)]
pub struct AsyncKeys([AtomicU8; 256]);

impl AsyncKeys {
    pub fn update(&self, vk: u32, down: bool) {
        let Some(key) = self.0.get(vk as usize) else { return };
        if down {
            key.fetch_update(Ordering::AcqRel, Ordering::Acquire, |v|
                (v & 2 == 0).then_some(3)).ok();
        } else {
            key.fetch_and(1, Ordering::AcqRel);
        }
    }

    pub fn take(&self, vk: u32) -> u16 {
        let Some(key) = self.0.get(vk as usize) else { return 0 };
        let bits = key.fetch_and(2, Ordering::AcqRel) as u16;
        ((bits & 2) << 14) | (bits & 1)
    }

    pub fn clear(&self) {
        for key in &self.0 {
            key.store(0, Ordering::Release);
        }
    }
}

#[cfg(test)]
#[test]
fn asynchronous_state_consumes_only_press_edges() {
    let keys = AsyncKeys(core::array::from_fn(|_| AtomicU8::new(0)));
    keys.update(65, true);
    assert_eq!(keys.take(65), 0x8001);
    keys.update(65, true);
    assert_eq!(keys.take(65), 0x8000);
    keys.update(65, false);
    assert_eq!(keys.take(65), 0);
    keys.update(1, true);
    keys.update(1, false);
    assert_eq!(keys.take(1), 1);
    keys.update(255, true);
    keys.clear();
    assert_eq!(keys.take(255), 0);
    assert_eq!(keys.take(256), 0);
}

#[test]
fn repeated_dialog_commands_require_exact_host_confirmations() {
    let s: Surface = unsafe { core::mem::zeroed() };
    let get = |parent, id| s.repeated_control_reply(44, 512, parent, GET_DLG_ITEM, [id, 0, 0]);
    let set = |child, value| s.repeated_control_reply(44, 512, child, SEND_W, [0x402, value, 0]);
    assert_eq!(get(44, 0), None);
    assert_eq!(set(512, 0), None);
    s.publish_root_item(1002, 513);
    s.publish_progress_pos(513, 25);
    assert_eq!(get(44, 1002), Some(513));
    assert_eq!(get(513, 1002), None);
    assert_eq!(get(44, (1 << 32) + 1002), None);
    assert_eq!(set(513, 25), Some(25));
    assert_eq!(set(513, 26), None);
    assert_eq!(set(514, 25), None);
    assert_eq!(set(513, (1 << 32) + 25), None);
    assert_eq!(s.repeated_control_reply(44, 512, 513, SEND_A, [0x402, 25, 1]), None);
    s.command.op.store(DESTROY, Ordering::Release);
    assert_eq!(get(44, 1002), None);
    s.command.op.store(0, Ordering::Release);
    s.closed.store(1, Ordering::Release);
    assert_eq!(set(513, 25), None);
}

#[test]
fn dialog_mutation_invalidates_even_if_the_child_handle_is_reused() {
    let s: Surface = unsafe { core::mem::zeroed() };
    let get = || s.repeated_control_reply(44, 512, 44, GET_DLG_ITEM, [1002, 0, 0]);
    let same = || s.repeated_control_reply(44, 512, 513, SEND_A, [0x402, 25, 0]);
    for (op, msg) in [
        (CREATE_CONTROL, 0), (DESTROY, 0), (REPARENT_CHILD, 0),
        (SEND_W, 0x401), (SEND_W, 0x403), (SEND_W, 0x405), (SEND_W, 0x409),
        (u32::MAX, 0),
    ] {
        s.publish_root_item(1002, 513);
        s.publish_progress_pos(513, 25);
        s.command.set_args(&[0x402, 25, 0]);
        s.begin_control_command(SEND_W);
        s.begin_control_command(GET_DLG_ITEM);
        assert_eq!(get(), Some(513));
        assert_eq!(same(), Some(25));
        s.command.set_args(&[msg]);
        s.begin_control_command(op);
        assert_eq!(get(), None);
        assert_eq!(same(), None);
    }
    for invalid in [0, 511, 512 + CONTROL_LIMIT, u32::MAX] {
        s.publish_root_item(1002, invalid);
        assert_eq!(get(), None);
    }
}

#[test]
fn program_sizes_outdate_only_earlier_native_resizes() {
    let s: Surface = unsafe { core::mem::zeroed() };
    s.push(NATIVE_RESIZE, 0, 640 | (480 << 16));
    assert!(!s.next_precedes_placement());
    s.mark_placed();
    s.push(NATIVE_RESIZE, 0, 1024 | (768 << 16));
    assert!(s.next_precedes_placement());
    s.pop();
    assert!(!s.next_precedes_placement());
}

#[test]
fn child_bounds_preserve_signed_coordinates_and_fall_back_on_overflow() {
    // Surface is a zero-initialized shared-memory layout of integer fields.
    let s: Surface = unsafe { core::mem::zeroed() };
    s.control_base.store(512, Ordering::Release);
    assert_eq!(s.child_rect(512), None);
    s.publish_child_rect(512, -32768, 32767, 65535, 32767);
    assert_eq!(s.child_rect(512), Some([(-32768i32) as u32, 32767, 65535, 32767]));
    s.publish_child_rect(512, 32768, 0, 0, 0);
    assert_eq!(s.child_rect(512), None);
    s.publish_child_rect(512, 0, 0, 0, 0);
    assert_eq!(s.child_rect(512), Some([0; 4]));
    s.publish_visibility(512, None);
    assert_eq!(s.child_rect(512), None);
    assert_eq!(s.child_rect(511), None);
}

impl Surface {
    // The host is the sole publisher. Only a GET_DLG_ITEM / PBM_SETPOS
    // sequence can reuse a reply. All other commands, including future
    // ID changes, reparenting, range changes and destruction, break it.
    pub fn begin_control_command(&self, op: u32) {
        if op != GET_DLG_ITEM && !(op == SEND_W && self.command.args()[0] == 0x402) {
            self.root_item.store(0, Ordering::Release);
            self.progress_pos.store(0, Ordering::Release);
        }
    }

    pub fn publish_root_item(&self, id: u32, hwnd: u32) {
        self.root_item.store((u64::from(hwnd) << 32) | u64::from(id), Ordering::Release);
    }

    pub fn publish_progress_pos(&self, hwnd: u32, pos: i32) {
        self.progress_pos.store((u64::from(hwnd) << 32) | u64::from(pos as u32), Ordering::Release);
    }

    /// Called only after the normal process, window and subclass dispatch.
    /// The caller supplies the actual window handle range, never guest data.
    pub fn repeated_control_reply(
        &self, root: u32, base: u32, target: u32, op: u32, args: [u64; 3],
    ) -> Option<u64> {
        if self.command.op.load(Ordering::Acquire) != 0 || self.closed.load(Ordering::Acquire) != 0 {
            return None;
        }
        let valid = |h: u32| h != 0 && h.checked_sub(base).is_some_and(|slot| slot < CONTROL_LIMIT);
        match (op, args) {
            (GET_DLG_ITEM, [id, 0, 0]) if target == root => {
                let pair = self.root_item.load(Ordering::Acquire);
                let child = (pair >> 32) as u32;
                (valid(child) && id == u64::from(pair as u32)).then_some(u64::from(child))
            }
            (SEND_W | SEND_A, [0x402, pos, 0]) if valid(target) && pos <= u32::MAX as u64 => {
                // PBM_SETPOS returns the old position. Only an exact repeat
                // of a confirmed, clamped value can return its input here.
                let pair = self.progress_pos.load(Ordering::Acquire);
                (pair == ((u64::from(target) << 32) | pos)).then_some(pos)
            }
            _ => None,
        }
    }

    pub fn publish_child_rect(&self, hwnd: u32, x: i32, y: i32, w: u32, h: u32) {
        let slot = hwnd.wrapping_sub(self.control_base.load(Ordering::Acquire)) as usize;
        let Some(rect) = self.child_rects.get(slot) else { return };
        let value = if i16::try_from(x).is_ok() && i16::try_from(y).is_ok() && w <= 65535 && h <= 32767 {
            (1 << 63) | ((h as u64) << 48) | ((w as u64) << 32)
                | ((y as u16 as u64) << 16) | x as u16 as u64
        } else { 0 };
        rect.store(value, Ordering::Release);
    }

    pub fn child_rect(&self, hwnd: u32) -> Option<[u32; 4]> {
        let slot = hwnd.wrapping_sub(self.control_base.load(Ordering::Acquire)) as usize;
        Self::unpack_rect(self.child_rects.get(slot)?.load(Ordering::Acquire))
    }

    /// Place of a child rectangle for readers without a mapping.
    pub fn child_rect_offset(index: u32) -> usize {
        core::mem::offset_of!(Surface, child_rects) + (index % CONTROL_LIMIT) as usize * 8
    }

    /// Place of a child's state for readers without a mapping.
    pub fn child_state_offset(index: u32) -> usize {
        core::mem::offset_of!(Surface, children) + (index % CONTROL_LIMIT) as usize
    }

    /// Whether a child is visible and enabled, or `None` for no child.
    pub fn unpack_state(value: u8) -> Option<(bool, bool)> {
        (value & CHILD_KNOWN != 0).then_some((value & CHILD_VISIBLE != 0, value & CHILD_DISABLED_NOW == 0))
    }

    /// Whether a child and all windows around it inside the same host are visible.
    pub fn unpack_shown(value: u8) -> bool {
        value & (CHILD_KNOWN | CHILD_VISIBLE | CHILD_COVERED) == CHILD_KNOWN | CHILD_VISIBLE
    }

    pub fn unpack_rect(value: u64) -> Option<[u32; 4]> {
        (value >> 63 != 0).then_some([
            value as i16 as u32, (value >> 16) as i16 as u32,
            (value >> 32) as u16 as u32, (value >> 48) as u32 & 0x7fff,
        ])
    }

    pub fn publish_visibility(&self, hwnd: u32, visible: Option<bool>) {
        let slot = hwnd.wrapping_sub(self.control_base.load(Ordering::Acquire)) as usize;
        if visible.is_none() {
            if let Some(rect) = self.child_rects.get(slot) {
                rect.store(0, Ordering::Release);
            }
        }
        match visible {
            Some(visible) => self.change_child(hwnd, CHILD_KNOWN | if visible { CHILD_VISIBLE } else { 0 }, CHILD_VISIBLE),
            None => self.change_child(hwnd, 0, u8::MAX),
        }
    }

    pub fn publish_enabled(&self, hwnd: u32, enabled: bool) {
        self.change_child(hwnd, if enabled { 0 } else { CHILD_DISABLED_NOW }, CHILD_DISABLED_NOW);
    }

    /// Whether one of the windows around this child is hidden.
    pub fn publish_covered(&self, hwnd: u32, covered: bool) {
        self.change_child(hwnd, if covered { CHILD_COVERED } else { 0 }, CHILD_COVERED);
    }

    /// The place of this child only changes by order of the program, so its
    /// published rectangle is exact. Controls with a layout of their own ask.
    pub fn publish_exact(&self, hwnd: u32) {
        self.change_child(hwnd, CHILD_EXACT, 0);
    }

    // Only the host writes.
    fn change_child(&self, hwnd: u32, set: u8, clear: u8) {
        let slot = hwnd.wrapping_sub(self.control_base.load(Ordering::Acquire)) as usize;
        if let Some(value) = self.children.get(slot) {
            value.store(value.load(Ordering::Relaxed) & !clear | set, Ordering::Release);
        }
    }

    fn child_flag(&self, hwnd: u32, flag: u8) -> Option<bool> {
        let slot = hwnd.wrapping_sub(self.control_base.load(Ordering::Acquire)) as usize;
        let value = self.children.get(slot)?.load(Ordering::Acquire);
        (value & CHILD_KNOWN != 0).then_some(value & flag != 0)
    }

    pub fn child_enabled(&self, hwnd: u32) -> Option<bool> {
        self.child_flag(hwnd, CHILD_DISABLED_NOW).map(|disabled| !disabled)
    }

    pub fn child_exact(&self, hwnd: u32) -> bool {
        self.child_flag(hwnd, CHILD_EXACT) == Some(true)
    }

    pub fn child_visibility(&self, hwnd: u32) -> Option<bool> {
        self.child_flag(hwnd, CHILD_VISIBLE)
    }

    /// Changes with every event for the program.
    pub fn queued(&self) -> u32 {
        self.write.load(Ordering::Relaxed)
    }

    pub fn push(&self, message: u32, wparam: u32, lparam: u32) {
        self.push_to(0, message, wparam, lparam);
    }

    pub fn push_to(&self, target: u32, message: u32, wparam: u32, lparam: u32) {
        let p = self.write.load(Ordering::Relaxed);
        let count = p.wrapping_sub(self.read.load(Ordering::Acquire));
        // Reserve room for button-up events during a drag.
        if count >= CAPACITY || (message == WM_MOUSEMOVE && count >= CAPACITY - 4) {
            return;
        }
        let e = &self.queue[(p % CAPACITY) as usize];
        self.targets[(p % CAPACITY) as usize].store(target, Ordering::Relaxed);
        e.message.store(message, Ordering::Relaxed);
        e.wparam.store(wparam, Ordering::Relaxed);
        e.lparam.store(lparam, Ordering::Relaxed);
        self.write.store(p.wrapping_add(1), Ordering::Release);
    }
    /// Called by the host after applying a size requested by the program,
    /// before it answers the request.
    pub fn mark_placed(&self) {
        self.placed.store(self.write.load(Ordering::Relaxed), Ordering::Release);
    }

    /// Whether the next event was queued before the program chose its size.
    /// A native resize from that time no longer describes the client area.
    pub fn next_precedes_placement(&self) -> bool {
        let next = self.read.load(Ordering::Relaxed);
        (next.wrapping_sub(self.placed.load(Ordering::Acquire)) as i32) < 0
    }

    pub fn pop(&self) -> Option<(u32, u32, u32)> {
        self.pop_target().map(|(_, msg, w, l)| (msg, w, l))
    }

    pub fn pop_target(&self) -> Option<(u32, u32, u32, u32)> {
        let p = self.read.load(Ordering::Relaxed);
        if p == self.write.load(Ordering::Acquire) {
            return None;
        }
        let e = &self.queue[(p % CAPACITY) as usize];
        let result = (
            self.targets[(p % CAPACITY) as usize].load(Ordering::Relaxed),
            e.message.load(Ordering::Relaxed),
            e.wparam.load(Ordering::Relaxed),
            e.lparam.load(Ordering::Relaxed),
        );
        self.read.store(p.wrapping_add(1), Ordering::Release);
        Some(result)
    }
}

/// Whether a window at the origin fills the screen, or is larger by a few points.
/// Godot adds two, so that Windows does not hand it the screen exclusively. What is
/// over stays outside, and the program keeps the size it asked for.
pub fn fills_screen(size: (u32, u32), screen: (u32, u32)) -> bool {
    const OVER: u32 = 8;
    let side = |length: u32, whole: u32| whole != 0 && length.checked_sub(whole).is_some_and(|over| over <= OVER);
    side(size.0, screen.0) && side(size.1, screen.1)
}

#[test]
fn a_few_points_more_still_fill_the_screen() {
    let screen = (1024, 768);
    for size in [screen, (1024, 770), (1026, 768)] {
        assert!(fills_screen(size, screen));
    }
    for size in [(1024, 767), (1023, 770), (2048, 768), (0, 0)] {
        assert!(!fills_screen(size, screen));
    }
    assert!(!fills_screen((0, 0), (0, 0)));
}

/// Some games show a monitor-sized WS_POPUP directly without a later
/// SetWindowPos transition. Exclude tools, overlays, owned popups and
/// windows requesting a border, dialog frame or system menu.
pub fn desktop_popup(style: u32, extended: u32, owned: bool, position: u64,
                     size: (u32, u32), screen: (u32, u32)) -> bool {
    const WS_POPUP: u32 = 0x80000000;
    const WS_CHILD: u32 = 0x40000000;
    const WS_BORDER: u32 = 0x00800000;
    const WS_DLGFRAME: u32 = 0x00400000;
    const WS_SYSMENU: u32 = 0x00080000;
    const WS_EX_NOACTIVATE: u32 = 0x08000000;
    const WS_EX_LAYERED: u32 = 0x80000;
    !owned && position == 0 && fills_screen(size, screen)
        && style & (WS_POPUP | WS_CHILD) == WS_POPUP
        && style & (WS_BORDER | WS_DLGFRAME | WS_SYSMENU) == 0
        && extended & (WS_EX_NOACTIVATE | WS_EX_LAYERED) == 0
        && task_visible(style, extended, owned)
}

#[test]
fn desktop_popup_requires_exact_visible_root() {
    let full = (1024, 768);
    let popup = 0x80000000 | WS_VISIBLE;
    let check = |style, ex, owner, pos, size| desktop_popup(style, ex, owner, pos, size, full);
    assert!(check(popup, 0, false, 0, full));
    // A monitor-sized WS_POPUPWINDOW is still a normal window after ShowWindow.
    assert!(!check(0x90880000, 0, false, 0, full));
    for frame in [0x800000, 0x400000, 0x80000] {
        assert!(!check(popup | frame, 0, false, 0, full));
    }
    assert!(check(popup, 0, false, 0, (1024, 770))); // Godot
    assert!(!check(popup, 0, false, 1, full));
    assert!(!check(popup, 0, false, 0, (1024, 767)));
    assert!(!check(popup, 0x40000, true, 0, full));
    for ex in [0x80, 0x80000, 0x08000000] {
        assert!(!check(popup, ex, false, 0, full));
    }
    for style in [0x80000000, WS_VISIBLE, popup | 0x40000000, popup | 0xc00000] {
        assert!(!check(style, 0, false, 0, full));
    }
}
