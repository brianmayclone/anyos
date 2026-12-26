//! The picture while the game gets ready: a mountain valley at night, lit
//! by the forge below, with sparks that rise past the name of the game.

use alloc::vec::Vec;

use libanyui_client::Canvas;

use crate::paint::{self, Painter};
use crate::logo;

#[path = "splash/scene.rs"]
pub mod scene;

struct Splash {
    canvas: Canvas,
    logos: [Vec<u32>; 2],
    back: Vec<u32>,
    words: &'static str,
    /// Progress now, at the end of this stage and with every step.
    share: f32,
    until: f32,
    step: f32,
    /// When it began to go dark, and how dark it is.
    fade: Option<u32>,
    dark: f32,
    begin: u32,
    shown: u32,
}

static mut SPLASH: Option<Splash> = None;

/// Only the thread of the window draws.
fn splash() -> Option<&'static mut Splash> {
    unsafe { (*core::ptr::addr_of_mut!(SPLASH)).as_mut() }
}

/// Shows the picture at once.
pub fn begin(canvas: Canvas) {
    let p = Painter::new(&canvas);
    let now = anyos_std::sys::uptime_ms();
    let back = scene::paint(p.w as usize, p.h as usize);
    unsafe {
        SPLASH = Some(Splash { canvas, logos: [Vec::new(), Vec::new()], back, words: "", share: 0.0, until: 0.0, step: 0.0, fade: None, dark: 0.0, begin: now, shown: now });
    }
    draw();
    if let Some(s) = splash() {
        s.logos = crate::materials::logos();
    }
    draw();
}

/// A new stage that ends at `until`, a part of one, after so many ticks.
pub fn stage(words: &'static str, until: f32, ticks: u32) {
    if let Some(s) = splash() {
        s.share = s.until;
        s.words = words;
        s.step = (until - s.until) / ticks.max(1) as f32;
        s.until = until;
        draw();
    }
}

/// A piece of work is done. Without the picture this does nothing.
pub fn tick() {
    if let Some(s) = splash() {
        s.share = (s.share + s.step).min(s.until);
        if anyos_std::sys::uptime_ms().wrapping_sub(s.shown) >= 24 {
            draw();
        }
    }
}

/// Stays until `busy` is over, long enough to be seen and never too long,
/// then goes dark.
pub fn linger(words: &'static str, mut busy: impl FnMut() -> bool) {
    const SEEN: u32 = 1300;
    const PATIENCE: u32 = 4000;
    const FADE: u32 = 220;
    stage(words, 1.0, 40);
    while let Some(s) = splash() {
        let waiting = busy();
        let age = anyos_std::sys::uptime_ms().wrapping_sub(s.begin);
        if s.fade.is_none() && (age >= SEEN && !waiting || age >= PATIENCE) {
            s.share = 1.0;
            s.until = 1.0;
            s.fade = Some(age);
        }
        let gone = s.fade.map_or(0, |since| age - since);
        tick();
        if gone >= FADE {
            return;
        }
        s.dark = gone as f32 / FADE as f32;
        anyos_std::process::sleep(8);
    }
}

/// Goes on moving while the game waits for something.
pub fn rest() {
    if splash().is_some_and(|s| anyos_std::sys::uptime_ms().wrapping_sub(s.shown) >= 24) {
        draw();
    }
    anyos_std::process::sleep(4);
}

/// Gives the logo in the size of the menu back.
pub fn end() -> Vec<u32> {
    let done = unsafe { (*core::ptr::addr_of_mut!(SPLASH)).take() };
    done.map(|s| {
        anyos_std::println!("forger: ready after {} ms", anyos_std::sys::uptime_ms().wrapping_sub(s.begin));
        let [small, _] = s.logos;
        small
    })
    .unwrap_or_default()
}

fn draw() {
    let Some(s) = splash() else { return };
    s.shown = anyos_std::sys::uptime_ms();
    let p = Painter::new(&s.canvas);
    if s.back.len() != (p.w * p.h) as usize {
        s.back = scene::paint(p.w as usize, p.h as usize);
    }
    s.canvas.copy_pixels_from(&s.back);
    let seconds = s.shown.wrapping_sub(s.begin) as f32 / 1000.0;
    for i in 0..scene::SPARKS {
        let spark = scene::spark(i, seconds);
        let (x, y) = ((spark.x * p.w as f32) as i32, (spark.y * p.h as f32) as i32);
        let glow = |a: f32| ((spark.light * a) as u32) << 24 | spark.color;
        p.fill(x - spark.size, y - spark.size, spark.size * 3, spark.size * 3, spark.size, glow(46.0));
        p.fill(x, y, spark.size, spark.size, 0, glow(255.0));
    }
    let large = p.w >= 1400 && p.h >= 700;
    let (logo, scale) = (&s.logos[large as usize], 1 + large as i32);
    let (w, h) = (logo::WIDTH as i32 * scale, logo::HEIGHT as i32 * scale);
    let y = p.h * 2 / 5 - h / 2;
    if !logo.is_empty() {
        p.image((p.w - w) / 2, y, w as usize, logo, false);
    }
    let (bar, thick) = (240 * scale, 5 * scale);
    let (left, top) = ((p.w - bar) / 2, y + h + 44 * scale);
    p.fill(left, top, bar, thick, thick / 2, 0x90000000);
    let full = (bar as f32 * s.share.clamp(0.0, 1.0)) as i32;
    if full > thick {
        p.fill(left - 3, top - 3, full + 6, thick + 6, thick / 2 + 3, 0x30FF8A28);
        p.panel(left, top, full, thick, thick / 2, 0xFFFFC45A, 0xFFF0802A);
    }
    if !s.words.is_empty() {
        p.text_middle(p.w / 2, top + thick + 12 * scale, 12 + 4 * (scale - 1) as u16, paint::QUIET, s.words);
    }
    if let Some(maker) = crate::render::enlarge::maker() {
        p.text_middle(p.w / 2, p.h - 40 * scale, 12 + 2 * (scale - 1) as u16, paint::QUIET, maker.short);
    }
    if s.dark > 0.0 {
        p.fill(0, 0, p.w, p.h, 0, ((s.dark.min(1.0) * 255.0) as u32) << 24);
    }
    libanyui_client::run_once();
}

