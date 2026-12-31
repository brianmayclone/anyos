//! The installed language supplies one greeting for the guided start.
//! Keep the finished pixels in the canvas. Only the first visit needs a timer
//! and a working copy of the drawing.

mod letters;
mod trace;

use super::{intro, ui, Page};
use alloc::vec::Vec;
use anyos_std::sys;
use trace::{Trace, HEIGHT};

const DURATION: u32 = 2450;

pub(super) struct Writing {
    canvas: ui::Canvas,
    pixels: Vec<u32>,
    width: u32,
    trace: Trace,
    pub(super) start: u32,
    timer: u32,
}

impl Drop for Writing {
    fn drop(&mut self) {
        if self.timer != 0 {
            ui::kill_timer(self.timer);
        }
    }
}

impl Writing {
    fn paint(&mut self, elapsed: u32) {
        if let Some(area) = self.trace.draw(
            &mut self.pixels,
            self.width,
            elapsed as f32 / DURATION as f32,
        ) {
            self.canvas.update_rect(&self.pixels, area);
        }
    }
}

extern "C" fn tick(id: u32, _: u32, _: u64) {
    let Some(i) = intro() else { return };
    let Some(writing) = i.writing.as_mut() else {
        return;
    };
    // A callback already queued before a page change can still arrive.
    if i.current != Page::Welcome || id != writing.timer {
        return;
    }
    let elapsed = if ui::theme::animations_enabled() {
        sys::uptime_ms().wrapping_sub(writing.start).min(DURATION)
    } else {
        DURATION
    };
    writing.paint(elapsed);
    if elapsed == DURATION {
        i.writing = None;
    }
}

pub(super) fn show(
    page: &ui::View,
    text: &str,
    width: u32,
    height: u32,
    start: Option<u32>,
) -> Result<Option<Writing>, ()> {
    let word = letters::word(text).ok_or(())?;
    if word.width > width || HEIGHT > height {
        return Err(());
    }
    let scale = ui::theme::get_scale_factor().clamp(100, 300);
    let pw = libpixel::dpi::scale_size(word.width, scale);
    let ph = libpixel::dpi::scale_size(HEIGHT, scale);
    let trace = Trace::new(&word, scale as f32 / 100.0).ok_or(())?;
    let mut pixels = Vec::new();
    let count = (pw * ph) as usize;
    pixels.try_reserve_exact(count).map_err(|_| ())?;
    pixels.resize(count, 0);
    let canvas = ui::Canvas::new(word.width, HEIGHT);
    if !canvas.set_pixel_size(pw, ph) {
        canvas.remove();
        return Err(());
    }
    canvas.set_position(
        ((width - word.width) / 2) as i32,
        ((height - HEIGHT) / 2) as i32,
    );
    page.add(&canvas);
    let mut writing = Writing {
        canvas,
        pixels,
        width: pw,
        trace,
        start: start.unwrap_or(0),
        timer: 0,
    };
    let elapsed = sys::uptime_ms().wrapping_sub(writing.start);
    if start.is_some() && elapsed < DURATION && ui::theme::animations_enabled() {
        writing.timer = ui::set_timer_raw(34, tick, 0);
    }
    if writing.timer == 0 {
        writing.paint(DURATION);
        Ok(None)
    } else {
        writing.paint(elapsed);
        Ok(Some(writing))
    }
}
