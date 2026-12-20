//! CPU fallback with real blending, shadows, damage tracking and scanout.
//! Time only compositor work. Changing a client surface and checking the
//! result against a full repaint are outside the measurement.
use super::{paint, Compositor, Rect};
use std::hint::black_box;
use std::time::Instant;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;
const X: i32 = 128;
const Y: i32 = 80;
const W: u32 = 1024;
const H: u32 = 640;

fn run(case: &str, alpha: u32, updates: &[Rect]) {
    let mut fb = vec![0u32; (WIDTH * HEIGHT) as usize];
    let mut c = Compositor::new(fb.as_mut_ptr(), WIDTH, HEIGHT, WIDTH * 4);
    let bg = c.add_layer(0, 0, WIDTH, HEIGHT, true);
    c.get_layer_mut(bg).unwrap().pixels.fill(0xff9aaac7);
    paint(&mut c, 32, 54, 700, 500, 0xc0778770, true, 0);
    paint(&mut c, 530, 280, 622, 500, 0xff384576, true, 0);
    let view = paint(&mut c, X, Y, W, H, 0, true, 0);
    for (i, p) in c.get_layer_mut(view).unwrap().pixels.iter_mut().enumerate() {
        *p = (alpha << 24) | ((i as u32).wrapping_mul(234749) & 0x00ffffff);
    }
    paint(&mut c, 940, 532, 120, 132, 0x90345286, true, 0);
    c.compose();

    let mut samples = Vec::new();
    let mut cmds = Vec::new();
    for frame in 0..84 {
        let surface = &mut c.get_layer_mut(view).unwrap().pixels;
        if case == "sparse" {
            for r in updates {
                for y in r.y..r.bottom() {
                    let i = ((y - Y) as u32 * W + (r.x - X) as u32) as usize;
                    surface[i..i + r.width as usize].fill(0xff800000 + frame);
                }
            }
        } else {
            // Scroll the client up four rows and fill the newly exposed strip.
            surface.rotate_left(W as usize * 4);
            if case == "rounded" {
                // Reapply a fixed window mask after scrolling the content.
                for row in surface.chunks_exact_mut(W as usize) {
                    row[0] |= 0xff000000;
                }
                surface[0] = 0;
                surface[((H - 1) * W) as usize] = 0x7f443322;
            }
        }
        let start = Instant::now();
        for r in updates {
            c.add_layer_damage(view, *r);
        }
        assert!(c.compose());
        c.drain_gpu_cmds(&mut cmds);
        let elapsed = start.elapsed().as_micros();
        black_box(&fb);
        if frame >= 4 {
            samples.push(elapsed);
        }
    }

    let partial = fb.clone();
    c.damage_all();
    assert!(c.compose());
    assert!(partial == fb, "{case} differs from a full repaint");
    let hash = fb.iter().fold(0u64, |s, p| s.rotate_left(5) ^ *p as u64);
    let pixels: u64 = cmds
        .iter()
        .map(|cmd| u64::from(cmd[3]) * u64::from(cmd[4]))
        .sum();
    samples.sort_unstable();
    println!(
        "{case:8} updates={} scanout={} pixels={} median={} us p95={} us hash={hash:016x}",
        updates.len(),
        cmds.len(),
        pixels,
        samples[40],
        samples[75]
    );
}

#[test]
#[ignore = "timing depends on host load, run with --ignored --nocapture"]
fn scroll_benchmark() {
    let viewport = [Rect::new(X, Y, W, H)];
    run("opaque", 255, &viewport);
    run("rounded", 255, &viewport);
    run("glass", 194, &viewport);
    // Two passes over the same horizontal bands, interleaved out of order.
    let bands: Vec<_> = (0..256)
        .map(|i| Rect::new(X, Y + 5 * ((i * 53) % 128), W, 5))
        .collect();
    run("bands", 255, &bands);
    let sparse: Vec<_> = (0..640)
        .map(|i| Rect::new(X + 25 * (i % 40), Y + 40 * (i / 40), 5, 6))
        .collect();
    run("sparse", 255, &sparse);
}
