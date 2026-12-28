//! The time of day in the world. It follows from the uptime, the length of
//! a day and where the day began, so nothing has to be counted on.
//! Rules, campaign, server and picture all ask here; no drawing.

use core::sync::atomic::{AtomicU32, Ordering};

/// Full day cycle duration in milliseconds (10 minutes).
const DAY_CYCLE_MS: u32 = 10 * 60 * 1000;
/// Length of a day, shorter in demonstrations.
static DAY_LENGTH_MS: AtomicU32 = AtomicU32::new(DAY_CYCLE_MS);
/// Phase of the day at `uptime` zero, as a part of 65536.
static DAY_START: AtomicU32 = AtomicU32::new(65536 / 8);

/// Let a day take `seconds` and begin now, at `hour`.
pub fn set_day(seconds: u32, hour: f32) {
    let length = seconds.clamp(10, 86400) * 1000;
    DAY_LENGTH_MS.store(length, Ordering::Relaxed);
    let passed = (anyos_std::sys::uptime_ms() % length) as f32 / length as f32;
    let start = (hour / 24.0 + 1.75 - passed) * 65536.0;
    DAY_START.store(start as u32 % 65536, Ordering::Relaxed);
}
/// Change the length of a day and stay at the present hour.
pub fn set_day_length(seconds: u32) {
    if DAY_LENGTH_MS.load(Ordering::Relaxed) != seconds * 1000 {
        let now = day_phase(anyos_std::sys::uptime_ms());
        set_day(seconds, now * 24.0 + 6.0);
    }
}
/// Hour of the day in the world, 0 to 24.
pub fn hour(now_ms: u32) -> f32 {
    (day_phase(now_ms) * 24.0 + 6.0) % 24.0
}

/// How much of the day has passed since six in the morning, 0 to 1.
pub fn day_phase(now_ms: u32) -> f32 {
    // Start near midmorning so new sessions have enough sunlight.
    let length = DAY_LENGTH_MS.load(Ordering::Relaxed);
    let start = DAY_START.load(Ordering::Relaxed) as f32 / 65536.0;
    let phase = (now_ms % length) as f32 / length as f32 + start;
    if phase >= 1.0 { phase - 1.0 } else { phase }
}
