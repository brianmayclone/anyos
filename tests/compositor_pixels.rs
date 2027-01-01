//! Exercise the production compositor with RAM framebuffers. The test only
//! replaces the display syscalls, so it includes damage, clipping and scanout.
//! python3 tests/host_rust.py tests/compositor_pixels.rs
#![allow(dead_code, unused_imports)]
extern crate alloc;
extern crate self as anyos_std;
pub use std::println;

pub mod desktop {
    pub mod theme {
        thread_local!(pub static SCALE: std::cell::Cell<i32> = const {std::cell::Cell::new(100)});
        pub fn scale_i32(v: i32) -> i32 {
            (v * SCALE.get() + 50) / 100
        }
        pub fn is_light() -> bool {
            false
        }
    }
}
pub mod ui {
    pub mod window {
        pub fn gpu_has_accel() -> bool {
            crate::ipc::BLITTER.get().is_some()
        }
    }
}
pub mod ipc {
    thread_local!(pub static BLITTER: std::cell::Cell<Option<fn([u32;9])->u32>> = const {std::cell::Cell::new(None)});
    thread_local!(pub static LIVE: std::cell::Cell<bool> = const {std::cell::Cell::new(false)});
    pub fn gpu_live_scanout(_: u32) -> bool {
        LIVE.get()
    }
    thread_local!(pub static DIRECT: std::cell::Cell<bool> = const {std::cell::Cell::new(false)});
    pub fn gpu_direct_scanout(_: u32) -> bool {
        DIRECT.get()
    }
    thread_local!(pub static PAGE: std::cell::Cell<Option<u32>> = const {std::cell::Cell::new(None)});
    thread_local!(pub static BUSY: std::cell::Cell<bool> = const {std::cell::Cell::new(false)});
    pub fn gpu_register_backbuffer(ptr: u64, _: u32) -> u32 {
        if ptr == 0 { PAGE.get().map_or(1, |p| p + 3) } else { 1 }
    }
    pub fn gpu_command(commands: &[[u32; 9]]) -> u32 {
        assert_eq!(commands.len(), 1);
        let cmd = commands[0];
        if cmd[0] == 7 {
            assert_eq!(cmd, [7, 1 - PAGE.get().unwrap(), super::PITCH * 4, super::HEIGHT, 0,0,0,0,1]);
            if BUSY.get() { return 0; }
            PAGE.set(Some(cmd[1]));
            return 1;
        }
        BLITTER.get().unwrap()(cmd)
    }
    pub fn gpu_vram_size() -> u32 {
        0
    }
}
pub mod display {
    #[derive(Clone, Copy, Default)]
    pub struct Info {
        pub mirror: bool,
        pub id: u32,
        pub current_w: u32,
        pub current_h: u32,
        pub preferred_w: u32,
        pub preferred_h: u32,
        pub width: u32,
        pub height: u32,
        pub pitch: u32,
        pub fb_addr: usize,
    }
    impl Info {
        pub fn is_connected(&self) -> bool {
            true
        }
        pub fn is_mirror(&self) -> bool {
            self.mirror
        }
    }
    // What the kernel reports about the second screen.
    thread_local!(pub static SECOND: std::cell::Cell<Option<Info>> = const {std::cell::Cell::new(None)});
    pub fn list(_: u32) -> Vec<Info> {
        SECOND.get().map_or(Vec::new(), |second| vec![Info::default(), second])
    }
    pub fn map_fb(_: u32) -> Option<Info> {
        SECOND.get().filter(|second| !second.mirror)
    }
    pub fn get_rotation(_: u32) -> u32 {
        0
    }
    thread_local!(pub static FLUSHED: std::cell::Cell<u32> = const {std::cell::Cell::new(0)});
    pub fn flush(id: u32, x: u32, y: u32, w: u32, h: u32) {
        assert_eq!(id, 1);
        assert!(w > 0 && h > 0 && x + w <= super::WIDTH && y + h <= super::HEIGHT);
        FLUSHED.set(FLUSHED.get() + 1);
    }
}
#[path = "../system/compositor/compositor/src/compositor/mod.rs"]
mod compositor;
#[path = "../system/compositor/compositor/src/desktop/snap_zones.rs"]
mod snap_zones;
use compositor::{Compositor, Rect};
const WIDTH: u32 = 131;
const PITCH: u32 = 141;
const HEIGHT: u32 = 97;
const SENTINEL: u32 = 0x5a5a55aa;

fn scene() -> (Vec<u32>, Compositor) {
    let mut fb = vec![SENTINEL; (PITCH * HEIGHT * 2) as usize];
    let mut c = Compositor::new(fb.as_mut_ptr(), WIDTH, HEIGHT, PITCH * 4);
    let bg = c.add_layer(0, 0, WIDTH, HEIGHT, true);
    for (i, p) in c.get_layer_mut(bg).unwrap().pixels.iter_mut().enumerate() {
        *p = 0xff000000 | ((i as u32).wrapping_mul(234749) & 0x00ffffff);
    }
    (fb, c)
}
fn paint(
    c: &mut Compositor,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    color: u32,
    shadow: bool,
    blur: u32,
) -> u32 {
    let id = c.add_layer(x, y, w, h, false);
    let layer = c.get_layer_mut(id).unwrap();
    layer.pixels.fill(color);
    layer.has_shadow = shadow;
    layer.blur_behind = blur > 0;
    layer.blur_radius = blur;
    id
}

/// Compare both the actual scanout and the composited buffer to a separate
/// full repaint with the same layers and no cached content.
fn assert_frame(fb: &[u32], c: &mut Compositor) {
    c.compose();
    c.finish_scanout();
    let mut full = vec![SENTINEL; (PITCH * HEIGHT) as usize];
    let mut reference = Compositor::new(full.as_mut_ptr(), WIDTH, HEIGHT, PITCH * 4);
    for l in &c.layers {
        reference.add_layer_with_pixels(l.x, l.y, l.width, l.height, l.opaque, l.pixels.clone());
        let target = reference.layers.last_mut().unwrap();
        target.id = l.id;
        target.visible = l.visible;
        target.has_shadow = l.has_shadow;
        target.opacity = l.opacity;
        target.rounded_frame = l.rounded_frame;
        target.blur_behind = l.blur_behind;
        target.blur_radius = l.blur_radius;
    }
    reference.focused_layer_id = c.focused_layer_id;
    reference.damage_all();
    assert!(reference.compose());
    let off = (PITCH * HEIGHT * c.current_page) as usize;
    for (i, &expected) in full.iter().enumerate() {
        let x = i % PITCH as usize;
        let y = i / PITCH as usize;
        assert_eq!(fb[off + i], expected, "visible pixel ({x},{y})");
        if x < WIDTH as usize {
            assert_eq!(
                c.back_buffer[y * WIDTH as usize + x],
                expected,
                "back pixel ({x},{y})"
            );
        }
    }
    c.gpu_cmds.clear();
}

#[test]
fn partial_update_behind_translucent_window_with_shadow() {
    let (fb, mut c) = scene();
    paint(&mut c, 10, 9, 90, 78, 0x80663faa, true, 0);
    assert_frame(&fb, &mut c);
    c.layers[0].pixels[33 * WIDTH as usize + 35] = 0xffffffff;
    c.add_damage(Rect::new(35, 33, 1, 1));
    assert_frame(&fb, &mut c);
}
#[test]
fn partial_update_under_frosted_layer() {
    let (fb, mut c) = scene();
    paint(&mut c, 10, 9, 90, 78, 0x50663faa, false, 4);
    assert_frame(&fb, &mut c);
    for y in 27..36 {
        for x in 29..39 {
            c.layers[0].pixels[y * WIDTH as usize + x] = 0xffffffff;
        }
    }
    c.add_damage(Rect::new(29, 27, 10, 9));
    assert_frame(&fb, &mut c);
}
#[test]
fn moving_overlapping_windows_and_drag_across_an_edge() {
    for blur in [0, 5] {
        for double_buffer in [false, true] {
            eprintln!("blur={blur}, double={double_buffer}");
            let (fb, mut c) = scene();
            if double_buffer {
                ipc::PAGE.set(Some(0));
                c.try_enable_gmr();
                assert!(c.hw_double_buffer);
            }
            let lower = paint(&mut c, -20, 6, 40, 25, 0xff109acf, true, 0);
            let upper = paint(&mut c, 26, 12, 100, 75, 0x70ba2005, true, blur);
            let front = paint(&mut c, 68, 31, 34, 21, 0x6fffef0f, false, blur);
            assert_frame(&fb, &mut c);
            for i in 0..31 {
                c.move_layer(lower, -28 + i * 6, -7 + i * 4);
                assert_frame(&fb, &mut c);
            }
            c.set_focused_layer(Some(lower));
            c.raise_layer(lower);
            assert_frame(&fb, &mut c);
            for i in 0..15 {
                c.move_layer(upper, 52 - i * 6, 13 + i * 5);
                c.move_layer(front, 12 + i * 7, 60 - i * 4);
                assert_frame(&fb, &mut c);
            }
            c.set_layer_visible(upper, false);
            assert_frame(&fb, &mut c);
            c.set_layer_visible(upper, true);
            assert_frame(&fb, &mut c);
            c.remove_layer(front);
            assert_frame(&fb, &mut c);
        }
    }
}

#[test]
fn invisible_overlays_and_updates_above_a_filter_keep_small_damage() {
    let (fb, mut c) = scene();
    let glass = paint(&mut c, 5, 8, 90, 78, 0x80663faa, true, 3);
    let above = paint(&mut c, 20, 20, 30, 30, 0x55443322, false, 0);
    assert_frame(&fb, &mut c);
    for id in [glass, above] {
        let l = c.get_layer_mut(id).unwrap();
        l.pixels[((26 - l.y) as usize) * l.width as usize + ((25 - l.x) as usize)] ^= 0x00ffffff;
        c.add_layer_damage(id, Rect::new(25, 26, 1, 1));
        assert!(c.get_layer(glass).unwrap().blur_cache.is_some());
        assert_eq!((c.damage[0].width, c.damage[0].height), (1, 1));
        assert_frame(&fb, &mut c);
    }
    c.add_overlay_damage(Rect::new(25, 26, 1, 1));
    assert!(c.get_layer(glass).unwrap().blur_cache.is_some());
    assert_frame(&fb, &mut c);
}

#[test]
fn sparse_changes_and_overlapping_blurs() {
    let (fb, mut c) = scene();
    let mut ids = Vec::new();
    for i in 0..6 {
        let id = paint(
            &mut c,
            5 + i * 14,
            6 + i * 7,
            37,
            39,
            0x507739a8,
            i % 2 == 0,
            i as u32,
        );
        ids.push(id);
    }
    assert_frame(&fb, &mut c);
    let mut seed = 0x5abdcf17u32;
    let mut n = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed >> 16
    };
    for _ in 0..125 {
        for _ in 0..1 + n() % 8 {
            let id = ids[n() as usize % ids.len()];
            let l = c.get_layer_mut(id).unwrap();
            match n() % 7 {
                0 => c.move_layer(id, (n() % 167) as i32 - 20, (n() % 128) as i32 - 20),
                1 => c.set_focused_layer(Some(id)),
                2 => c.raise_layer(id),
                3 => c.resize_layer(id, 21 + n() % 50, 10 + n() % 55),
                4 => c.set_layer_visible(id, n() % 2 == 0),
                _ => {
                    let (x, y) = (n() % l.width, n() % l.height);
                    l.pixels[(l.width * y + x) as usize] ^= 0x00ffffff;
                    let r = Rect::new(l.x + x as i32, l.y + y as i32, 1, 1);
                    c.add_layer_damage(id, r);
                }
            }
        }
        assert_frame(&fb, &mut c);
    }
}

#[path = "../system/compositor/compositor/src/desktop/work_area.rs"]
mod work_area;

#[path = "../system/compositor/compositor/src/desktop/resizing.rs"]
mod resizing;

#[test]
fn windows_keep_a_usable_size() {
    use resizing::{along, least, End};
    // Far beyond the opposite edge: the held edge stops, the other one stays.
    assert_eq!(along(100, 500, -900, End::Far, 240), (100, 240));
    assert_eq!(along(100, 500, 900, End::Near, 240), (360, 240));
    assert_eq!(along(100, 500, -50, End::Near, 240), (50, 550));
    assert_eq!(along(100, 500, 70, End::Neither, 240), (100, 500));
    // Already smaller: it neither jumps nor shrinks, but can grow.
    assert_eq!(along(100, 200, -20, End::Far, 240), (100, 200));
    assert_eq!(along(100, 200, 30, End::Far, 240), (100, 230));
    // A program can ask for more, but not for more than the screen has.
    assert_eq!(least(900, 240, 1024), 900);
    assert_eq!(least(900, 240, 640), 640);
    assert_eq!(least(0, 240, 1024), 240);
}

#[test]
fn dock_margins_and_automatic_placement() {
    // A window of 1400 x 900 points opens at every scaling, also on a small screen.
    for scale in [100, 125, 150, 200, 300] {
        assert!(work_area::largest(1280, scale) >= 1400 * scale / 100);
        assert!(work_area::largest(800, scale) >= 900 * scale / 100);
    }
    assert_eq!(work_area::largest(1280, 100), 2560);
    let bottom = work_area::primary(1024, 768, 25, 0, 74);
    let placed = work_area::place(bottom, (62, 32), 900, 728, true);
    assert_eq!(
        (placed.x, placed.y, placed.width, placed.height),
        (62, 25, 900, 669)
    );
    let fixed = work_area::place(bottom, (62, 32), 900, 728, false);
    assert_eq!(
        (fixed.x, fixed.y, fixed.width, fixed.height),
        (62, 25, 900, 728)
    );
    // A dialog that shows more moves up instead of covering the Dock.
    let opened = compositor::Rect::new(400, 246, 564, 312);
    assert_eq!(work_area::regrown(bottom, opened, 564, 478), Some((400, 216)));
    assert_eq!(work_area::regrown(bottom, opened, 564, 340), None);
    let moved = compositor::Rect::new(400, 600, 564, 312);
    assert_eq!(work_area::regrown(bottom, moved, 564, 478), None);
    let auto_hide = work_area::primary(1024, 768, 25, 0, 0);
    let placed = work_area::place(auto_hide, (62, 32), 900, 728, true);
    assert_eq!(
        (placed.x, placed.y, placed.width, placed.height),
        (62, 32, 900, 728)
    );
    for edge in [1, 2] {
        let side = work_area::primary(1024, 768, 25, edge, 74);
        let placed = work_area::place(side, (12, 32), 1000, 728, true);
        assert_eq!(
            (placed.x, placed.width, placed.height),
            (if edge == 1 { 74 } else { 0 }, 950, 728)
        );
    }
}

#[test]
fn wide_blur_preserves_solid_colors() {
    // At radius 154 an upward-rounded 16-bit reciprocal leaked a white
    // channel into the adjacent byte. Exercise both axes and both passes.
    let mut fb = vec![0u32; 172 * 9];
    let mut c = Compositor::new(fb.as_mut_ptr(), 172, 9, 172 * 4);
    let bg = c.add_layer(0, 0, 172, 9, true);
    c.get_layer_mut(bg).unwrap().pixels.fill(0xff00ffff);
    paint(&mut c, 0, 0, 172, 9, 0, false, 154);
    c.compose();
    assert!(fb.iter().all(|px| *px == 0xff00ffff));
}

#[path = "graphics/compositor_scroll.rs"]
mod scroll;

#[test]
fn live_firmware_scanout_preserves_wc_blit_and_skips_empty_notifications() {
    ipc::LIVE.set(true);
    let (fb, mut c) = scene();
    ipc::LIVE.set(false);
    assert!(c.live_scanout);
    assert!(!c.back_buffer.direct());
    c.try_enable_gmr();
    assert!(!c.gmr_active);
    let mut batch = Vec::new();
    for frame in 0..180 {
        let x = 1 + frame % 80;
        let y = frame % 40;
        c.layers[0].pixels[y * WIDTH as usize + x] = 0xff00_ff00 | frame as u32;
        c.add_damage(Rect::new(x as i32, y as i32, 1, 1));
        assert!(c.compose());
        assert!(!c.vram_dirty);
        c.drain_gpu_cmds(&mut batch);
        assert!(batch.is_empty());
        assert_eq!(fb[y * PITCH as usize + x], 0xff00_ff00 | frame as u32);
        assert_eq!(fb[y * PITCH as usize + WIDTH as usize], SENTINEL);
    }
    c.flush_cursor_region(&Rect::new(1, 1, 20, 20));
    assert!(c.gpu_cmds.is_empty());
    assert!(!c.vram_dirty);
    c.resize_fb(WIDTH, HEIGHT, PITCH * 4, 0);
    assert!(!c.live_scanout);
    c.damage_all();
    c.compose();
    c.drain_gpu_cmds(&mut batch);
    assert!(!batch.is_empty());
}

#[test]
fn rounded_frame_is_symmetric_straight_alpha_and_stable_across_presents() {
    use compositor::corners::{bottom, changed, title_row};
    for r in [10, 13, 15, 18, 20, 25, 30] {
        let w = WIDTH as usize;
        let h = HEIGHT as usize;
        let raw = vec![0xeeb4_93fb; w*h];
        let mut layer = raw.clone();
        let all = Rect::new(0, 0, WIDTH, HEIGHT);
        bottom(&mut layer, WIDTH, HEIGHT, r, all);
        let mut top = vec![u32::MAX; w];
        let mut edge_count = 0;
        for dy in 0..r {
            title_row(&mut top, dy, r, raw[0]);
            let i = (h-1-dy as usize)*w;
            assert_eq!(top, &layer[i..i+w]);
            assert!(top.iter().eq(top.iter().rev()));
            let mut last = 0;
            for x in 0..r as usize {
                let v = top[x];
                if v != 0 { assert_eq!(v & 0x00ff_ffff, raw[0] & 0x00ff_ffff); }
                assert!(v >= last && v <= raw[0]);
                if v != 0 && v != raw[0] { edge_count += 1; }
                last = v;
            }
        }
        assert!(edge_count > r);
        assert!(changed(&layer, &raw, WIDTH, HEIGHT, 0, r).is_none());
        for area in [Rect::new(0, 80, 8, 17), Rect::new(115, 77, 16, 20), Rect::new(60, 90, 8, 7)] {
            let initial = layer.clone();
            for _ in 0..25 {
                for y in area.y..area.bottom() {
                    let i = y as usize*w+area.x as usize;
                    layer[i..i+area.width as usize].copy_from_slice(&raw[i..i+area.width as usize]);
                }
                bottom(&mut layer, WIDTH, HEIGHT, r, area);
            }
            assert_eq!(layer, initial);
        }
        let mut new = raw.clone();
        // Changes in invisible corners must not inflate damage.
        new[w*h-1] = 0xffff_ffff;
        new[w*(h-2)+w/2] = 0xff00_ff00;
        let from = (h-5)*w;
        let delta = changed(&layer[from..], &new[from..], WIDTH, HEIGHT, HEIGHT-5, r).unwrap();
        assert_eq!((delta.x, delta.y, delta.width, delta.height), ((w/2) as i32, 3, 1, 1));
    }
}

#[test]
fn tiny_and_borderless_layers_never_lose_unrelated_pixels() {
    use compositor::corners::{bottom, changed};
    for w in 1..16 {
        for h in 1..16 {
            let raw = vec![0xffa4_f7ff; (w*h) as usize];
            let mut out = raw.clone();
            bottom(&mut out, w, h, 0, Rect::new(0,0,w,h));
            assert_eq!(raw, out);
            bottom(&mut out, w, h, 30, Rect::new(0,0,w,h));
            assert!(changed(&out,&raw,w,h,0,30).is_none());
        }
    }
}

#[path = "../system/compositor/compositor/src/desktop/drawing.rs"]
mod drawing;

#[test]
fn title_buttons_have_exact_diameter_symmetric_poles_and_no_duplicate_blending() {
    for diameter in [1u32, 2, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36] {
        let w = diameter + 4;
        let mut pixels = vec![0xff00_0000; (w * w) as usize];
        drawing::fill_disc(&mut pixels, w, w, 2, 2, diameter, 0x80ff_ffff);
        let at = |x: u32, y: u32| pixels[(y * w + x) as usize] & 255;
        let mut sum = 0;
        for y in 0..w {
            for x in 0..w {
                let v = at(x,y);
                assert_eq!(v, at(y,x));
                assert_eq!(v, at(w - x - 1,y));
                assert!(v <= 128);
                if x < 2 || y < 2 || x >= w-2 || y >= w-2 {
                    assert_eq!(v, 0);
                }
                sum += v;
            }
        }
        let area = std::f64::consts::PI * (diameter as f64 / 2.0).powi(2);
        assert!((sum as f64 / 128.0 - area).abs() < 1.0);
    }
}

#[test]
fn shadow_continues_through_transparent_corners_without_darkening_the_interior() {
    for rounded in [false, true] {
        let (fb, mut c) = scene();
        c.layers[0].pixels.fill(0xffffffff);
        // Transparent content exposes both the shadow and its cutout.
        let id = paint(&mut c, 30, 20, 64, 54, 0, true, 0);
        c.get_layer_mut(id).unwrap().rounded_frame = rounded;
        c.focused_layer_id = Some(id);
        c.damage_all();
        assert_frame(&fb, &mut c);
        let pixel = |x: usize, y: usize| c.back_buffer[y * WIDTH as usize + x];
        for y in [20, 73] {
            for x in [30, 93] {
                assert_eq!(pixel(x, y) != 0xffffffff, rounded, "corner at ({x},{y})");
            }
            assert_eq!(pixel(62, y), 0xffffffff);
        }
        assert_eq!(pixel(30, 47), 0xffffffff);
        assert_ne!(pixel(29, 47), 0xffffffff);
    }
}

/// The bright background must not shine through between a card and its shadow.
#[test]
fn card_corners_have_no_bright_rim() {
    use compositor::corners::{bottom, radius, solid, top};
    let (fb, mut c) = scene();
    c.layers[0].pixels.fill(0xffffffff);
    let id = paint(&mut c, 30, 20, 64, 54, 0xff000000, true, 0);
    let r = radius();
    let layer = c.get_layer_mut(id).unwrap();
    let all = Rect::new(0, 0, 64, 54);
    bottom(&mut layer.pixels, 64, 54, r, all);
    top(&mut layer.pixels, 64, 54, r, all);
    let coverage: Vec<u32> = layer.pixels.iter().map(|p| p >> 24).collect();
    c.focused_layer_id = Some(id);
    c.damage_all();
    assert_frame(&fb, &mut c);
    let mut edges = 0;
    for y in 0..54 {
        for x in (0..r as usize).chain(64 - r as usize..64) {
            let alpha = coverage[y * 64 + x];
            if alpha > 0 && alpha < 255 {
                edges += 1;
                let plain = 255 - alpha;
                let seen = c.back_buffer[(y + 20) * WIDTH as usize + x + 30] & 255;
                assert!(seen < plain, "no shadow below ({x},{y})");
            }
        }
    }
    assert!(edges > 20);
    // Glass keeps its cutout.
    let mut row = [0x80ff_ffff; 40];
    row[0] = 0x20ff_ffff;
    assert_eq!(solid(&row, (0, 40), 10), (0, 40));
}

#[test]
fn borderless_corners_keep_the_unblurred_shadow_across_damage() {
    fn frame(radius: u32) -> Vec<u32> {
        let (fb, mut c) = scene();
        let id = paint(&mut c, 30, 20, 64, 54, 0x80555555, true, radius);
        let layer = c.get_layer_mut(id).unwrap();
        for row in [0, 53] {
            let pixels = &mut layer.pixels[row * 64..(row + 1) * 64];
            pixels[..8].fill(0);
            pixels[55..].fill(0);
        }
        c.damage_all();
        assert_frame(&fb, &mut c);
        for (x, y) in [(30, 20), (93, 73), (30, 73), (93, 20)] {
            c.add_damage(Rect::new(x, y, 2, 1));
            assert_frame(&fb, &mut c);
        }
        c.back_buffer.to_vec()
    }
    let plain = frame(0);
    let blurred = frame(7);
    for row in [20, 73] {
        let start = row * WIDTH as usize + 30;
        assert_eq!(plain[start..start + 8], blurred[start..start + 8]);
        assert_eq!(plain[start + 55..start + 64], blurred[start + 55..start + 64]);
        assert_ne!(plain[start + 32], blurred[start + 32]);
    }
}

#[test]
fn secondary_scanout_preserves_rounded_corners() {
    fn frame(blur: u32, rotation: u8) -> Vec<u32> {
        let (_primary, mut c) = scene();
        let mut fb = vec![SENTINEL; (PITCH * HEIGHT) as usize];
        c.outputs.push(compositor::Output {
            id: 1,
            virtual_x: WIDTH as i32,
            virtual_y: 0,
            fb_ptr: fb.as_mut_ptr(),
            fb_width: WIDTH,
            fb_height: HEIGHT,
            fb_pitch: PITCH * 4,
            back_buffer: vec![0; (WIDTH * HEIGHT) as usize],
            damage: Rect::new(0, 0, WIDTH, HEIGHT),
            primary: false,
            mirror_of: None,
            scale_percent: 150,
            rotation,
        });
        let id = paint(&mut c, WIDTH as i32 + 30, 20, 64, 54, 0x80555555, true, blur);
        let layer = c.get_layer_mut(id).unwrap();
        for row in [0, 53] {
            let pixels = &mut layer.pixels[row * 64..(row + 1) * 64];
            pixels[..8].fill(0);
            pixels[56..].fill(0);
        }
        c.render_secondary_outputs();
        assert!(fb.chunks_exact(PITCH as usize).all(|row|
            row[WIDTH as usize..].iter().all(|&pixel| pixel == SENTINEL)));
        fb
    }
    for rotation in [0, 2] {
        let plain = frame(0, rotation);
        let blurred = frame(7, rotation);
        for y in [20, 73] {
            let index = |x: u32| if rotation == 0 {
                (y * PITCH + x) as usize
            } else {
                ((HEIGHT - 1 - y) * PITCH + WIDTH - 1 - x) as usize
            };
            for x in (30..38).chain(86..94) {
                assert_ne!(plain[index(x)], SENTINEL);
                assert_eq!(plain[index(x)], blurred[index(x)]);
            }
            assert_ne!(plain[index(62)], blurred[index(62)]);
        }
    }
}

fn beside(fb: &mut [u32], rotation: u8) -> compositor::Output {
    compositor::Output {
        id: 1, virtual_x: WIDTH as i32, virtual_y: 0, fb_ptr: fb.as_mut_ptr(),
        fb_width: WIDTH, fb_height: HEIGHT, fb_pitch: PITCH * 4,
        back_buffer: vec![0; (WIDTH * HEIGHT) as usize],
        damage: Rect::new(0, 0, WIDTH, HEIGHT),
        primary: false, mirror_of: None, scale_percent: 100, rotation,
    }
}

#[test]
fn secondary_scanout_follows_changes_the_primary_does_not_show() {
    let (_primary, mut c) = scene();
    let mut fb = vec![SENTINEL; (PITCH * HEIGHT) as usize];
    c.outputs.push(beside(&mut fb, 0));
    let id = paint(&mut c, WIDTH as i32 + 30, 20, 40, 30, 0xFF336699, true, 0);
    c.compose();
    c.render_secondary_outputs();
    let at = (30 * PITCH + 40) as usize;
    assert_eq!(fb[at], 0xFF336699);

    // One changed letter in a window of the second screen.
    c.get_layer_mut(id).unwrap().pixels[10 * 40 + 10] = 0xFFFFFFFF;
    c.add_layer_damage(id, Rect::new(WIDTH as i32 + 40, 30, 1, 1));
    assert!(!c.compose(), "nothing to show on the primary");
    let before = fb.clone();
    c.render_secondary_outputs();
    let changed: Vec<_> = (0..fb.len()).filter(|&i| fb[i] != before[i]).collect();
    assert_eq!(changed, [at]);

    // Without a change nothing is sent to the screen.
    let sent = display::FLUSHED.get();
    c.compose();
    c.render_secondary_outputs();
    assert_eq!(display::FLUSHED.get(), sent);
}

#[test]
fn secondary_scanout_moves_to_its_new_image_after_mirroring() {
    let (_fb, mut c) = scene();
    let mut old = vec![SENTINEL; (PITCH * HEIGHT) as usize];
    c.outputs.push(beside(&mut old, 0));
    c.damage_all();
    c.compose();
    c.render_secondary_outputs();
    assert_ne!(old[0], SENTINEL);

    // A mirror keeps what it had.
    let mut second = display::Info { id: 1, mirror: true, ..Default::default() };
    display::SECOND.set(Some(second));
    assert!(c.refresh_outputs().is_empty());
    assert_eq!(c.outputs[1].fb_ptr, old.as_mut_ptr());

    // Then it extends the desktop with another image of another size.
    let (width, height, pitch) = (WIDTH - 30, HEIGHT - 20, PITCH - 30);
    let mut new = vec![SENTINEL; (pitch * height) as usize];
    second = display::Info { id: 1, width, height, pitch: pitch * 4,
        fb_addr: new.as_mut_ptr() as usize, ..Default::default() };
    display::SECOND.set(Some(second));
    old.fill(SENTINEL);
    assert!(c.refresh_outputs().is_empty());
    c.render_secondary_outputs();
    assert!(old.iter().all(|&p| p == SENTINEL), "painted into the old image");
    for row in new.chunks_exact(pitch as usize) {
        assert!(row[..width as usize].iter().all(|&p| p != SENTINEL));
        assert!(row[width as usize..].iter().all(|&p| p == SENTINEL));
    }
    display::SECOND.set(None);
}

#[test]
fn secondary_scanout_repaints_parts_like_the_whole() {
    let mut seed = 7u32;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) % n
    };
    for rotation in [0, 2] {
        let (_primary, mut c) = scene();
        let mut fb = vec![SENTINEL; (PITCH * HEIGHT) as usize];
        c.outputs.push(beside(&mut fb, rotation));
        let left = WIDTH as i32;
        let ids = [
            paint(&mut c, left - 20, 5, 70, 60, 0xFF204060, true, 0),
            paint(&mut c, left + 25, 15, 50, 40, 0x80808080, true, 5),
            paint(&mut c, left + 60, 30, 45, 50, 0xFFC0A020, true, 0),
            paint(&mut c, left + 40, 60, 60, 20, 0x60FFFFFF, false, 9),
        ];
        for step in 0..600 {
            let id = ids[next(4) as usize];
            match next(6) {
                0 => c.move_layer(id, left - 40 + next(150) as i32, next(100) as i32 - 10),
                1 => c.raise_layer(id),
                2 => {
                    let shown = c.get_layer(id).unwrap().visible;
                    c.set_layer_visible(id, !shown);
                }
                3 => c.set_focused_layer(Some(id)),
                _ => {
                    let layer = c.get_layer_mut(id).unwrap();
                    let (x, y) = (next(layer.width), next(layer.height));
                    let alpha = layer.pixels[0] & 0xFF000000;
                    layer.pixels[(y * layer.width + x) as usize] = alpha | next(1 << 24);
                    let place = Rect::new(layer.x + x as i32, layer.y + y as i32, 1, 1);
                    c.add_layer_damage(id, place);
                }
            }
            c.compose();
            c.render_secondary_outputs();
            let parts = fb.clone();
            c.outputs[1].damage = Rect::new(0, 0, WIDTH, HEIGHT);
            c.render_secondary_outputs();
            assert!(parts == fb, "step {step}, rotation {rotation}");
        }
    }
}

#[test]
fn secondary_scanout_draws_shadows_on_the_windows_below() {
    let frame = |shadow: bool, clip: Option<Rect>| {
        let (_primary, mut c) = scene();
        let mut fb = vec![SENTINEL; (PITCH * HEIGHT) as usize];
        c.outputs.push(compositor::Output {
            id: 1, virtual_x: WIDTH as i32, virtual_y: 0, fb_ptr: fb.as_mut_ptr(),
            fb_width: WIDTH, fb_height: HEIGHT, fb_pitch: PITCH * 4,
            back_buffer: vec![0; (WIDTH * HEIGHT) as usize], damage: Rect::new(0, 0, WIDTH, HEIGHT),
            primary: false, mirror_of: None, scale_percent: 100, rotation: 0,
        });
        paint(&mut c, WIDTH as i32, 0, WIDTH, HEIGHT, 0xFFFFFFFF, true, 0);
        let above = paint(&mut c, WIDTH as i32 + 30, 20, 40, 30, 0xFF336699, true, 0);
        let layer = c.get_layer_mut(above).unwrap();
        layer.has_shadow = shadow;
        layer.clip = clip;
        c.render_secondary_outputs();
        fb
    };
    let below = (52 * PITCH + 50) as usize;
    assert_eq!(frame(false, None)[below], 0xFFFFFFFF);
    assert_ne!(frame(true, None)[below], 0xFFFFFFFF);
    // A layer that belongs to the primary leaves nothing here.
    let fb = frame(true, Some(Rect::new(0, 0, WIDTH, HEIGHT)));
    assert!(fb.chunks_exact(PITCH as usize).all(|row| row[..WIDTH as usize].iter().all(|&p| p == 0xFFFFFFFF)));
}

#[test]
fn decorated_blur_respects_the_scaled_frame_mask() {
    use compositor::corners::{bottom, radius, title_row};
    fn frame(blur: u32) -> (Vec<u32>, Vec<u32>) {
        let (fb, mut c) = scene();
        let id = paint(&mut c, 30, 20, 64, 54, 0x80555555, true, blur);
        let layer = c.get_layer_mut(id).unwrap();
        layer.rounded_frame = true;
        for row in 0..radius() as usize {
            title_row(&mut layer.pixels[row * 64..(row + 1) * 64], row as u32, radius(), 0x80555555);
        }
        bottom(&mut layer.pixels, 64, 54, radius(), Rect::new(0, 0, 64, 54));
        let mask = layer.pixels.clone();
        c.damage_all();
        assert_frame(&fb, &mut c);
        (mask, c.back_buffer.to_vec())
    }
    for scale in [100, 125, 150, 200, 250] {
        desktop::theme::SCALE.set(scale);
        let (mask, plain) = frame(0);
        let (_, blurred) = frame(7);
        for (i, &color) in mask.iter().enumerate() {
            if color == 0 {
                let j = (20 + i / 64) * WIDTH as usize + 30 + i % 64;
                assert_eq!(plain[j], blurred[j], "scale {scale}, pixel {i}");
            }
        }
        let middle = 47 * WIDTH as usize + 62;
        assert_ne!(plain[middle], blurred[middle]);
    }
    desktop::theme::SCALE.set(100);
}

#[test]
fn large_rounded_client_matches_full_repaint_with_overlay_and_alpha_hole() {
    let (w, h) = (800, 480);
    let mut fb = vec![0u32; (w * h * 2) as usize];
    let mut c = Compositor::new(fb.as_mut_ptr(), w, h, w * 4);
    let bg = c.add_layer(0, 0, w, h, true);
    c.get_layer_mut(bg).unwrap().pixels.fill(0xff314268);
    let id = paint(&mut c, 60, 40, 680, 400, 0xff2481ee, true, 0);
    paint(&mut c, 43, 120, 713, 45, 0x7f875432, false, 0);
    c.compose();
    for alpha in [255u32, 127, 0] {
        let p = &mut c.get_layer_mut(id).unwrap().pixels;
        p[0] = 0;
        p[399 * 680 + 679] = 0x80203369;
        p[200 * 680 + 340] = (alpha << 24) | 0xaace47;
        c.add_damage(Rect::new(60, 40, 680, 400));
        c.compose();
        let actual = c.back_buffer.to_vec();
        c.add_damage(Rect::new(0, 0, w, h));
        c.compose();
        assert!(actual[..] == c.back_buffer[..], "different output at alpha {alpha}");
    }
}

#[test]
fn direct_window_edges_match_full_repaint_over_repeated_frames() {
    let (w, h) = (800, 480);
    let mut fb = vec![SENTINEL; (w * h) as usize];
    ipc::DIRECT.set(true);
    let mut c = Compositor::new(fb.as_mut_ptr(), w, h, w * 4);
    ipc::DIRECT.set(false);
    assert!(c.back_buffer.direct());
    let bg = c.add_layer(0, 0, w, h, true);
    c.get_layer_mut(bg).unwrap().pixels.fill(0xff1552bd);
    let id = paint(&mut c, 61, 43, 679, 391, 0xff2481ee, true, 0);
    // Overlays and shadows intersect both strips at nonzero offsets.
    paint(&mut c, 43, 121, 713, 45, 0x7f875432, true, 0);
    c.compose();
    for frame in 0..12 {
        let p = &mut c.get_layer_mut(id).unwrap().pixels;
        p.fill(0xffcca100 + frame);
        p[0] = 0;
        p[390 * 679 + 678] = 0x80203369;
        p[195 * 679 + 7] = 0x405117cb;
        p[162 * 679 + 670] = 0;
        c.add_damage(Rect::new(61, 43, 679, 391));
        assert!(c.compose());
        let actual = c.back_buffer.to_vec();
        c.damage_all();
        assert!(c.compose());
        assert!(actual[..] == c.back_buffer[..], "frame {frame}");
    }
}

#[test]
fn live_scanout_blits_preserve_clipping_padding_and_fallback() {
    use std::cell::Cell;
    const STRIDE: usize = 336;
    const W: usize = 320;
    const H: usize = 240;
    thread_local! {
        static FB: Cell<*mut u32> = const {Cell::new(std::ptr::null_mut())};
        static LAST: Cell<u32> = const {Cell::new(0)};
        static STATUS: Cell<u32> = const {Cell::new(1)};
    }
    fn emulate(cmd: [u32; 9]) -> u32 {
        let [kind, x, y, a, b, c, d, _, flags] = cmd.map(|v| v as usize);
        assert_eq!(flags, 1);
        LAST.set(kind as u32);
        if STATUS.get() != 1 {
            return STATUS.get();
        }
        // The compositor owns a raw pointer to this allocation. No test
        // reference overlaps this synchronous mock driver call.
        let fb = unsafe { std::slice::from_raw_parts_mut(FB.get(), STRIDE * H) };
        match kind {
            2 => {
                for i in y..y + b {
                    fb[i * STRIDE + x..i * STRIDE + x + a].fill(c as u32);
                }
            }
            3 => {
                for i in 0..d {
                    let src = (y + i) * STRIDE + x;
                    fb.copy_within(src..src + c, (b + i) * STRIDE + a);
                }
            }
            _ => panic!(),
        }
        1
    }
    ipc::LIVE.set(true);
    ipc::BLITTER.set(Some(emulate));
    let mut fb = vec![SENTINEL; STRIDE * H];
    FB.set(fb.as_mut_ptr());
    let mut comp = Compositor::new(fb.as_mut_ptr(), W as u32, H as u32, STRIDE as u32 * 4);
    let rect = Rect::new(-8, 8, 300, 224);
    for (status, operation, variant) in [
        (1, 2, 0),
        (1, 3, 1),
        (1, 0, 2),
        (0, 3, 1),
        (1, 2, 0),
        (u32::MAX, 2, 0),
        (1, 0, 0),
    ] {
        fb.fill(SENTINEL);
        STATUS.set(status);
        LAST.set(0);
        comp.back_buffer.fill(0xff754723);
        if variant == 1 {
            for y in 0..H {
                comp.back_buffer[y * W + 70] = y as u32 % 112;
            }
        } else if variant == 2 {
            comp.back_buffer[35 * W + 70] = 123;
        }
        comp.flush_region(&rect, 0);
        assert_eq!(LAST.get(), operation);
        for y in 0..H {
            for x in 0..STRIDE {
                let expected = if (8..232).contains(&y) && x < 292 {
                    comp.back_buffer[y * W + x]
                } else {
                    SENTINEL
                };
                assert_eq!(fb[y * STRIDE + x], expected, "x={x} y={y}");
            }
        }
    }
    ipc::BLITTER.set(None);
    ipc::LIVE.set(false);
    FB.set(std::ptr::null_mut());
}

#[test]
fn shadow_patch_is_seamless_soft_and_independent_of_the_window_size() {
    use compositor::shadow::{Shadow, Style};
    for (scale, light) in [(1, true), (1, false), (2, false), (3, true)] {
        let style = Style { spread: 30 * scale, offset: 10 * scale, radius: 10 * scale, line: scale, light };
        let big = Shadow::new(900, 700, style);
        for (w, h) in [(900u32, 700u32), (333, 700), (64, 48), (1, 1), (900, 31)] {
            let s = Shadow::new(w, h, style);
            let (fw, fh) = (w as i32 + 2 * style.spread, h as i32 + 2 * style.spread);
            for focused in [true, false] {
                for y in 0..fh {
                    let row = s.row(y, focused);
                    for x in 0..fw {
                        assert_eq!(s.at(row, x), s.at(row, fw - 1 - x));
                    }
                    // The outermost pixels must not end in a visible edge.
                    assert!(s.at(row, 0) >> 24 <= 1);
                }
                for y in [0, fh - 1] {
                    let row = s.row(y, focused);
                    assert!((0..fw).all(|x| s.at(row, x) >> 24 <= 1));
                }
                if w > 300 && h == 700 {
                    for y in 0..fh {
                        for x in 0..150 {
                            assert_eq!(s.at(s.row(y, focused), x), big.at(big.row(y, focused), x));
                        }
                    }
                }
            }
        }
        // Light comes from above: more shadow below than over the window.
        let alpha = |y: i32| big.at(big.row(y, true), 400) >> 24;
        assert!(alpha(style.spread - style.offset + 700 + 6 * scale) > alpha(style.spread - style.offset - 6 * scale));
    }
}

#[test]
fn fading_layers_blend_with_their_shadow_and_return_unchanged() {
    let (fb, mut c) = scene();
    let id = paint(&mut c, 30, 20, 64, 54, 0xff555555, true, 0);
    c.damage_all();
    assert_frame(&fb, &mut c);
    let shown = c.back_buffer.to_vec();
    c.set_layer_opacity(id, 0);
    assert_frame(&fb, &mut c);
    let hidden = c.back_buffer.to_vec();
    assert_eq!(hidden, c.layers[0].pixels);
    c.set_layer_opacity(id, 128);
    assert_frame(&fb, &mut c);
    let i = 40 * WIDTH as usize + 50;
    let (a, b, m) = (shown[i] & 255, hidden[i] & 255, c.back_buffer[i] & 255);
    assert!((a.min(b)..=a.max(b)).contains(&m) && m.abs_diff((a + b) / 2) <= 2);
    c.set_layer_opacity(id, 255);
    assert_frame(&fb, &mut c);
    assert_eq!(c.back_buffer.to_vec(), shown);
}

#[test]
fn windows_return_to_their_place_with_the_old_scale() {
    use work_area::Home;
    let key = |r: Rect| (r.x, r.y, r.width, r.height);
    let first = Rect::new(32, 68, 960, 626);
    let mut home = Home::before(None, first, 100);
    assert_eq!(key(home.at_scale(200)), (32, 68, 1920, 1252));
    // Smaller at 200 %, then back over 150 %.
    home.fitted = Rect::new(0, 50, 1024, 514);
    let mut home = Home::before(Some(home), Rect::new(0, 50, 1024, 514), 200);
    assert_eq!(key(home.at_scale(150)), (32, 68, 1440, 939));
    home.fitted = Rect::new(0, 38, 1024, 600);
    let home = Home::before(Some(home), Rect::new(0, 38, 1024, 600), 150);
    assert_eq!(key(home.at_scale(100)), (32, 68, 960, 626));
    // Moved in the meantime: this is the place that counts now.
    let home = Home::before(Some(home), Rect::new(10, 38, 800, 400), 200);
    assert_eq!(key(home.at_scale(100)), (10, 38, 400, 200));
}

#[test]
fn hidden_banners_stay_parked_and_dialogs_do_not_count_as_hidden() {
    // A hidden notification at 100 and at 200 percent.
    assert!(work_area::parked(Rect::new(-10_000, -10_000, 340, 86)));
    assert!(work_area::parked(Rect::new(-20_000, -20_000, 680, 172)));
    // A dialog beyond the right edge after the desktop became smaller.
    assert!(!work_area::parked(Rect::new(1500, 900, 564, 300)));
    assert!(!work_area::parked(Rect::new(-20, 40, 564, 300)));
}

/// A layer that fades is as transparent on the second screen as on the first.
#[test]
fn secondary_scanout_draws_fading_layers() {
    let (_primary, mut c) = scene();
    let mut fb = vec![SENTINEL; (PITCH * HEIGHT) as usize];
    c.outputs.push(beside(&mut fb, 0));
    let id = paint(&mut c, WIDTH as i32 + 10, 10, 40, 30, 0xFFFFFFFF, false, 0);
    let at = (20 * PITCH + 20) as usize;
    let mut last = 0;
    for opacity in [0, 90, 180, 255] {
        c.set_layer_opacity(id, opacity);
        c.compose();
        c.render_secondary_outputs();
        let red = fb[at] >> 16 & 255;
        assert!(opacity == 0 || red > last, "{opacity}: {red} after {last}");
        last = red;
    }
    assert_eq!(fb[at] & 0xFFFFFF, 0xFFFFFF);
}

#[test]
fn a_layer_goes_directly_below_another_one() {
    let (_fb, mut c) = scene();
    let low = paint(&mut c, 10, 10, 30, 30, 0xFF0000FF, false, 0);
    let high = paint(&mut c, 10, 10, 20, 30, 0xFF00FF00, false, 0);
    let new = paint(&mut c, 10, 10, 30, 30, 0xFFFF0000, false, 0);
    c.place_below(new, high);
    c.compose();
    let order: Vec<u32> = c.layers.iter().map(|l| l.id).collect();
    assert_eq!(order[order.len() - 3..], [low, new, high]);
    c.place_below(low, 9999);
    assert_eq!(c.layers.last().unwrap().id, low);
}

#[test]
fn zones_at_the_edges_of_every_screen() {
    use snap_zones::{place, zone, Reach, Zone};
    let reach = Reach { side: 20, top: 6, corner: 56 };
    let (left, right) = (Rect::new(0, 0, 1600, 900), Rect::new(1600, 0, 1280, 800));
    let alone = |at| zone(left, core::iter::empty(), at, reach);
    assert_eq!(alone((0, 400)), Some(Zone::Left));
    assert_eq!(alone((19, 400)), Some(Zone::Left));
    assert_eq!(alone((20, 400)), None);
    assert_eq!(alone((1599, 400)), Some(Zone::Right));
    assert_eq!(alone((3, 10)), Some(Zone::TopLeft));
    assert_eq!(alone((1599, 899)), Some(Zone::BottomRight));
    assert_eq!(alone((800, 0)), Some(Zone::Full));
    assert_eq!(alone((800, 899)), None);
    // Between two screens is a way through.
    let two = |screen, other, at| zone(screen, core::iter::once(other), at, reach);
    assert_eq!(two(left, right, (1599, 400)), None);
    assert_eq!(two(right, left, (1600, 400)), None);
    assert_eq!(two(right, left, (2879, 400)), Some(Zone::Right));
    // The second screen is lower. Beside it nothing is behind the edge.
    assert_eq!(two(left, right, (1599, 850)), Some(Zone::BottomRight));

    let area = Rect::new(0, 25, 1601, 801);
    let parts = [Zone::TopLeft, Zone::TopRight, Zone::BottomLeft, Zone::BottomRight].map(|z| place(area, z));
    for (i, a) in parts.iter().enumerate() {
        assert!(area.fully_contains(a));
        assert!(parts[i + 1..].iter().all(|b| a.intersect(b).is_none()));
    }
    assert_eq!(place(area, Zone::Full), area);
}

#[test]
fn preview_pane_is_symmetric_and_reaches_its_place() {
    use snap_zones::{between, paint};
    let (from, to) = (Rect::new(40, 60, 300, 200), Rect::new(6, 31, 788, 860));
    assert_eq!(between(from, to, 0.0), from);
    assert_eq!(between(from, to, 1.0), to);
    for (w, h) in [(1, 1), (3, 9), (24, 24), (90, 61)] {
        let mut pixels = vec![SENTINEL; (w * h) as usize];
        paint(&mut pixels, (w, h), 10, 2, 0x40C8CCD4, 0xA6E4E6EA);
        assert!(pixels.iter().all(|&p| p != SENTINEL));
        for y in 0..h {
            for x in 0..w {
                let p = |x: u32, y: u32| pixels[(y * w + x) as usize];
                assert_eq!(p(x, y), p(w - 1 - x, y));
                assert_eq!(p(x, y), p(x, h - 1 - y));
            }
        }
        if w == 90 {
            assert_eq!(pixels[0] >> 24, 0);
            assert_eq!(pixels[(30 * w) as usize], 0xA6E4E6EA);
            assert_eq!(pixels[(30 * w + 45) as usize], 0x40C8CCD4);
        }
    }
}

#[test]
fn window_pictures_shrink_without_losing_colour_or_leaving_the_source() {
    use snap_zones::shrink;
    let plain = vec![0xFF3C78B4u32; 90 * 61];
    let ramp: Vec<u32> = (0..90 * 61).map(|i| 0xFF000000 | (i % 90) * 2).collect();
    for to in [(90, 61), (89, 60), (45, 30), (7, 5), (1, 1), (200, 3)] {
        let mut out = vec![SENTINEL; (to.0 * to.1) as usize];
        shrink(&plain, (90, 61), &mut out, to);
        assert!(out.iter().all(|&p| p == 0xFF3C78B4), "{to:?}");
        shrink(&ramp, (90, 61), &mut out, to);
        assert!(out[..to.0 as usize].windows(2).all(|p| p[0] <= p[1]), "{to:?}");
    }
    let mut same = vec![0; 90 * 61];
    shrink(&ramp, (90, 61), &mut same, (90, 61));
    assert!(same == ramp);
    // A picture that does not fit its size is left alone.
    let mut out = [SENTINEL; 4];
    shrink(&plain[1..], (90, 61), &mut out, (2, 2));
    assert_eq!(out, [SENTINEL; 4]);
}

#[test]
fn scanout_requires_a_confirmed_page() {
    let (fb, mut c) = scene();
    ipc::PAGE.set(Some(1));
    c.try_enable_gmr();
    assert!(c.hw_double_buffer);
    assert_eq!(c.current_page, 1);
    assert_frame(&fb, &mut c);
    assert_eq!(ipc::PAGE.get(), Some(0));
    ipc::BUSY.set(true);
    paint(&mut c, 5, 6, 8, 9, 0xffaa8833, false, 0);
    assert_frame(&fb, &mut c);
    assert_eq!(c.current_page, 0);
    ipc::BUSY.set(false);
    paint(&mut c, 40, 35, 7, 5, 0xffaabbcc, false, 0);
    assert_frame(&fb, &mut c);
    assert_eq!(ipc::PAGE.get(), Some(1));
    ipc::PAGE.set(Some(0));
    c.resize_fb(WIDTH, HEIGHT, PITCH * 4, 0);
    assert_eq!(c.current_page, 0);
    assert!(!c.damage.is_empty());
    assert_frame(&fb, &mut c);
    ipc::PAGE.set(None);
    c.resize_fb(WIDTH, HEIGHT, PITCH * 4, 0);
    assert!(!c.hw_double_buffer);
}

#[test]
fn cursor_is_published_with_the_frame_and_repaired_on_reuse() {
    let (fb, mut c) = scene();
    ipc::PAGE.set(Some(0));
    c.try_enable_gmr();
    assert!(c.compose());
    c.back_buffer[0] = 0xffaa7733;
    c.flush_cursor_region(&Rect::new(0, 0, 1, 1));
    assert!(fb.iter().all(|&p| p == SENTINEL));
    c.finish_scanout();
    assert_eq!(ipc::PAGE.get(), Some(1));
    assert_eq!(fb[(PITCH * HEIGHT) as usize], 0xffaa7733);
    c.add_overlay_damage(Rect::new(0, 0, 1, 1));
    assert_frame(&fb, &mut c);
    paint(&mut c, 50, 40, 4, 3, 0xffaaaaee, false, 0);
    assert_frame(&fb, &mut c);
    assert_eq!(ipc::PAGE.get(), Some(1));
}
