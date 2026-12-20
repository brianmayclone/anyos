//! Input device settings (mouse, …) backed by confd.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static PROFILE_ACTIVE: AtomicBool = AtomicBool::new(false);

fn read_i64(key: &str) -> Option<i64> {
    if PROFILE_ACTIVE.load(Ordering::Relaxed) {
        if let Some(value) = libconf_schema::mouse_profile("compositor").read_i64(key) {
            return Some(value);
        }
    }
    super::file::read_i64(&alloc::format!("input/{}", key))
}

fn write_i64(key: &str, value: i64) -> bool {
    libconf_schema::mouse_profile("compositor").write_i64(key, value).is_ok()
}

// ── natural_scroll (Phase 1: active) ────────────────────────────────────────

/// Cached natural-scroll flag. Refreshed by `refresh_input_settings()`
/// (on session and preference changes) and read in the hot
/// `handle_scroll` path. AtomicBool keeps the read lock-free.
static NATURAL_SCROLL: AtomicBool = AtomicBool::new(false);

/// Cached left-handed flag. Read in `handle_mouse_button` to swap
/// primary (LEFT, bit 0) and secondary (RIGHT, bit 1).
static LEFT_HANDED: AtomicBool = AtomicBool::new(false);

/// Cached pointer-speed percentage (25..400, 100 = unchanged). Read in
/// the relative-mouse hot path to scale dx/dy.
static POINTER_SPEED_PCT: AtomicU32 = AtomicU32::new(100);

/// Cached cursor-size index (0=small, 1=medium, 2=large). Read by the
/// cursor-render path to pick scale factor.
static CURSOR_SIZE_IDX: AtomicU32 = AtomicU32::new(1);

pub fn read_natural_scroll() -> bool {
    read_i64("natural_scroll")
        .map(|v| v != 0)
        .unwrap_or(false)
}

pub fn save_natural_scroll(enabled: bool) {
    let _ = write_i64("natural_scroll", if enabled { 1 } else { 0 });
    NATURAL_SCROLL.store(enabled, Ordering::Relaxed);
}

/// Hot-path read used by `handle_scroll`. Lock-free.
pub fn natural_scroll_enabled() -> bool {
    NATURAL_SCROLL.load(Ordering::Relaxed)
}

// ── left_handed (Phase 1: active) ───────────────────────────────────────────

pub fn read_left_handed() -> bool {
    read_i64("left_handed")
        .map(|v| v != 0)
        .unwrap_or(false)
}

pub fn save_left_handed(enabled: bool) {
    let _ = write_i64("left_handed", if enabled { 1 } else { 0 });
    LEFT_HANDED.store(enabled, Ordering::Relaxed);
}

/// Hot-path read used by the button-dispatch pipeline. Lock-free.
pub fn left_handed_enabled() -> bool {
    LEFT_HANDED.load(Ordering::Relaxed)
}

const DOUBLE_CLICK_MIN: i64 = 100;
const DOUBLE_CLICK_MAX: i64 = 1000;
const DOUBLE_CLICK_DEFAULT: i64 = 400;
static DOUBLE_CLICK_MS: AtomicU32 = AtomicU32::new(DOUBLE_CLICK_DEFAULT as u32);

pub fn double_click_ms() -> u32 {
    DOUBLE_CLICK_MS.load(Ordering::Relaxed)
}

pub fn read_double_click_ms() -> u32 {
    let raw = read_i64("double_click_ms").unwrap_or(DOUBLE_CLICK_DEFAULT);
    raw.clamp(DOUBLE_CLICK_MIN, DOUBLE_CLICK_MAX) as u32
}

pub fn save_double_click_ms(value: u32) {
    let clamped = (value as i64).clamp(DOUBLE_CLICK_MIN, DOUBLE_CLICK_MAX);
    if write_i64("double_click_ms", clamped) {
        DOUBLE_CLICK_MS.store(clamped as u32, Ordering::Relaxed);
    }
}

const POINTER_SPEED_MIN: i64 = 25;
const POINTER_SPEED_MAX: i64 = 400;
const POINTER_SPEED_DEFAULT: i64 = 100;

pub fn read_pointer_speed() -> u32 {
    let raw = read_i64("pointer_speed").unwrap_or(POINTER_SPEED_DEFAULT);
    raw.clamp(POINTER_SPEED_MIN, POINTER_SPEED_MAX) as u32
}

pub fn save_pointer_speed(percent: u32) {
    let clamped = (percent as i64).clamp(POINTER_SPEED_MIN, POINTER_SPEED_MAX);
    let _ = write_i64("pointer_speed", clamped);
    POINTER_SPEED_PCT.store(clamped as u32, Ordering::Relaxed);
}

/// Hot-path read used by the relative-mouse scaling helper. Lock-free.
pub fn pointer_speed_percent() -> u32 {
    POINTER_SPEED_PCT.load(Ordering::Relaxed)
}

const CURSOR_SIZE_MIN: i64 = 0;
const CURSOR_SIZE_MAX: i64 = 2;

pub fn read_cursor_size() -> u32 {
    let raw = read_i64("cursor_size").unwrap_or(1);
    raw.clamp(CURSOR_SIZE_MIN, CURSOR_SIZE_MAX) as u32
}

pub fn save_cursor_size(idx: u32) {
    let clamped = (idx as i64).clamp(CURSOR_SIZE_MIN, CURSOR_SIZE_MAX);
    let _ = write_i64("cursor_size", clamped);
    CURSOR_SIZE_IDX.store(clamped as u32, Ordering::Relaxed);
}

/// Hot-path read used by the cursor-render path. Lock-free.
/// Returns the configured size index: 0 = small, 1 = medium, 2 = large.
pub fn cursor_size_index() -> u32 {
    CURSOR_SIZE_IDX.load(Ordering::Relaxed)
}

/// Cursor scale factor as a percentage. 0 = 75%, 1 = 100%, 2 = 150%.
pub fn cursor_scale_percent() -> u32 {
    match cursor_size_index() {
        0 => 75,
        2 => 150,
        _ => 100,
    }
}

// ── Bulk refresh ────────────────────────────────────────────────────────────

/// Re-read all input settings from confd into the cached cells.
/// Called outside the desktop lock on login and on Settings notifications.
pub fn refresh_input_settings() {
    NATURAL_SCROLL.store(read_natural_scroll(), Ordering::Relaxed);
    LEFT_HANDED.store(read_left_handed(), Ordering::Relaxed);
    POINTER_SPEED_PCT.store(read_pointer_speed(), Ordering::Relaxed);
    CURSOR_SIZE_IDX.store(read_cursor_size(), Ordering::Relaxed);
    DOUBLE_CLICK_MS.store(read_double_click_ms(), Ordering::Relaxed);
}

/// Keep the login screen independent of the last session's button mapping.
pub fn select_input_profile(active: bool) {
    PROFILE_ACTIVE.store(active, Ordering::Relaxed);
    refresh_input_settings();
}
