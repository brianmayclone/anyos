//! libanyui — Object-oriented UI framework for anyOS.
//!
//! All widgets derive from the `Control` trait (virtual base class), which
//! provides common properties and virtual methods. Concrete types
//! (Label, Button, TextField, etc.) live in `controls/`, each in its own file.
//!
//! # Architecture
//! - Global `AnyuiState` owns all controls as `Vec<Box<dyn Control>>`.
//! - Each control has an ID (`ControlId`), parent, children, and a `ControlKind`.
//! - Window management goes through libcompositor.dlib (user-space compositor),
//!   NOT kernel syscalls. Windows have shared memory (SHM) pixel surfaces.
//! - The event loop polls compositor events, dispatches via hit-testing and
//!   virtual method calls, and invokes registered callbacks.
//! - Rendering uses draw.rs (Surface-based) with librender/libfont DLLs
//!   for themed control drawing and direct SHM surface writes.
//!
//! # Event Model
//! Base events are fired for ALL controls automatically:
//! - MouseEnter / MouseLeave — hover tracking
//! - MouseDown / MouseUp — raw pointer press/release
//! - Click — synthesized from down+up on same control
//! - DoubleClick — two clicks within 400ms
//! - Focus / Blur — keyboard focus changes
//! - KeyDown, Scroll, Drag
//!
//! # Export Convention
//! All public functions are `extern "C"` with `#[no_mangle]` for use via `dl_sym()`.

#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../libcompositor/src/title_actions.rs"]
mod title_actions;
mod title_bar;

/// Debug logging macro — writes to serial via SYS_WRITE(fd=1).
#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => {{
        use core::fmt::Write;
        let mut buf = $crate::LogBuf([0u8; 256], 0);
        let _ = core::write!(&mut buf, $($arg)*);
        buf.0[buf.1.min(255)] = b'\n';
        let len = (buf.1 + 1).min(256);
        $crate::syscall::write(1, &buf.0[..len]);
    }};
}

/// Small stack buffer for log formatting.
pub struct LogBuf(pub [u8; 256], pub usize);

impl core::fmt::Write for LogBuf {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for &b in s.as_bytes() {
            if self.1 < 255 {
                self.0[self.1] = b;
                self.1 += 1;
            }
        }
        Ok(())
    }
}

pub(crate) mod accessibility;
mod compositor;
mod control;
mod controls;
mod dialogs;
pub mod dnd;
pub mod dnd_ipc;
use libpixel::dpi;
pub mod draw;
mod text_hit;
mod event_loop;
pub mod font_bitmap;
pub mod icons;
mod layout;
mod marshal;
mod modal;
mod caret;
mod motion;
mod sort_key;
mod glide;
mod popup;
mod resample;
mod popup_layout;
mod screens;
mod transition;
mod tray;
pub mod syscall;
pub mod theme;
mod timer;
mod type_ahead;
mod window_fit;
mod state;
mod exports;
mod window_room;

use control::Callback;
pub(crate) use exports::*;
pub(crate) use state::*;
