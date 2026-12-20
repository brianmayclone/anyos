//! Automatic camera time stops during navigation. Packet and pulse animations
//! use the UI clock independently.
pub struct Camera {
    last_input: Option<u32>,
    pub zoom: f32,
    elapsed_ms: u64,
}

impl Camera {
    pub const fn new() -> Self {
        Self {
            last_input: None,
            zoom: 1.0,
            elapsed_ms: 0,
        }
    }

    pub fn manual(&self) -> bool {
        self.last_input.is_some()
    }

    pub fn pause(&mut self, now: u32) {
        self.last_input = Some(now);
    }

    pub fn tick(&mut self, now: u32, frame_ms: u32, held: bool) {
        if held {
            return;
        }
        if let Some(last) = self.last_input {
            if now.wrapping_sub(last) >= 10_000 {
                // Resume at the saved position and zoom, unlike an explicit reset.
                self.last_input = None;
            }
            return;
        }
        self.elapsed_ms += u64::from(frame_ms);
    }

    pub fn seconds(&self) -> f32 {
        self.elapsed_ms as f32 * 0.001
    }

    pub fn leg(&self, stops: usize) -> Option<(usize, usize, f32)> {
        if stops < 2 {
            return None;
        }
        let legs = 2 * (stops - 1);
        let k = (self.elapsed_ms / 4000 % legs as u64) as usize;
        let stop = |i| if i < stops { i } else { legs - i };
        let progress = ((self.elapsed_ms % 4000) as f32 - 1400.0).max(0.0) / 2600.0;
        Some((stop(k), stop(k + 1), progress))
    }

    /// Active stop during a tour: switch to the destination halfway along
    /// each leg, where the eased camera target is equidistant from both stops.
    pub fn tour_focus(&self, stops: usize) -> Option<usize> {
        if self.manual() || stops == 0 {
            return None;
        }
        match self.leg(stops) {
            Some((from, to, progress)) => Some(if progress < 0.5 { from } else { to }),
            None => Some(0),
        }
    }

    pub fn ease_zoom(&mut self, target: f32, dt: f32) {
        if !self.manual() {
            self.zoom += (target - self.zoom) * (dt * 1.5).clamp(0.0, 1.0);
        }
    }
}

pub fn leg_zoom(distance: f32, travel: f32) -> f32 {
    let close = (0.65 / distance.max(0.08)).clamp(1.0, 5.0);
    close + (1.0 - close) * travel.clamp(0.0, 1.0) * 0.65
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_press_and_release_preserve_route_phase_and_zoom() {
        let mut c = Camera::new();
        c.tick(2500, 2500, false);
        let leg = c.leg(4);
        c.pause(2500);
        c.zoom = 4.0;
        c.tick(25000, 50, true);
        assert!(c.manual());
        c.pause(25000);
        c.tick(34999, 50, false);
        c.ease_zoom(1.0, 0.1);
        assert!(c.manual());
        assert_eq!(c.zoom, 4.0);
        c.tick(35000, 50, false);
        assert!(!c.manual());
        assert_eq!(c.leg(4), leg);
        assert_eq!(c.zoom, 4.0);
        c.ease_zoom(1.0, 0.1);
        assert!((3.5..4.0).contains(&c.zoom));
        c.tick(35050, 50, false);
        assert_ne!(c.leg(4), leg);
    }

    #[test]
    fn wheel_restarts_timeout_across_clock_wrap() {
        let mut c = Camera::new();
        c.pause(u32::MAX - 6000);
        c.pause(u32::MAX - 1000);
        c.tick(8998, 10, false);
        assert!(c.manual());
        c.tick(8999, 10, false);
        assert!(!c.manual());
    }

    #[test]
    fn tour_reverses_at_endpoints_and_handles_short_routes() {
        let mut c = Camera::new();
        assert_eq!(c.leg(0), None);
        assert_eq!(c.leg(1), None);
        for (a, b) in [(0, 1), (1, 2), (2, 1), (1, 0), (0, 1)] {
            assert_eq!(c.leg(3), Some((a, b, 0.0)));
            c.tick(0, 4000, false);
        }
    }

    #[test]
    fn active_stop_tracks_tour_progress_and_manual_pause() {
        let mut c = Camera::new();
        assert_eq!(c.tour_focus(0), None);
        assert_eq!(c.tour_focus(1), Some(0));
        assert_eq!(c.tour_focus(3), Some(0));
        c.tick(2699, 2699, false);
        assert_eq!(c.tour_focus(3), Some(0));
        c.tick(2700, 1, false);
        assert_eq!(c.tour_focus(3), Some(1));
        c.tick(4000, 1300, false);
        assert_eq!(c.tour_focus(3), Some(1));
        c.tick(8000, 4000, false);
        assert_eq!(c.tour_focus(3), Some(2));
        c.tick(10700, 2700, false);
        assert_eq!(c.tour_focus(3), Some(1));
        c.pause(10700);
        assert_eq!(c.tour_focus(3), None);
        c.tick(20700, 10000, false);
        assert_eq!(c.tour_focus(3), Some(1));
    }

    #[test]
    fn nearby_stops_zoom_in_and_pull_back_in_transit() {
        assert_eq!(leg_zoom(0.0, 0.0), 5.0);
        assert_eq!(leg_zoom(1.8, 0.0), 1.0);
        assert!(leg_zoom(0.15, 0.0) > leg_zoom(0.3, 0.0));
        assert!(leg_zoom(0.15, 1.0) < leg_zoom(0.15, 0.0));
    }
}
