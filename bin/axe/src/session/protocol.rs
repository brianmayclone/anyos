//! The records that the window and the app exchange, as in runtime/native/protocol.h.
use anyos_std::String;

pub(crate) const MAX_MESSAGE: usize = 1 << 20;

pub(crate) mod event {
    pub const POINTER: i32 = 1;
    pub const KEY: i32 = 2;
    pub const RESIZE: i32 = 3;
    pub const CLOSE: i32 = 4;
    pub const FOCUS: i32 = 5;
    pub const SCROLL: i32 = 6;
    pub const BACK: i32 = 7;
    pub const TEXT: i32 = 8;
    pub const CLIP: i32 = 9;
    pub const NETWORK: i32 = 10;
    pub const FILE: i32 = 11;
    pub const ANSWER: i32 = 12;
    pub const SOUND: i32 = 13;
    pub const NEARBY: i32 = 14;
    pub const PICTURE: i32 = 15;
    pub const OPEN: i32 = 16;
    pub const MESSAGES: i32 = 17;
    pub const NOTICE: i32 = 18;
    pub const FRAME_DONE: i32 = 100;
}

pub(crate) mod message {
    pub const FRAME: u32 = 1;
    pub const TITLE: u32 = 2;
    pub const TOAST: u32 = 3;
    pub const OPEN_URL: u32 = 4;
    pub const CLIPBOARD: u32 = 5;
    pub const IME: u32 = 6;
    pub const FAILED: u32 = 8;
    /// The text of FAILED when only the web view was missing.
    pub const NO_WEB_VIEW: &str = "no web view";
    pub const ICON: u32 = 9;
    pub const SHAPE: u32 = 10;
    pub const BUFFER: u32 = 11;
    pub const PICK: u32 = 12;
    pub const OPENS: u32 = 13;
    pub const FOLDER: u32 = 15;
    pub const RECORD: u32 = 16;
    pub const NEARBY: u32 = 17;
    pub const NOTIFY: u32 = 18;
    pub const SHARED: u32 = 19;
    pub const CAMERA: u32 = 20;
    pub const WAKE: u32 = 21;
    /// What the app keeps awake, 1 display and 2 computer.
    pub const AWAKE: u32 = 22;
    /// Comes with a connection for the files of one process, see own.rs.
    pub const FILES: u32 = 23;
    /// The app has a text to show and waits for the service, see texts.rs.
    pub const WEB_TEXT: u32 = 24;
}

pub(crate) fn word(data: &[u8], index: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(index * 4..index * 4 + 4)?.try_into().ok()?))
}

/// One line without control characters.
pub(crate) fn text(data: &[u8], limit: usize) -> String {
    String::from_utf8_lossy(data).chars().map(|c| if c.is_control() { ' ' } else { c }).take(limit).collect()
}
