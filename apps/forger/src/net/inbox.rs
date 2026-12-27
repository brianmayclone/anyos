//! The letter box of a running server: a file its owner writes orders into.
//! A thread of its own looks after it, as the disk may be slow.

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering::*};

use anyos_std::process::{sleep, Thread};

use super::keys;
use super::orders::{read, Order};

const FILE: &str = "server.do";

/// Text on its way from the thread to the server.
struct Tray {
    full: AtomicBool,
    /// Belongs to the server while `full`, else to the thread.
    text: UnsafeCell<String>,
}

unsafe impl Sync for Tray {}

static TRAY: Tray = Tray { full: AtomicBool::new(false), text: UnsafeCell::new(String::new()) };

fn watch() {
    loop {
        sleep(1000);
        let text = keys::read(FILE).unwrap_or_default();
        // An order that cannot be taken out would come again and again.
        if text.trim().is_empty() || TRAY.full.load(Acquire) || !keys::keep(FILE, "") {
            continue;
        }
        unsafe { *TRAY.text.get() = text };
        TRAY.full.store(true, Release);
    }
}

/// The open box. Its thread ends with the program.
pub struct Inbox(());

impl Inbox {
    pub fn open() -> Option<Self> {
        // Orders to an earlier server are none of ours.
        keys::keep(FILE, "");
        let thread = Thread::spawn_with_stack(watch, 128 * 1024, "forger-orders").ok()?;
        // Dropping the handle would wait for a thread that never ends, and
        // the server would stay with its port.
        core::mem::forget(thread);
        Some(Self(()))
    }

    pub fn orders(&self) -> Vec<Order> {
        if !TRAY.full.load(Acquire) {
            return Vec::new();
        }
        let text = core::mem::take(unsafe { &mut *TRAY.text.get() });
        TRAY.full.store(false, Release);
        text.lines().filter_map(read).collect()
    }
}

/// Put an order into the box. True if a server took it.
pub fn post(order: &str) -> Result<bool, ()> {
    if !keys::keep(FILE, &alloc::format!("{}\n", order)) {
        return Err(());
    }
    for _ in 0..60 {
        sleep(100);
        if keys::read(FILE).is_some_and(|text| text.trim().is_empty()) {
            return Ok(true);
        }
    }
    keys::keep(FILE, "");
    Ok(false)
}
