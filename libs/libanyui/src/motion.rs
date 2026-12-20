//! Short control transitions use the existing event-loop clock. A single
//! deadline covers every window, with no callbacks or per-widget timers.
const FRAME_MS: u32 = 16;

#[inline]
pub(crate) fn enabled() -> bool {
    #[cfg(target_os = "none")]
    unsafe { core::ptr::read_volatile(0x0400_001c as *const u32) & 4 == 0 }
    #[cfg(not(target_os = "none"))]
    { true }
}

#[derive(Default)]
pub struct Clock {
    last: Option<u32>,
}

impl Clock {
    pub fn wait_ms(&self, now: u32) -> Option<u32> {
        self.last
            .map(|last| FRAME_MS.saturating_sub(now.wrapping_sub(last)))
    }

    pub fn finish(&mut self, now: u32, due: bool, active: bool) {
        // Other events must not keep pushing the next animation frame away.
        if self.last.is_none() || due {
            self.last = active.then_some(now);
        }
    }
}

#[derive(Default, Debug)]
pub struct Step {
    pub changed: bool,
    pub active: bool,
}

impl Step {
    pub fn merge(self, other: Self) -> Self {
        Self {
            changed: self.changed || other.changed,
            active: self.active || other.active,
        }
    }
}

/// Fixed point progress between two control states. Retargeting starts
/// from the last displayed position, including on rapid key repeats.
#[derive(Default)]
pub struct Tween {
    start_ms: u32,
    duration_ms: u16,
    from: u8,
    to: u8,
    current: u8,
    initialized: bool,
}

impl Tween {
    pub fn value(&self, fallback: bool) -> u32 {
        if self.initialized {
            self.current as u32
        } else {
            fallback as u32 * 255
        }
    }

    pub fn snap(&mut self, on: bool) {
        self.current = on as u8 * 255;
        self.to = self.current;
        self.duration_ms = 0;
        self.initialized = true;
    }

    pub fn advance(&mut self, now: u32, on: bool, duration_ms: u16) -> Step {
        let old = self.current;
        let target = on as u8 * 255;
        if !self.initialized || duration_ms == 0 || !enabled() {
            self.snap(on);
        } else if target != self.to {
            self.start_ms = now;
            self.from = self.current;
            self.to = target;
            let distance = self.to.abs_diff(self.from) as u32;
            self.duration_ms = ((duration_ms as u32 * distance + 254) / 255) as u16;
        }
        let elapsed = now.wrapping_sub(self.start_ms);
        if elapsed >= self.duration_ms as u32 {
            self.current = self.to;
        } else {
            // Smoothstep, using elapsed time so a delayed frame catches up.
            let t = (elapsed * 256 / self.duration_ms as u32) as i32;
            let ease = (t * t * (768 - 2 * t) + 32768) >> 16;
            self.current =
                ((self.from as i32 * (256 - ease) + self.to as i32 * ease + 128) >> 8) as u8;
        }
        Step {
            changed: old != self.current,
            active: elapsed < self.duration_ms as u32,
        }
    }
}

#[derive(Default)]
pub struct Interaction {
    pub hover: Tween,
    pub press: Tween,
}

impl Interaction {
    pub fn advance(&mut self, now: u32, hovered: bool, pressed: bool, disabled: bool) -> Step {
        let duration = if disabled { 0 } else if hovered { 88 } else { 120 };
        self.hover
            .advance(now, hovered && !disabled, duration)
            .merge(self.press.advance(
                now,
                pressed && !disabled,
                if pressed { 0 } else { duration },
            ))
    }
}
