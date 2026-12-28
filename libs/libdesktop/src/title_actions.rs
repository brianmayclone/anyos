//! Window decoration commands shared by AnyUI and the compositor.
//! No pointers, Rust enums, or client pixels cross the process boundary.
use core::sync::atomic::{AtomicU32, Ordering};

pub const CMD_SET_TITLE_ACTIONS: u32 = 0x1039;
pub const EVT_TITLE_ACTION: u32 = 0x3012;
pub const MAX_ACTIONS: usize = 8;

/// One native title bar command. IDs are nonzero and unique within a window.
/// Icons are outline system icon names. The hint is localized by the app.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TitleAction {
    pub id: u32,
    enabled: u32,
    icon: [u8; 40],
    hint: [u8; 80],
}

impl TitleAction {
    pub fn new(id: u32, icon: &str, hint: &str) -> Self {
        let mut a = Self {
            id,
            enabled: 1,
            icon: [0; 40],
            hint: [0; 80],
        };
        if icon.len() <= a.icon.len() {
            a.icon[..icon.len()].copy_from_slice(icon.as_bytes());
        }
        let mut n = hint.len().min(a.hint.len());
        while !hint.is_char_boundary(n) {
            n -= 1;
        }
        a.hint[..n].copy_from_slice(&hint.as_bytes()[..n]);
        a
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled as u32;
        self
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled == 1
    }

    fn text(s: &[u8]) -> &str {
        core::str::from_utf8(s.split(|b| *b == 0).next().unwrap_or_default()).unwrap_or("")
    }
    pub fn icon(&self) -> &str {
        Self::text(&self.icon)
    }
    pub fn hint(&self) -> &str {
        Self::text(&self.hint)
    }
}

pub fn valid(actions: &[TitleAction]) -> bool {
    actions.len() <= MAX_ACTIONS
        && actions.iter().enumerate().all(|(i, a)| {
            a.id != 0
                && a.enabled <= 1
                && !a.icon().is_empty()
                && a.icon()
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                && !actions[..i].iter().any(|b| b.id == a.id)
        })
}

// One lazy, reusable mapping per decorated client window. A newer publication
// supersedes a queued update. Never wait for the other process or retry a torn
// read. The newer publication comes with its own event.
const WORDS: usize = core::mem::size_of::<TitleAction>() / 4;
const _: () = assert!(WORDS == 32);
#[repr(C)]
pub struct ActionPage {
    generation: AtomicU32,
    count: AtomicU32,
    data: [[AtomicU32; WORDS]; MAX_ACTIONS],
}

impl ActionPage {
    pub fn publish(&self, generation: u32, actions: &[TitleAction]) {
        // The release/acquire fence pair also covers a reader that sees
        // a new payload word while checking a previous generation.
        self.generation.store(0, Ordering::Relaxed);
        core::sync::atomic::fence(Ordering::Release);
        for (row, a) in self.data.iter().zip(actions) {
            // TitleAction contains only integers and byte arrays with no padding.
            let words: [u32; WORDS] = unsafe { core::mem::transmute(*a) };
            for (dst, word) in row.iter().zip(words) {
                dst.store(word, Ordering::Relaxed);
            }
        }
        self.count.store(actions.len() as u32, Ordering::Relaxed);
        self.generation.store(generation, Ordering::Release);
    }

    pub fn snapshot(&self, generation: u32) -> Option<alloc::vec::Vec<TitleAction>> {
        if generation == 0 || self.generation.load(Ordering::Acquire) != generation {
            return None;
        }
        let count = self.count.load(Ordering::Relaxed) as usize;
        let mut actions = alloc::vec::Vec::with_capacity(count.min(MAX_ACTIONS));
        for row in self.data.get(..count)? {
            let words: [u32; WORDS] = core::array::from_fn(|i| row[i].load(Ordering::Relaxed));
            actions.push(unsafe { core::mem::transmute::<[u32; WORDS], TitleAction>(words) });
        }
        core::sync::atomic::fence(Ordering::Acquire);
        (self.generation.load(Ordering::Relaxed) == generation && valid(&actions))
            .then_some(actions)
    }
}
