use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use libanyui_client as ui;

pub const WIN_W: u32 = 430;
pub const WIN_H: u32 = 242;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScreenMode {
    Welcome,
    Manage,
    Confirm,
    Progress,
    Done,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Install = 1,
    Repair = 2,
    Delete = 3,
}

impl Operation {
    pub fn from_u32(value: u32) -> Self {
        match value {
            2 => Self::Repair,
            3 => Self::Delete,
            _ => Self::Install,
        }
    }
}

pub struct App {
    pub win: ui::Window,
    pub details: ui::ScrollView,
    pub icon: ui::ImageView,
    pub title: ui::Label,
    pub body: ui::Label,
    pub hint: ui::Label,
    pub status: ui::Label,
    pub bar: ui::ProgressBar,
    pub primary: ui::Button,
    pub secondary: ui::Button,
    pub remove: ui::Button,
    pub offer: bool,
    pub mode: ScreenMode,
    pub status_error: bool,
    pub installation: crate::inspect::Installation,
    pub timer_id: u32,
    pub last_seq: u32,
    pub active_operation: Operation,
}

static mut APP: Option<App> = None;

pub fn app() -> &'static mut App {
    unsafe { APP.as_mut().unwrap() }
}

pub fn set_app(app: App) {
    unsafe {
        APP = Some(app);
    }
}

pub static WORKER_ACTIVE: AtomicBool = AtomicBool::new(false);
pub static WORKER_DONE: AtomicBool = AtomicBool::new(false);
pub static WORKER_ERROR: AtomicBool = AtomicBool::new(false);
pub static WORKER_OP: AtomicU32 = AtomicU32::new(0);
pub static PROGRESS_SEQ: AtomicU32 = AtomicU32::new(0);
pub static PROGRESS_PERCENT: AtomicU32 = AtomicU32::new(0);
pub static PROGRESS_STEP: AtomicU32 = AtomicU32::new(0);
pub static PROGRESS_STEPS: AtomicU32 = AtomicU32::new(1);
pub static PROGRESS_BYTES_DONE: AtomicU32 = AtomicU32::new(0);
pub static PROGRESS_BYTES_TOTAL: AtomicU32 = AtomicU32::new(0);
pub static PROGRESS_ETA: AtomicU32 = AtomicU32::new(0);
// A single background worker publishes progress to the UI. Use atomic
// bytes for the strings too, so polling cannot race a mutable static slice.
pub struct Text<const N: usize> {
    bytes: [AtomicU8; N],
    length: AtomicU32,
}

impl<const N: usize> Text<N> {
    const fn new() -> Self {
        Self {
            bytes: [const { AtomicU8::new(0) }; N],
            length: AtomicU32::new(0),
        }
    }
    fn store(&self, s: &str) {
        let mut len = s.len().min(N);
        while !s.is_char_boundary(len) {
            len -= 1;
        }
        for (byte, value) in self.bytes.iter().zip(s.as_bytes()[..len].iter()) {
            byte.store(*value, Ordering::Relaxed);
        }
        self.length.store(len as u32, Ordering::Release);
    }
    pub fn read(&self) -> anyos_std::String {
        let n = self.length.load(Ordering::Acquire) as usize;
        let mut buf = [0; N];
        for (dst, byte) in buf[..n].iter_mut().zip(self.bytes.iter()) {
            *dst = byte.load(Ordering::Relaxed);
        }
        core::str::from_utf8(&buf[..n]).unwrap_or("").into()
    }
}

pub static PHASE: Text<128> = Text::new();
pub static DETAIL: Text<192> = Text::new();
pub static ERROR: Text<192> = Text::new();

pub fn reset_worker(op: Operation) {
    WORKER_OP.store(op as u32, Ordering::Release);
    WORKER_ACTIVE.store(true, Ordering::Release);
    WORKER_DONE.store(false, Ordering::Release);
    WORKER_ERROR.store(false, Ordering::Release);
    PROGRESS_SEQ.store(0, Ordering::Release);
    PROGRESS_PERCENT.store(0, Ordering::Release);
    PROGRESS_STEP.store(0, Ordering::Release);
    PROGRESS_STEPS.store(1, Ordering::Release);
    PROGRESS_BYTES_DONE.store(0, Ordering::Release);
    PROGRESS_BYTES_TOTAL.store(0, Ordering::Release);
    PROGRESS_ETA.store(0, Ordering::Release);
    PHASE.store("");
    DETAIL.store("");
    ERROR.store("");
}

pub fn write_progress_text(phase: &str, detail: &str) {
    PHASE.store(phase);
    DETAIL.store(detail);
}

pub fn write_error(message: &str) {
    ERROR.store(message);
}
