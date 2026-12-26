//! One scene in one window, in turn through Vulkan and through libgl, the way
//! of native programs so far. Prints how long a picture takes until the canvas
//! has it. `vulkanwindow [ROUNDS [PICTURES [KIB]]]`, see docs/graphics-api.md. With KIB
//! every picture first replaces a vertex buffer of that size, as for things that move.
#![no_std]
#![no_main]

mod gl;
mod scene;
mod vulkan;

use anyos_std::{println, process, sys, Vec};
use core::sync::atomic::{AtomicU64, Ordering};
use libanyui_client as anyui;

anyos_std::entry!(main);

/// The canvas. Vulkan and libgl both end here.
pub struct View;
pub static VIEW: View = View;
static mut CANVAS: Option<anyui::Canvas> = None;

fn canvas() -> &'static anyui::Canvas {
    // SAFETY: set once before the first use, and only the main thread draws.
    unsafe { (*core::ptr::addr_of!(CANVAS)).as_ref().unwrap() }
}

impl View {
    pub fn copy(&self, pixels: &[u32]) {
        canvas().copy_pixels_from(pixels);
    }
}

impl libvulkan_client::Target for View {
    fn size(&self) -> (u32, u32) {
        (canvas().get_stride(), canvas().get_height())
    }

    fn show(&self, pixels: &[u32], stride: usize, width: u32, height: u32) -> bool {
        if self.size() != (width, height) || stride != width as usize {
            return false;
        }
        self.copy(pixels);
        true
    }
}

/// Microseconds, from the counter of the processor.
fn clock() -> u64 {
    static RATE: AtomicU64 = AtomicU64::new(0);
    let cycles = || unsafe { core::arch::x86_64::_rdtsc() };
    let mut rate = RATE.load(Ordering::Relaxed);
    if rate == 0 {
        let (ms, start) = (sys::uptime_ms(), cycles());
        process::sleep(200);
        rate = (cycles() - start) / (sys::uptime_ms() - ms) as u64;
        RATE.store(rate, Ordering::Relaxed);
    }
    (cycles() as u128 * 1000 / rate as u128) as u64
}

/// Microseconds per picture, sorted.
fn measure(first: u32, pictures: u32, size: (u32, u32), mut moving: Option<&mut Vec<f32>>,
    mut draw: impl FnMut(&scene::Matrix, Option<&[f32]>) -> bool) -> Option<Vec<u32>> {
    let mut took = Vec::new();
    for picture in first..first + pictures {
        let all = scene::view(picture, size);
        if let Some(vertices) = &mut moving {
            scene::step(vertices, picture);
        }
        let moved = moving.as_ref().map(|vertices| vertices.as_slice());
        let start = clock();
        if !draw(&all, moved) {
            println!("WINDOW FAIL at picture {}", picture);
            return None;
        }
        took.push((clock() - start) as u32);
        if !anyui::run_once() {
            return None;
        }
    }
    took.sort_unstable();
    Some(took)
}

fn report(way: &str, round: u32, took: &[u32]) {
    let at = |share: usize| took[(took.len() - 1) * share / 100];
    println!("WINDOW {} round {}: 10% {} us, median {} us, 95% {} us, longest {} us", way, round, at(10), at(50), at(95), at(100));
}

/// What the canvas shows.
fn picture((w, h): (u32, u32)) -> Vec<u32> {
    let mut pixels = anyos_std::vec![0; (w * h) as usize];
    canvas().copy_pixels_to(&mut pixels);
    pixels
}

/// Both ways have to draw the same. libgl computes sine and light less exactly,
/// which was up to 15 of 255 steps for all but 37 of 480000 pixels, and an
/// edge may lie one pixel further.
fn same(a: &[u32], b: &[u32], (w, h): (u32, u32)) -> bool {
    let near = |a: u32, b: u32| (0..3).all(|c| (a >> (8 * c) & 255).abs_diff(b >> (8 * c) & 255) < 16);
    let (w, h) = (w as usize, h as usize);
    let (mut edges, mut wrong) = (0, 0);
    for (i, &color) in a.iter().enumerate() {
        if near(color, b[i]) {
            continue;
        }
        edges += 1;
        let (x, y) = (i % w, i / w);
        let around = (y.saturating_sub(1)..h.min(y + 2)).flat_map(|y| (x.saturating_sub(1)..w.min(x + 2)).map(move |x| y * w + x));
        wrong += !around.into_iter().any(|i| near(color, b[i])) as usize;
    }
    let background = a.iter().filter(|&&p| p == a[0]).count();
    println!("WINDOW {} of {} pixels differ, {} of them from all neighbors too, {} are background", edges, a.len(), wrong, background);
    edges * 20 < a.len() && wrong * 200 < a.len() && background * 10 < a.len() * 9
}

fn main() {
    let mut buffer = [0u8; 256];
    let mut numbers = process::args(&mut buffer).split_ascii_whitespace().filter_map(|n| n.parse::<u32>().ok());
    let (rounds, pictures) = (numbers.next().unwrap_or(4), numbers.next().unwrap_or(200) & !1);
    let moving = numbers.next().unwrap_or(0) as usize * 1024;
    if !anyui::init() {
        println!("WINDOW FAIL no window");
        return;
    }
    let window = anyui::Window::new("Vulkan and libgl", -1, -1, 800, 600);
    let view = anyui::Canvas::new(800, 600);
    view.set_dock(anyui::DOCK_FILL);
    window.add(&view);
    window.set_visible(true);
    unsafe { CANVAS = Some(view) };
    for _ in 0..20 {
        anyui::run_once();
    }
    let size = libvulkan_client::Target::size(&VIEW);
    let mut vertices = scene::vertices();
    if moving != 0 {
        vertices.resize((moving / 4).max(vertices.len()), 0.0);
        println!("WINDOW {} KiB of vertices in each picture", vertices.len() / 256);
    }
    let Some(gl) = gl::Gl::new(&vertices, size) else {
        println!("WINDOW FAIL libgl");
        return;
    };
    // Open Vulkan could slow libgl down, so it also runs without.
    for round in 0..rounds {
        let first = round * pictures;
        let Some(took) = measure(first, pictures, size, (moving != 0).then_some(&mut vertices), |all, moved| gl.draw(all, moved)) else {
            return;
        };
        report("libgl alone", round, &took);
    }
    let start = clock();
    let mut vulkan = match vulkan::Vulkan::new(&vertices) {
        Ok(vulkan) => vulkan,
        Err(why) => {
            println!("WINDOW FAIL Vulkan: {:?}", why);
            return;
        }
    };
    println!("WINDOW {}x{}, Vulkan ready after {} ms", size.0, size.1, (clock() - start) / 1000);
    for round in 0..rounds {
        let first = round * pictures;
        for way in ["vulkan", "libgl"] {
            let result = if way == "vulkan" {
                measure(first, pictures, size, (moving != 0).then_some(&mut vertices), |all, moved| vulkan.draw(all, moved).is_ok())
            } else {
                measure(first, pictures, size, (moving != 0).then_some(&mut vertices), |all, moved| gl.draw(all, moved))
            };
            let Some(took) = result else { return };
            report(way, round, &took);
        }
    }
    for number in [0, 100, 250] {
        let all = scene::view(number, size);
        scene::step(&mut vertices, 1);
        let good = vulkan.draw(&all, Some(&vertices)).is_ok();
        let first = picture(size);
        if !good || !gl.draw(&all, Some(&vertices)) || !same(&first, &picture(size), size) {
            println!("WINDOW FAIL picture {}", number);
            return;
        }
    }
    window.set_size(640, 480);
    for _ in 0..20 {
        anyui::run_once();
    }
    let size = libvulkan_client::Target::size(&VIEW);
    match vulkan.draw(&scene::view(0, size), None) {
        Err(ash::vk::Result::ERROR_OUT_OF_DATE_KHR) => println!("WINDOW {}x{}, the old swapchain is out of date", size.0, size.1),
        other => {
            println!("WINDOW FAIL after a new size {:?}: {:?}", size, other);
            return;
        }
    }
    vulkan.close();
    let mut vulkan = match vulkan::Vulkan::new(&vertices) {
        Ok(vulkan) => vulkan,
        Err(why) => {
            println!("WINDOW FAIL second instance: {:?}", why);
            return;
        }
    };
    if measure(0, pictures, size, None, |all, moved| vulkan.draw(all, moved).is_ok()).is_none() {
        return;
    }
    println!("WINDOW PASS");
    vulkan.close();
}
