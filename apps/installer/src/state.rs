//! Shared installer state: global app struct, atomic worker flags.

use crate::target::DiskEntry;
use anyos_std::{String, Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use libanyui_client as ui;

// ── Worker thread atomics ──────────────────────────────────────────────────

pub const LANG_CODES: [&str; 5] = ["en", "de", "fr", "it", "gsw"];
pub static LANGUAGE: AtomicU32 = AtomicU32::new(0);

pub static WORKER_ACTIVE: AtomicBool = AtomicBool::new(false);
pub static WORKER_DONE: AtomicBool = AtomicBool::new(false);
pub static WORKER_ERROR: AtomicBool = AtomicBool::new(false);
pub static WORKER_PROGRESS: AtomicU32 = AtomicU32::new(0);
// Published once by the UI before the worker starts. The worker rechecks
// the full device identity and layout before performing the first write.
pub static mut REVIEWED_TARGET: Option<DiskEntry> = None;

/// Offer directory enrollment after a fresh install, never during an upgrade.
pub static DIRECTORY_SETUP: AtomicBool = AtomicBool::new(false);

// Only the phase label is marshaled. The main thread owns progress,
// final state, navigation and window lifetime.
pub static mut PHASE_LABEL_ID: u32 = 0;
pub static INSTALL_START_MS: AtomicU32 = AtomicU32::new(0);

// One worker appends complete lines. The UI only reads the published prefix.
// The complete log is also streamed to disk after the target is mounted.
static LOG: [AtomicU8; 65536] = [const { AtomicU8::new(0) }; 65536];
static LOG_LEN: AtomicU32 = AtomicU32::new(0);

pub fn append_log(line: &str) {
    let start = LOG_LEN.load(Ordering::Relaxed) as usize;
    let end = start + line.len();
    if end >= LOG.len() {
        return;
    }
    for (byte, ch) in LOG[start..end].iter().zip(line.bytes()) {
        byte.store(ch, Ordering::Relaxed);
    }
    LOG[end].store(b'\n', Ordering::Relaxed);
    LOG_LEN.store((end + 1) as u32, Ordering::Release);
}

pub fn read_log(text: &mut String) -> bool {
    let end = LOG_LEN.load(Ordering::Acquire) as usize;
    if end <= text.len() {
        return false;
    }
    let bytes: Vec<_> = LOG[text.len()..end]
        .iter()
        .map(|b| b.load(Ordering::Relaxed))
        .collect();
    if let Ok(chunk) = core::str::from_utf8(&bytes) {
        text.push_str(chunk);
        return true;
    }
    false
}

// Password chosen on the password page (worker reads after install starts)
pub static mut ROOT_PASSWORD: [u8; 128] = [0u8; 128];
pub static ROOT_PASSWORD_LEN: AtomicU32 = AtomicU32::new(0);

// ── Constants ──────────────────────────────────────────────────────────────

pub const SECTOR_SIZE: u32 = 512;
pub const PARTITION_START: u32 = 128;
pub const FS_TYPE_EXFAT: u32 = 7;

pub const WIN_W: u32 = 760;
pub const WIN_H: u32 = 494;
pub const SIDE: u32 = 198;
pub const BODY: u32 = WIN_W - SIDE;
pub const INSET: i32 = 36;
pub const INNER: u32 = BODY - 2 * INSET as u32;
pub const ROWS: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Welcome,
    License,
    Destination,
    Account,
    Review,
    Install,
    Choice,
}

pub struct Row {
    pub card: ui::View,
    pub drive: ui::ImageView,
    pub name: ui::Label,
    pub detail: ui::Label,
    pub size: ui::Label,
    pub mark: ui::ImageView,
}

pub struct InstallerApp {
    pub win: ui::Window,
    pub keyboard: ui::DropDown,
    pub captions: Vec<(ui::Label, &'static str)>,
    pub upgrade_mode: bool,
    pub has_upgrades: bool,
    pub pages: [ui::View; 7],
    pub steps: Vec<(ui::ImageView, ui::Label, ui::ImageView)>,
    pub rows: Vec<Row>,
    pub prev: ui::Button,
    pub more: ui::Button,
    pub page_offset: usize,
    pub position: ui::Label,
    pub disk_hint: ui::Label,
    pub directory: ui::Checkbox,
    pub pw_field1: ui::TextField,
    pub pw_field2: ui::TextField,
    pub pw_error_label: ui::Label,
    pub destination_title: ui::Label,
    pub review_title: ui::Label,
    pub review_drive: ui::ImageView,
    pub review_name: ui::Label,
    pub review_detail: ui::Label,
    pub review_action: ui::Label,
    pub review_hint: ui::Label,
    pub confirm: ui::Checkbox,
    /// For all licenses together
    pub accept: ui::Checkbox,
    pub progress_bar: ui::ProgressBar,
    pub phase_label: ui::Label,
    pub status_label: ui::Label,
    pub install_title: ui::Label,
    pub install_logo: ui::ImageView,
    pub install_icon: ui::ImageView,
    pub install_detail: ui::Label,
    pub advanced: ui::Button,
    pub editing: bool,
    pub back: ui::Button,
    pub next: ui::Button,
    pub show_log: ui::Button,
    pub disks: Vec<DiskEntry>,
    /// Drives that already hold anyOS.
    pub installed: Vec<crate::describe::Found>,
    pub selected_disk: Option<usize>,
    pub page: Page,
    pub estimate: crate::progress::Estimate,
    pub timer_id: u32,
    pub license_accepted: bool,
    pub device_pid: Option<u32>,
    pub startup_log: String,
    pub log_text: String,
    pub log_win: Option<ui::Window>,
    pub log_textarea: Option<ui::TextArea>,
}

static mut APP: Option<InstallerApp> = None;

pub fn app() -> &'static mut InstallerApp {
    unsafe { APP.as_mut().unwrap() }
}

pub fn set_app(a: InstallerApp) {
    unsafe {
        APP = Some(a);
    }
}

pub fn store_root_password(pw: &str) {
    let len = pw.len().min(127);
    unsafe {
        ROOT_PASSWORD[..len].copy_from_slice(&pw.as_bytes()[..len]);
    }
    ROOT_PASSWORD_LEN.store(len as u32, Ordering::Release);
}

pub fn read_root_password() -> &'static str {
    let len = ROOT_PASSWORD_LEN.load(Ordering::Acquire) as usize;
    unsafe { core::str::from_utf8(&ROOT_PASSWORD[..len]).unwrap_or("") }
}
