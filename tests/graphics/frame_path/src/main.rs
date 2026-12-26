//! What a picture of libgl costs on its way to the screen, with next to nothing
//! to draw. `framepath [WIDTH HEIGHT [PICTURES]]` prints each part, see docs/graphics-api.md.
#![no_std]
#![no_main]

use anyos_std::{println, process, sys, Vec};
use libanyui_client as anyui;
use libgl_client as gl;

anyos_std::entry!(main);

fn cycles() -> u64 {
    // SAFETY: every x86-64 processor has this counter.
    unsafe { core::arch::x86_64::_rdtsc() }
}

const PARTS: [&str; 3] = ["draw and fetch", "into the canvas", "window"];

fn main() {
    let mut buffer = [0u8; 256];
    let mut numbers = process::args(&mut buffer).split_ascii_whitespace().filter_map(|n| n.parse::<u32>().ok());
    let mut next = |otherwise| numbers.next().unwrap_or(otherwise);
    let (width, height, pictures) = (next(800), next(600), next(300).max(10));
    if !anyui::init() || !gl::init() {
        println!("PATH FAIL no window or no libgl");
        return;
    }
    let window = anyui::Window::new("Picture path", 0, 30, width, height);
    let view = anyui::Canvas::new(width, height);
    view.set_dock(anyui::DOCK_FILL);
    window.add(&view);
    window.set_visible(true);
    for _ in 0..30 {
        anyui::run_once();
    }
    let (width, height) = (view.get_stride(), view.get_height());
    gl::gl_init(width, height);
    let (ms, start) = (sys::uptime_ms(), cycles());
    process::sleep(200);
    let rate = ((cycles() - start) / (sys::uptime_ms() - ms) as u64).max(1000);

    let mut parts: [Vec<u32>; 3] = Default::default();
    let began = cycles();
    for picture in 0..pictures {
        let shade = (picture % 64) as f32 / 64.0;
        let mut at = cycles();
        let mut mark = |part: usize| {
            let now = cycles();
            parts[part].push(((now - at) * 1000 / rate) as u32);
            at = now;
        };
        gl::viewport(0, 0, width as i32, height as i32);
        gl::clear_color(shade, 0.25, 0.5, 1.0);
        gl::clear(gl::GL_COLOR_BUFFER_BIT);
        let pixels = gl::swap_buffers();
        if pixels.is_null() {
            println!("PATH FAIL no picture {}", picture);
            return;
        }
        mark(0);
        // SAFETY: libgl keeps the picture until the next one.
        let pixels = unsafe { core::slice::from_raw_parts(pixels, (width * height) as usize) };
        view.copy_pixels_from(pixels);
        mark(1);
        let red = (shade * 255.0 + 0.5) as u32;
        let color = view.get_pixel(width as i32 / 2, height as i32 / 2);
        if color >> 24 != 255 || (color >> 16 & 255).abs_diff(red) > 1 {
            println!("PATH FAIL picture {} has the color {:#010x}, red should be {}", picture, color, red);
            return;
        }
        at = cycles();
        if !anyui::run_once() {
            return;
        }
        parts[2].push(((cycles() - at) * 1000 / rate) as u32);
    }
    let all = (cycles() - began) * 1000 / rate;
    println!("PATH {}x{}, {} pictures, {} us each", width, height, pictures, all / pictures as u64);
    for (name, part) in PARTS.iter().zip(&mut parts) {
        part.sort_unstable();
        let at = |share: usize| part[(part.len() - 1) * share / 100];
        println!("PATH {}: 10% {} us, median {} us, 95% {} us", name, at(10), at(50), at(95));
    }
    println!("PATH PASS");
}
