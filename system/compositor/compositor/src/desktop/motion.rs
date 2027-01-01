//! Runtime budget for optional desktop effects. Times include presentation,
//! but never the deliberate sleep between frames or idle time.
const FAST_US: u32 = 10_000;
const LIMIT_US: u32 = 16_000;

#[derive(Default)]
pub(crate) struct FrameBudget {
    good: u8,
    late: u8,
    recovering: bool,
    ready: bool,
    mode: u32,
    slow_frames: u8,
    fast_frames: u8,
    reduced: bool,
}

impl FrameBudget {
    pub fn enabled(&self) -> bool {
        self.ready && self.controls_enabled()
    }

    pub fn set_mode(&mut self, mode: u32) {
        self.mode = if mode <= 2 { mode } else { 0 };
    }

    /// Simple colour and position tweens need no GPU shader. Measure
    /// actual frame cost even on software outputs. Hysteresis keeps a
    /// single expensive redraw from changing the user's interaction.
    pub fn controls_enabled(&self) -> bool {
        match self.mode {
            1 => false,
            2 => true,
            _ => !self.reduced,
        }
    }

    pub fn sample(&mut self, gpu_us: Option<u32>, frame_ms: u32, transformed: bool) {
        let cost = frame_ms.saturating_mul(1000).max(gpu_us.unwrap_or(0));
        self.slow_frames = if cost >= 20_000 { self.slow_frames.saturating_add(1) } else { 0 };
        self.fast_frames = if cost <= 12_000 { self.fast_frames.saturating_add(1) } else { 0 };
        if self.slow_frames >= 3 {
            self.reduced = true;
        } else if self.fast_frames >= 24 {
            self.reduced = false;
        }
        if transformed && gpu_us.is_none() || cost >= 24_000 {
            self.suspend();
        } else if cost >= LIMIT_US {
            self.good = 0;
            self.late = self.late.saturating_add(1);
            if self.late >= 2 {
                self.suspend();
            }
        } else if gpu_us.is_some() {
            self.late = 0;
            if cost <= FAST_US {
                self.good = self.good.saturating_add(1);
                if self.good >= if self.recovering { 12 } else { 4 } {
                    self.ready = true;
                    self.recovering = false;
                }
            } else {
                self.good = 0;
            }
        }
    }

    pub fn suspend(&mut self) {
        self.good = 0;
        self.late = 0;
        self.recovering |= self.ready;
        self.ready = false;
    }
}

pub const ROWS: usize = 25;
pub const DURATION_MS: u32 = 208;
pub const OPEN_MS: u32 = 180;
pub const CLOSE_MS: u32 = 130;
/// Menus and lists. Nobody should have to wait for them.
pub const MENU_MS: u32 = 110;

/// Gentle at both ends
pub fn ease(t: f32) -> f32 {
    let v = t.clamp(0.0, 1.0);
    v * v * (3.0 - 2.0 * v)
}

/// Fast start, gentle stop: the window has arrived before it stops moving.
pub fn settle(progress: f32) -> f32 {
    let rest = 1.0 - progress.clamp(0.0, 1.0);
    1.0 - rest * rest * rest
}

/// Opacity and vertical distance from the resting place, `shift` pixels away
/// at the invisible end. `entering` runs towards the visible window.
pub fn fade(elapsed_ms: u32, duration_ms: u32, shift: i32, entering: bool) -> (u8, i32) {
    let t = settle(elapsed_ms as f32 / duration_ms.max(1) as f32);
    let shown = if entering { t } else { 1.0 - t };
    let away = (shift as f32 * (1.0 - shown)) as i32;
    ((shown * 255.0 + 0.5) as u8, away)
}

/// Texture strips taper towards a dock target. The lower edge pulls in
/// before the titlebar. Y is interpolated uniformly to preserve row order
/// even for short windows or windows overlapping the dock.
pub fn funnel(bounds: [f32; 4], target: [f32; 2], progress: f32) -> [[f32; 4]; ROWS] {
    let [x, y, w, h] = bounds;
    let [tx, ty] = target;
    let mut rows = [[0.0; 4]; ROWS];
    let slide = ease(progress);
    for (i, row) in rows.iter_mut().enumerate() {
        let v = i as f32 / (ROWS - 1) as f32;
        let bend = ease(progress * 1.45 - 0.45 * (1.0 - ease(v)));
        let center = x + w * 0.5;
        let cx = center + (tx - center) * bend;
        let half = (1.0 - bend) * w * 0.5 + 2.0 * bend;
        let sy = y + h * v;
        *row = [cx - half, cx + half, sy + (ty + v - sy) * slide, v];
    }
    rows
}
