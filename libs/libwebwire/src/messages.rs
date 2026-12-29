//! What the two sides tell each other.
use crate::fields::{Broken, Field, Reader};
use crate::Frame;
use alloc::{string::String, vec::Vec};

macro_rules! structure {
    ($(#[$about:meta])* $name:ident { $($(#[$field_about:meta])* $field:ident: $kind:ty,)* }) => {
        $(#[$about])*
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct $name { $($(#[$field_about])* pub $field: $kind,)* }

        impl Field for $name {
            fn write(&self, _out: &mut Vec<u8>) {
                $(self.$field.write(_out);)*
            }
            fn read(_from: &mut Reader) -> Result<Self, Broken> {
                Ok(Self { $($field: Field::read(_from)?,)* })
            }
        }
    };
}

/// One enumeration per direction, so that no side can mistake its own
/// messages for those of the other.
macro_rules! messages {
    ($(#[$about:meta])* $all:ident { $($(#[$one_about:meta])* $number:literal $name:ident { $($(#[$field_about:meta])* $field:ident: $kind:ty,)* })* }) => {
        $(structure! { $(#[$one_about])* $name { $($(#[$field_about])* $field: $kind,)* } })*

        $(#[$about])*
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub enum $all { $($name($name),)* }

        $(impl From<$name> for $all {
            fn from(message: $name) -> Self {
                Self::$name(message)
            }
        })*

        impl $all {
            /// Names and numbers of all kinds.
            pub const KINDS: &'static [(&'static str, u16)] = &[$((stringify!($name), $number),)*];

            pub fn frame(&self, view: u32, task: u32, flags: u16) -> Frame {
                let mut content = Vec::new();
                let kind = match self {
                    $(Self::$name(message) => { message.write(&mut content); $number })*
                };
                Frame { kind, flags, view, task, content }
            }

            /// None for a kind that this version does not know. More content
            /// than expected is fine: a newer version may add to the end.
            pub fn read(frame: &Frame) -> Result<Option<Self>, Broken> {
                let mut from = Reader(&frame.content);
                Ok(Some(match frame.kind {
                    $($number => Self::$name(Field::read(&mut from)?),)*
                    _ => return Ok(None),
                }))
            }
        }
    };
}

structure! {
    /// In pixels of the picture.
    Rect { x: u32, y: u32, width: u32, height: u32, }
}

messages! {
    /// From the program to the service.
    Request {
        1 Hello { version: u32, }
        2 Open {
            width: u32,
            height: u32,
            /// Pixels per point, in thousandths.
            scale: u32,
            /// Behind the page: alpha, red, green, blue.
            background: u32,
        }
        3 Close {}
        4 LoadText {
            text: String,
            /// Relative addresses begin here.
            base: String,
            mime: String,
        }
        5 Resize { width: u32, height: u32, scale: u32, }
        6 Pointer {
            /// 0 moves, 1 goes down, 2 goes up, 3 leaves.
            action: u32,
            /// As in the web: 0 left, 1 middle, 2 right.
            button: u32,
            /// In thousandths of a point.
            x: i32,
            y: i32,
            time: u32,
        }
        7 Scroll {
            x: i32,
            y: i32,
            /// By this much instead of to this place.
            relative: bool,
        }
        /// A program, not a function. Its last value is the answer.
        8 RunScript { source: String, }
        /// The program has read this picture, it can be drawn again.
        9 PictureRead { memory: u32, number: u32, }
        /// Same fields as LoadText. Older services must not run this as LoadText.
        10 LoadStatic { text: String, base: String, mime: String, }
        /// Ask for navigation proposals. This never grants network access.
        11 WatchNavigation { enabled: bool, }
    }
}

messages! {
    /// From the service to the program.
    Report {
        1 Welcome { version: u32, }
        2 State {
            address: String,
            title: String,
            /// In thousandths. 1000 is complete.
            progress: u32,
            back: bool,
            forward: bool,
            scroll_x: i32,
            scroll_y: i32,
            content_width: u32,
            content_height: u32,
        }
        /// Another memory for pictures of the page, instead of the one before.
        /// One zero byte follows this message, and its descriptor with it.
        /// The size of the memory never changes.
        3 Memory {
            memory: u32,
            width: u32,
            height: u32,
            /// Bytes from one row to the next.
            stride: u32,
            /// Pictures, one after the other.
            count: u32,
        }
        /// Pixels are 0xAARRGGBB.
        4 Picture { memory: u32, number: u32, changed: Vec<Rect>, }
        /// Answers `RunScript`. Without an error, `json` is the value.
        5 ScriptResult { json: String, error: String, }
        /// Answers a task that this version cannot do.
        6 Unsupported {}
        /// An untrusted destination. The current page stays in place.
        7 Navigation { address: String, replace: bool, }
    }
}
