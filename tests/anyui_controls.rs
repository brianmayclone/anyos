//! rustc --edition 2021 --test tests/anyui_controls.rs -o build/anyui-controls
//! Host-side geometry and motion checks. Paint into librender directly
//! because the anyOS DLL table and compositor are absent on the host.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
#[path = "../libs/stdlib/src/json.rs"]
mod json;
mod process {
    pub fn getuid() -> u16 { 7 }
    pub fn desktop_session() -> Option<u32> { Some(65543) }
}
mod hashmap {
    pub use std::collections::HashMap;
}
#[path = "ai/semantic.rs"]
mod semantic_tests;
use semantic_tests::{state, AnyuiState};
#[path = "../libs/libanyui/src/dpi.rs"]
mod dpi;
#[path = "../libs/libanyui/src/controls/button.rs"]
mod button;
#[path = "../libs/libanyui/src/controls/checkbox.rs"]
mod checkbox;
#[path = "../libs/libanyui/src/controls/chrome.rs"]
pub mod chrome;
#[path = "../libs/libanyui/src/controls/textfield.rs"]
pub mod textfield;
#[path = "../libs/librender/src/color.rs"]
mod color;
#[path = "../libs/libanyui/src/control.rs"]
mod control;
#[path = "../libs/libanyui/src/motion.rs"]
mod motion;
#[path = "../libs/libanyui/src/controls/radio_button.rs"]
mod radio_button;
#[path = "../libs/librender/src/rect.rs"]
mod rect;
#[path = "../libs/librender/src/renderer.rs"]
mod renderer;
#[path = "../libs/librender/src/surface.rs"]
mod surface;
#[path = "../libs/libanyui/src/theme.rs"]
mod theme;
#[path = "../libs/libanyui/src/controls/toggle.rs"]
mod toggle;
fn mark_needs_repaint() {}
mod syscall {
    pub fn open(_: &str, _: u32) -> u32 {
        u32::MAX
    }
    pub fn close(_: u32) {}
    pub fn read(_: u32, _: &mut [u8]) -> u32 {
        0
    }
}
mod controls {
    pub use crate::{chrome, textfield};
    pub mod expander {
        pub const HEADER_HEIGHT: u32 = 30;
    }
    pub mod scroll_view {
        use crate::control::Control;
        pub fn viewport_size(_: &[Box<dyn Control>], _: u32) -> (u32, u32) {
            unreachable!()
        }
        pub fn scroll_offsets(_: &[Box<dyn Control>], _: u32) -> (i32, i32) {
            unreachable!()
        }
    }
}
mod compositor {
    pub fn clipboard_get() -> Option<Vec<u8>> {
        unreachable!()
    }
    pub fn clipboard_set(_: &[u8]) {
        unreachable!()
    }
}
#[path = "../libs/libanyui/src/controls/radio_group.rs"]
mod radio_group;
mod draw {
    use crate::{color::Color, rect::Rect, renderer::Renderer, surface::RenderSurface, theme};
    pub struct Surface(pub *mut u32, pub u32, pub u32);
    pub struct Bounds {
        pub x: i32,
        pub y: i32,
        pub w: u32,
        pub h: u32,
    }
    thread_local! {
        pub static CAPTION: std::cell::Cell<(i32,i32,u16,u16)> = const {std::cell::Cell::new((0,0,0,0))};
        pub static CLIP: std::cell::Cell<(i32,i32,u32,u32)> = const {std::cell::Cell::new((0,0,0,0))};
    }
    impl Surface {
        pub fn with_clip(&self, x: i32, y: i32, w: u32, h: u32) -> Self {
            CLIP.set((x, y, w, h));
            Self(self.0, self.1, self.2)
        }
    }
    pub fn scale_bounds(ax: i32, ay: i32, x: i32, y: i32, w: u32, h: u32) -> Bounds {
        let (x, w) = crate::dpi::span(ax + x, w, theme::scale_factor());
        let (y, h) = crate::dpi::span(ay + y, h, theme::scale_factor());
        Bounds { x, y, w, h }
    }
    pub fn scale_font(n: u16) -> u16 {
        theme::scale(n as u32) as u16
    }
    pub fn fill_rect(s: &Surface, x: i32, y: i32, w: u32, h: u32, c: u32) {
        fill_rounded_rect(s, x, y, w, h, 0, c)
    }
    pub fn fill_rounded_rect(s: &Surface, x: i32, y: i32, w: u32, h: u32, r: u32, c: u32) {
        let mut surface = unsafe { RenderSurface::from_raw(s.0, s.1, s.2) };
        Renderer::new(&mut surface).fill_rounded_rect_aa_clipped(
            Rect::new(x, y, w, h),
            r as i32,
            Color::from_u32(c),
            Rect::new(0, 0, s.1, s.2),
        );
    }
    pub fn draw_shadow_rounded_rect(
        _: &Surface,
        _: i32,
        _: i32,
        _: u32,
        _: u32,
        _: i32,
        _: i32,
        _: i32,
        _: i32,
        _: u32,
    ) {
        unreachable!()
    }
    pub fn draw_rounded_border(_: &Surface, _: i32, _: i32, _: u32, _: u32, _: u32, _: u32) {
        unreachable!()
    }
    // Predictable font metrics verify sizing without depending on the DLL.
    pub fn measure_text_ex(_: &[u8], font_id: u16, size: u16) -> (u32, u32) {
        assert_eq!(font_id, 7);
        (size as u32 * 3, size as u32 + 3)
    }
    pub fn draw_text_ex(_: &Surface, x: i32, y: i32, _: u32, _: &[u8], font_id: u16, size: u16) {
        CAPTION.set((x, y, font_id, size));
    }
    pub fn text_width_n_at(_: &[u8], n: usize, _: u16) -> u32 {
        n as u32 * 8
    }
    pub fn text_hit_test(_: &[u8], _: i32, _: u16) -> usize {
        unreachable!()
    }
    pub fn draw_text_sized(_: &Surface, _: i32, _: i32, _: u32, _: &[u8], _: u16) {
        unreachable!()
    }
}
use control::{Control, ControlBase, TextControlBase};
#[test]
fn shared_clock_idles_reverses_and_wraps() {
    let mut clock = motion::Clock::default();
    let mut tween = motion::Tween::default();
    let now = u32::MAX - 30;
    assert_eq!(clock.wait_ms(now), None);
    assert!(!tween.advance(now, false, 152).active);
    let step = tween.advance(now, true, 152);
    clock.finish(now, false, step.active);
    assert_eq!(clock.wait_ms(now + 4), Some(12));
    clock.finish(now + 4, false, true);
    assert_eq!(clock.wait_ms(now + 16), Some(0));
    let middle = now.wrapping_add(76);
    tween.advance(middle, true, 152);
    let value = tween.value(false);
    assert!((126..=129).contains(&value));
    tween.advance(middle, false, 152);
    assert_eq!(tween.value(false), value);
    let step = tween.advance(middle + 90, false, 152);
    assert!(step.changed && !step.active);
    clock.finish(middle + 90, true, step.active);
    assert_eq!(clock.wait_ms(middle + 90), None);
    assert_eq!(tween.value(true), 0);
}
#[test]
fn control_pixels_stay_in_bounds_at_fractional_and_high_dpi() {
    const W: usize = 1120;
    const H: usize = 800;
    let mut pixels = vec![0u32; W * H];
    let surface = draw::Surface(pixels.as_mut_ptr(), W as u32, H as u32);
    for (row, scale) in [100, 125, 150, 200, 300].into_iter().enumerate() {
        unsafe { theme::test_scale(scale) };
        for light in [false, true] {
            theme::set_theme(light);
            let palette = theme::colors();
            let top = (row * 2 + light as usize) * 80;
            pixels[top * W..(top + 80) * W].fill(palette.window_bg);
            let by = theme::unscale((top + 4) as i32);
            let base = |x, w| TextControlBase::new(ControlBase::new(1, 0, x, by, w, 24));
            for n in 0..3 {
                let mut t = toggle::Toggle::new(base(6 + n * 46, 44));
                t.advance_motion(0);
                t.handle_click(0, 0, 1);
                assert_eq!(t.state_val(), 1);
                t.advance_motion(1);
                t.advance_motion(1 + n as u32 * 76);
                t.render(&surface, 0, 0);
            }
            for state in 0..=1 {
                let mut c = checkbox::Checkbox::new(base(150 + state * 24, 20));
                c.set_state(state as u32);
                c.render(&surface, 0, 0);
                let mut r = radio_button::RadioButton::new(base(205 + state * 24, 20));
                r.set_state(state as u32);
                r.render(&surface, 0, 0);
                let mut b = button::Button::new(base(260 + state * 54, 48));
                if state == 1 {
                    b.set_color(palette.accent);
                }
                b.render(&surface, 0, 0);
            }
            for y in top..top + 80 {
                for x in 0..W {
                    if pixels[y * W + x] == palette.window_bg {
                        continue;
                    }
                    assert!(
                        x < theme::scale(363) as usize
                            && y >= top + 2
                            && y < top + 6 + theme::scale(24) as usize
                    );
                }
            }
            let center = theme::scale_i32(by) + theme::scale(12) as i32;
            for (x, n) in [(20, 0), (28, 1), (36, 2)] {
                let i = center as usize * W + theme::scale(x + n * 46) as usize;
                assert_eq!(pixels[i], palette.toggle_thumb);
            }
        }
    }
    unsafe { theme::test_scale(150) };
    let mut button_pixels = vec![0u32; 256 * 96];
    let button_surface = draw::Surface(button_pixels.as_mut_ptr(), 256, 96);
    let mut text = TextControlBase::new(ControlBase::new(1, 0, 4, 8, 90, 28)).with_text(b"Sample");
    text.text_style.font_id = 7;
    text.text_style.font_size = 14;
    text.base.auto_size = true;
    let button = button::Button::new(text);
    button.render(&button_surface, 0, 0);
    // 42 logical glyph pixels + 34 logical padding, scaled exactly once.
    assert_eq!(draw::CLIP.get(), (6, 12, 114, 42));
    assert_eq!(draw::CAPTION.get(), (31, 21, 7, 21));
    if let Ok(path) = std::env::var("ANYUI_PREVIEW") {
        use std::io::Write;
        let mut f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
        write!(f, "P6\n{W} {H}\n255\n").unwrap();
        for p in pixels {
            f.write_all(&p.to_be_bytes()[1..]).unwrap();
        }
    }
}

#[test]
fn circular_thumb_has_transparent_corners_and_a_smooth_edge() {
    for diameter in [16, 20, 24, 32, 48] {
        let mut pixels = vec![0xff000000u32; (diameter * diameter) as usize];
        let s = draw::Surface(pixels.as_mut_ptr(), diameter, diameter);
        draw::fill_rounded_rect(&s, 0, 0, diameter, diameter, diameter / 2, 0xffffffff);
        assert_eq!(
            pixels[0], 0xff000000,
            "unexpected square corner at {diameter}px"
        );
        assert!(pixels.iter().any(|&p| p != 0xff000000 && p != 0xffffffff));
        for row in pixels.chunks(diameter as usize) {
            assert!(row.iter().eq(row.iter().rev()));
        }
    }
}

#[test]
fn horizontal_radio_group_mouse_keyboard_and_programmatic_selection() {
    let mut group = radio_group::RadioGroup::new(ControlBase::new(1, 0, 0, 0, 240, 20));
    group.orientation = control::Orientation::Horizontal;
    group.add_child(2);
    group.add_child(3);
    let button = |id, parent| {
        radio_button::RadioButton::new(TextControlBase::new(ControlBase::new(
            id, parent, 0, 0, 120, 20,
        )))
    };
    let mut tree: Vec<Box<dyn Control>> = vec![
        Box::new(group),
        Box::new(button(2, 1)),
        Box::new(button(3, 1)),
        Box::new(button(4, 0)),
    ];
    let layout = tree[0].layout_children(&tree).unwrap();
    assert_eq!((layout[1].x, layout[1].y), (120, 0));
    tree[3].set_state(1);
    tree[1].set_state(1);
    assert!(tree[2].handle_click(1, 1, 1).fire_change);
    assert_eq!(radio_group::select(&mut tree, 2), Some(1));
    assert_eq!(tree[0].state_val(), 1);
    assert_eq!((tree[1].state_val(), tree[2].state_val()), (0, 1));
    assert_eq!(radio_group::select(&mut tree, 2), None);
    assert!(
        tree[1]
            .handle_key_down(control::KEY_SPACE, 0, 0)
            .fire_change
    );
    assert_eq!(radio_group::select(&mut tree, 1), Some(1));
    assert_eq!(tree[0].state_val(), 0);
    assert_eq!((tree[1].state_val(), tree[2].state_val()), (1, 0));
    tree[2].set_state(1);
    assert_eq!(radio_group::select(&mut tree, 2), Some(1));
    assert_eq!((tree[1].state_val(), tree[2].state_val()), (0, 1));
    assert_eq!(tree[3].state_val(), 1);
}
