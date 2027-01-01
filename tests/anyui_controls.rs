//! rustc --edition 2021 --test --extern libpixel=build/ci-tests/rust/liblibpixel.rlib tests/anyui_controls.rs -o build/anyui-controls
//! Host-side geometry and motion checks. Paint into librender directly
//! because the anyOS DLL table and compositor are absent on the host.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
extern crate self as libdesktop;
#[path = "../libs/libdesktop/src/label_alignment.rs"]
pub mod label_alignment;
#[path = "../libs/libanyui/src/glide.rs"]
mod glide;
#[path = "../libs/stdlib/src/json.rs"]
mod json;
#[path = "../libs/stdlib/src/char_width.rs"]
mod char_width;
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
use libpixel::dpi;
#[path = "../libs/libanyui/src/controls/button.rs"]
mod button;
#[path = "../libs/libanyui/src/layout.rs"]
mod layout;
#[path = "../libs/libanyui/src/controls/expander.rs"]
pub mod expander;
#[path = "../libs/libanyui/src/controls/groupbox.rs"]
pub mod groupbox;
fn mark_needs_layout() {}
#[path = "../libs/libanyui/src/controls/date_entry.rs"]
mod date_entry;
#[path = "../libs/libanyui/src/controls/date_time_picker.rs"]
mod date_time_picker;
#[path = "../libs/libanyui/src/controls/split_view.rs"]
mod split_view;
#[path = "../libs/libanyui/src/controls/list_box.rs"]
mod list_box;
#[path = "../libs/libanyui/src/controls/tree_view.rs"]
mod tree_view;
#[path = "anyui/tree_icons.rs"]
mod tree_icon_tests;
#[path = "anyui/tree_drop.rs"]
mod tree_drop_tests;
#[path = "../libs/libanyui/src/controls/timeline/mod.rs"]
mod timeline;
#[path = "../libs/libanyui/src/controls/text_columns.rs"]
mod text_columns;
#[path = "../libs/libanyui/src/controls/textarea_single.rs"]
mod textarea_single;
/// Patterns need libregex, which rustc alone does not find.
mod text_pattern {
    pub struct Pattern;
    impl Pattern {
        pub fn new(_: &str, _: bool) -> Option<Self> { None }
        pub fn all(&self, _: &str) -> Vec<(usize, usize)> { Vec::new() }
        pub fn edits(&self, _: &str, _: &str) -> Vec<(usize, usize, String)> { Vec::new() }
    }
}
#[path = "../libs/libanyui/src/controls/text_find.rs"]
mod text_find;
#[path = "../libs/libanyui/src/controls/text_lines.rs"]
mod text_lines;
#[path = "../libs/libanyui/src/controls/text_carets.rs"]
mod text_carets;
#[path = "../libs/libanyui/src/controls/text_stops.rs"]
mod text_stops;
#[path = "../libs/libanyui/src/controls/text_store.rs"]
mod text_store;
#[path = "../libs/libanyui/src/controls/text_wrap.rs"]
mod text_wrap;
#[path = "../libs/libanyui/src/controls/text_names.rs"]
mod text_names;
#[path = "../libs/libanyui/src/controls/text_follow.rs"]
mod text_follow;
#[path = "../libs/libanyui/src/controls/text_hints.rs"]
mod text_hints;
#[path = "../libs/libanyui/src/controls/text_notes.rs"]
mod text_notes;
#[path = "../libs/libanyui/src/controls/text_headings.rs"]
mod text_headings;
#[path = "../libs/libanyui/src/controls/text_overview.rs"]
mod text_overview;
#[path = "../libs/libanyui/src/controls/text_editor.rs"]
mod text_editor;
#[path = "../libs/libanyui/src/controls/rich_text_img.rs"]
mod rich_text_img;
#[path = "../libs/libanyui/src/controls/rich_text_doc.rs"]
mod rich_text_doc;
#[path = "../libs/libanyui/src/controls/rich_text_editor.rs"]
mod rich_text_editor;
#[path = "../libs/libanyui/src/controls/rich_text_layout.rs"]
mod rich_text_layout;
#[path = "../libs/libanyui/src/controls/rich_text_draw.rs"]
mod rich_text_draw;
#[path = "../libs/libanyui/src/controls/rich_text_format.rs"]
mod rich_text_format;
#[path = "../libs/libanyui/src/controls/rich_text_html.rs"]
mod rich_text_html;
#[path = "../libs/libanyui/src/controls/rich_text_html_words.rs"]
mod rich_text_html_words;
#[path = "../libs/libanyui/src/controls/rich_text_rtf.rs"]
mod rich_text_rtf;
#[path = "../libs/libanyui/src/controls/rich_text_pages.rs"]
mod rich_text_pages;
#[path = "../libs/libanyui/src/controls/rich_text_table.rs"]
mod rich_text_table;
#[path = "anyui/carets.rs"]
mod caret_tests;
#[path = "anyui/long_text.rs"]
mod long_text_tests;
mod icon_button {
    pub fn symbol_pixels(_: &str, _: bool, _: u32, _: u32) -> Option<Vec<u32>> { None }
    pub fn blit_alpha_opacity(_: &crate::draw::Surface, _: i32, _: i32, _: u32, _: u32, _: &[u32], _: u32) {}
}
#[path = "../libs/libanyui/src/sort_key.rs"]
mod sort_key;
#[path = "../libs/libanyui/src/controls/data_grid.rs"]
mod data_grid;
#[path = "anyui/table_selection.rs"]
mod table_selection_tests;
#[path = "../libs/libanyui/src/controls/tabbar.rs"]
mod tabbar;
#[path = "anyui/tabs.rs"]
mod tab_tests;
#[path = "../libs/libanyui/src/controls/tile_grid/mod.rs"]
mod tile_grid;
#[path = "anyui/tiles.rs"]
mod tile_tests;
#[path = "../libs/libanyui/src/controls/suggestion_list.rs"]
mod suggestion_list;
#[path = "anyui/suggestions.rs"]
mod suggestion_tests;
#[path = "anyui/rich_reading.rs"]
mod rich_reading_tests;
#[path = "anyui/rich_documents.rs"]
mod rich_document_tests;
#[path = "anyui/headings.rs"]
mod heading_tests;
#[path = "anyui/follow.rs"]
mod follow_tests;
#[path = "anyui/app_keys.rs"]
mod app_key_tests;
#[path = "anyui/notes.rs"]
mod note_tests;
#[path = "anyui/overview.rs"]
mod overview_tests;
#[path = "../libs/libanyui/src/controls/checkbox.rs"]
mod checkbox;
#[path = "../libs/libanyui/src/controls/chrome.rs"]
pub mod chrome;
#[path = "../libs/libanyui/src/controls/mark.rs"]
pub mod mark;
#[path = "../libs/libanyui/src/controls/label.rs"]
mod label;
#[path = "../libs/libanyui/src/controls/field_progress.rs"]
mod field_progress;
#[path = "../libs/libanyui/src/controls/textfield.rs"]
pub mod textfield;
#[path = "../libs/libanyui/src/controls/searchfield.rs"]
mod searchfield;
#[path = "../libs/libanyui/src/controls/combobox.rs"]
mod combobox;
#[path = "../libs/libanyui/src/controls/autocomplete_textfield.rs"]
mod autocomplete_textfield;
#[path = "anyui/field_letters.rs"]
mod field_letters;
#[path = "../libs/libanyui/src/text_hit.rs"]
mod text_hit;
use libpixel::color;
#[path = "../libs/libanyui/src/control.rs"]
mod control;
#[path = "../libs/libanyui/src/motion.rs"]
mod motion;
#[path = "../libs/libanyui/src/caret.rs"]
mod caret;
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
    pub fn uptime_ms() -> u32 {
        0
    }
    pub fn year() -> u32 {
        2027
    }
    pub fn open(_: &str, _: u32) -> u32 {
        u32::MAX
    }
    pub fn close(_: u32) {}
    pub fn read(_: u32, _: &mut [u8]) -> u32 {
        0
    }
}
#[path = "../libs/libanyui/src/controls/scroll_view.rs"]
mod scroll_view;
#[path = "../libs/libanyui/src/controls/view.rs"]
mod view;
#[path = "../libs/libanyui/src/controls/slider.rs"]
mod slider;
mod controls {
    pub use crate::{chrome, mark, textfield};
    pub use crate::{expander,groupbox};
    pub(crate) use crate::{rich_text_img, scroll_view};
}
mod compositor {
    thread_local! {
        static CLIP: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
        static HTML: std::cell::RefCell<Option<Vec<u8>>> = const { std::cell::RefCell::new(None) };
    }
    pub fn clipboard_get() -> Option<Vec<u8>> {
        Some(CLIP.with(|c| c.borrow().clone()))
    }
    pub fn clipboard_set(bytes: &[u8]) {
        CLIP.with(|c| *c.borrow_mut() = bytes.to_vec());
        HTML.with(|h| *h.borrow_mut() = None);
    }
    pub fn clipboard_get_html() -> Option<Vec<u8>> {
        HTML.with(|h| h.borrow().clone())
    }
    pub fn clipboard_set_html(bytes: &[u8]) {
        HTML.with(|h| *h.borrow_mut() = Some(bytes.to_vec()));
    }
}
#[path = "../libs/libanyui/src/controls/radio_group.rs"]
mod radio_group;
#[macro_export]
macro_rules! log {
    ($($t:tt)*) => {};
}
mod draw {
    use crate::{color::Color, rect::Rect, renderer::Renderer, surface::RenderSurface, theme};
    pub const DEFAULT_FONT_ID: u16 = 0;
    pub struct Surface(pub *mut u32, pub u32, pub u32);
    pub struct Bounds {
        pub x: i32,
        pub y: i32,
        pub w: u32,
        pub h: u32,
    }
    thread_local! {
        pub static CAPTION: std::cell::Cell<(i32,i32,u16,u16)> = const {std::cell::Cell::new((0,0,0,0))};
        /// Every letter of every font is 8 pixels wide.
        pub static FIXED: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};
        pub static CLIP: std::cell::Cell<(i32,i32,u32,u32)> = const {std::cell::Cell::new((0,0,0,0))};
    }
    impl Surface {
        pub fn new(pixels: *mut u32, w: u32, h: u32) -> Self {
            Self(pixels, w, h)
        }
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
    pub(crate) fn blend_at(s: &Surface, x: i32, y: i32, color: u32) { fill_rect(s, x, y, 1, 1, color) }
    pub fn draw_border(_: &Surface, _: i32, _: i32, _: u32, _: u32, _: u32) {}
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
    pub fn draw_rounded_border(s: &Surface, x: i32, y: i32, w: u32, h: u32, _: u32, color: u32) {
        fill_rect(s, x, y, w, 1, color);
        fill_rect(s, x, y + h as i32 - 1, w, 1, color);
    }
    pub fn text_size_at(text: &[u8], size: u16) -> (u32,u32) {
        (theme::scale(text.len() as u32 * 8),size as u32)
    }
    pub fn caption_y(y: i32, height: u32, _: u16, size: u16) -> i32 {
        y + (height as i32 - (size as i32 + 3)).div_euclid(2)
    }
    pub fn blit_argb(s: &Surface, x: i32, y: i32, w: u32, h: u32, pixels: &[u32]) {
        assert!(x >= 0 && y >= 0 && x as u32 + w <= s.1 && y as u32 + h <= s.2);
        for (row, line) in pixels.chunks_exact(w as usize).take(h as usize).enumerate() {
            let offset = (y as usize + row) * s.1 as usize + x as usize;
            unsafe { std::ptr::copy_nonoverlapping(line.as_ptr(), s.0.add(offset), w as usize) }
        }
    }
    pub fn blit_argb_scaled(s: &Surface, x: i32, y: i32, w: u32, h: u32, from_w: u32, from_h: u32, pixels: &[u32]) {
        let scaled: Vec<u32> = (0..h).flat_map(|row| (0..w).map(move |col| (row, col)))
            .map(|(row, col)| pixels[(row * from_h / h * from_w + col * from_w / w) as usize]).collect();
        blit_argb(s, x, y, w, h, &scaled);
    }
    // Predictable font metrics verify sizing without depending on the DLL.
    pub fn measure_text_ex(text: &[u8], font_id: u16, size: u16) -> (u32, u32) {
        // Font 8 has fixed letters for tests of wrapped text.
        if font_id == 8 {
            return (text.len() as u32 * 8, size as u32 + 3);
        }
        if FIXED.get() {
            return (theme::scale(core::str::from_utf8(text).unwrap().chars().count() as u32 * 8), size as u32 + 3);
        }
        // Font 0 is the system font, controls without their own font use it.
        assert!(matches!(font_id, 0 | 4 | 7));
        (size as u32 * 3, size as u32 + 3)
    }
    pub fn draw_text_ex(_: &Surface, x: i32, y: i32, _: u32, _: &[u8], font_id: u16, size: u16) {
        CAPTION.set((x, y, font_id, size));
    }
    pub fn text_width_n_at(_: &[u8], n: usize, _: u16) -> u32 {
        n as u32 * 8
    }
    pub fn text_hit_test(text: &[u8], x: i32, _: u16) -> usize {
        crate::text_hit::nearest(text, x, |end| {
            core::str::from_utf8(&text[..end]).unwrap().chars().count() as u32 * 8
        })
    }
    pub fn draw_text_sized(_: &Surface, _: i32, _: i32, _: u32, _: &[u8], _: u16) {}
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
/// The theme is one for all tests. Who changes it or compares pictures holds this.
fn keep_theme() -> std::sync::MutexGuard<'static, ()> {
    static THEME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    THEME.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn control_pixels_stay_in_bounds_at_fractional_and_high_dpi() {
    let _theme = keep_theme();
    const W: usize = 1120;
    const H: usize = 800;
    let mut pixels = vec![0u32; W * H];
    let surface = draw::Surface(pixels.as_mut_ptr(), W as u32, H as u32);
    for (row, scale) in [100, 125, 150, 200, 300].into_iter().enumerate() {
        unsafe { theme::test_scale(scale) };
        let mut date = TextControlBase::new(ControlBase::new(1,0,0,0,180,28));
        date.text = b"date".to_vec();
        date.base.state = (2026 << 20) | (4 << 16) | (9 << 11);
        let mut picker = date_time_picker::DateTimePicker::new(date);
        picker.handle_click(40, 14, 1);
        picker.handle_click(166, 9, 1);
        assert_eq!((picker.base().state >> 16) & 15, 5);
        picker.handle_click(166, 19, 1);
        assert_eq!((picker.base().state >> 16) & 15, 4);
        let mut list = TextControlBase::new(ControlBase::new(2,0,0,0,120,48));
        list.text = b"A|B|C|D".to_vec();
        let mut list = list_box::ListBox::new(list);
        list.handle_click(20, 27, 1);
        assert_eq!(list.base().state, 1);
        list.handle_scroll(-10);
        list.handle_click(20, 27, 1);
        assert_eq!(list.base().state, 3);
        // Disclosure strokes must stay centered, even at fractional DPI.
        for symbol in [chrome::Symbol::Up, chrome::Symbol::Down, chrome::Symbol::Right] {
            let mut glyph = [0u32; 64 * 64];
            let dst = draw::Surface(glyph.as_mut_ptr(), 64, 64);
            chrome::draw_symbol(&dst, 32, 32, symbol, 0xffffffff);
            let mut rows = glyph.chunks_exact(64);
            let first = rows.clone().position(|row| row.iter().any(|p| p >> 24 >= 128)).unwrap();
            let last = rows.rposition(|row| row.iter().any(|p| p >> 24 >= 128)).unwrap();
            assert!((first + last).abs_diff(63) <= 1, "off-center at {scale}%");
            assert!(glyph.iter().any(|p| (1..255).contains(&(p >> 24))));
        }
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

#[test]
fn docked_content_respects_group_titles_and_expander_hit_bounds() {
    use control::{Control, ControlBase, DockStyle, TextControlBase};
    for collapsible in [false,true] {
        let mut parent = TextControlBase::new(ControlBase::new(1,0,0,0,200,120));
        parent.text = b"Settings".to_vec();
        parent.base.children.push(2);
        let mut child = TextControlBase::new(ControlBase::new(2,1,0,0,20,20));
        child.base.dock = DockStyle::Fill;
        let mut controls: Vec<Box<dyn Control>> = vec![
            if collapsible { Box::new(expander::Expander::new(parent)) }
            else { Box::new(groupbox::GroupBox::new(parent)) },
            Box::new(button::Button::new(child)),
        ];
        layout::perform_layout(&mut controls,1);
        let b = controls[1].base();
        let top = if collapsible {42} else {34};
        assert_eq!((b.x,b.w,b.h),(10,180,110-top));
        assert_eq!(control::hit_test(&controls,1,50,top as i32,0,0),Some(2));
        assert_ne!(control::hit_test(&controls,1,50,top as i32-1,0,0),Some(2));
        assert_ne!(control::hit_test(&controls,1,50,110,0,0),Some(2));
    }
}

#[test]
fn anchored_controls_follow_the_edges_without_drifting() {
    use control::{Control, ControlBase, TextControlBase, ANCHOR_BOTTOM, ANCHOR_LEFT, ANCHOR_RIGHT, ANCHOR_TOP};
    let boxed = |id, parent, x, y, w, h| -> Box<dyn Control> {
        Box::new(button::Button::new(TextControlBase::new(ControlBase::new(id, parent, x, y, w, h))))
    };
    let mut controls = vec![boxed(1, 0, 0, 0, 200, 100)];
    let sides = [
        ANCHOR_LEFT | ANCHOR_TOP,
        ANCHOR_LEFT | ANCHOR_RIGHT | ANCHOR_TOP,
        ANCHOR_RIGHT | ANCHOR_BOTTOM,
        0,
        15,
    ];
    for (i, sides) in sides.iter().enumerate() {
        let id = i as u32 + 2;
        controls[0].add_child(id);
        controls.push(boxed(id, 1, 10, 10, 50, 20));
        controls[i + 1].base_mut().anchor.sides = *sides;
        layout::remember_place(&mut controls, i + 1, 0);
    }
    let place = |controls: &Vec<Box<dyn Control>>, i: usize| {
        let b = controls[i].base();
        (b.x, b.y, b.w, b.h)
    };
    for (w, h) in [(301, 153), (40, 20), (0, 0), (300, 150)] {
        controls[0].set_size(w, h);
        layout::perform_layout(&mut controls, 1);
    }
    assert_eq!(place(&controls, 1), (10, 10, 50, 20));
    assert_eq!(place(&controls, 2), (10, 10, 150, 20));
    assert_eq!(place(&controls, 3), (110, 60, 50, 20));
    assert_eq!(place(&controls, 4), (60, 35, 50, 20));
    assert_eq!(place(&controls, 5), (10, 10, 150, 70));
    // Back at the first size everything is where the program put it.
    controls[0].set_size(200, 100);
    layout::perform_layout(&mut controls, 1);
    assert!((1..=5).all(|i| place(&controls, i) == (10, 10, 50, 20)));
}

#[path = "../libs/libanyui/src/dialogs/layout.rs"]
mod dialog_layout;
mod dialogs {
    pub(crate) use super::dialog_layout as layout;
    /// A full square stands for every symbol.
    pub(crate) fn symbol_at(_: &str, color: u32, size: u32) -> Vec<u32> {
        vec![color; (size * size) as usize]
    }
}

/// Columns and rows that have this colour.
fn extent(pixels: &[u32], width: usize, color: u32) -> Option<(usize, usize, usize, usize)> {
    let hits: Vec<_> = (0..pixels.len()).filter(|&i| pixels[i] == color).map(|i| (i % width, i / width)).collect();
    let (xs, ys) = (hits.iter().map(|p| p.0), hits.iter().map(|p| p.1));
    Some((xs.clone().min()?, ys.clone().min()?, xs.max()? + 1, ys.max()? + 1))
}

#[test]
fn a_mark_stands_before_the_text_and_leaves_its_colour() {
    let caption = |kind, text: &str, w, h| {
        let mut base = TextControlBase::new(ControlBase::new(1, 0, 0, 0, w, h)).with_text(text.as_bytes());
        base.text_style.font_id = 7;
        base.base.style.set(control::STYLE_MARK, kind);
        base
    };
    let draw = |control: &dyn Control| {
        let mut pixels = vec![0xff101010u32; 200 * 40];
        control.render(&draw::Surface(pixels.as_mut_ptr(), 200, 40), 0, 0);
        (pixels, draw::CAPTION.get().0)
    };
    let red = theme::colors().destructive;
    let side = mark::side(14) as usize;
    let lead = mark::advance(mark::ERROR, 14) as i32;
    // Without a mark and without a text nothing moves or appears.
    assert_eq!(draw(&label::Label::new(caption(0, "x", 180, 20))).1, 0);
    assert_eq!(extent(&draw(&label::Label::new(caption(mark::ERROR, "", 180, 20))).0, 200, red), None);

    let (pixels, x) = draw(&label::Label::new(caption(mark::ERROR, "x", 180, 20)));
    assert_eq!(x, lead);
    let place = extent(&pixels, 200, red).unwrap();
    assert_eq!((place.0, place.2), (0, side));

    // In the middle of a label or button, mark and text are one unit.
    let mut middle = caption(mark::ERROR, "x", 180, 40);
    middle.base.state = 1;
    let (pixels, x) = draw(&label::Label::new(middle));
    let place = extent(&pixels, 200, red).unwrap();
    assert_eq!(x - place.0 as i32, lead);
    assert!((place.0 as i32 - (180 - (x + 42))).abs() <= 1);
    // Removing something is no failure: its symbol has the colour of the text.
    assert_eq!(mark::color(mark::DELETE), theme::colors().text);
    let (pixels, x) = draw(&button::Button::new(caption(mark::ERROR, "x", 180, 40)));
    let place = extent(&pixels, 200, red).unwrap();
    assert!((place.0 as i32 - (180 - (x + 42))).abs() <= 1);
    assert!(((place.1 + place.3) as i32 - 40).abs() <= 2);
}
#[path = "../libs/libanyui/src/controls/ring.rs"]
mod ring;

#[test]
fn progress_ring_fills_clockwise_and_rotates_across_noon() {
    use ring::Ring;
    let quarter = Ring::new(44, 0, 250);
    assert!(quarter.alpha(35, 8) > 200);
    assert!(quarter.alpha(35, 35) < 60);
    assert_eq!(quarter.alpha(22, 22), 0);
    let wrapped = Ring::new(44, 750, 500);
    assert!(wrapped.alpha(21, 2) > 200);
    assert!(wrapped.alpha(21, 41) < 60);
    for size in [8, 24, 44, 88] {
        let mut last = 0;
        for sweep in (0..=1000).step_by(10) {
            let ring = Ring::new(size, 0, sweep);
            let area: u32 = (0..size*size)
                .map(|i| ring.alpha(i % size, i / size)).sum();
            assert!(area >= last, "{size} at {sweep}");
            last = area;
        }
    }
}

#[test]
fn switch_press_releases_before_motion_goes_idle() {
    let base = TextControlBase::new(ControlBase::new(1, 0, 0, 0, 44, 24));
    let mut toggle = toggle::Toggle::new(base);
    toggle.advance_motion(0);
    toggle.handle_mouse_down(8, 8, 1);
    toggle.advance_motion(10);
    assert_eq!(toggle.state_val(), 0);
    toggle.handle_mouse_up(8, 8, 1);
    toggle.handle_click(8, 8, 1);
    assert_eq!(toggle.state_val(), 1);
    assert!(toggle.advance_motion(20).active);
    assert!(toggle.advance_motion(88).changed);
    assert!(!toggle.advance_motion(181).active);
    assert!(!toggle.advance_motion(200).changed);
}

#[test]
fn text_set_before_the_first_layout_is_visible_afterwards() {
    let mut f = field("New Folder");
    f.base_mut().w = 0;
    f.select_all();
    f.handle_key_down(control::KEY_END, 0, 0);
    f.base_mut().w = 300;
    assert_eq!(f.visible_scroll(), 0);
    // A long text still scrolls to the cursor.
    f.base_mut().w = 40;
    f.handle_key_down(control::KEY_END, 0, 0);
    assert!(f.visible_scroll() > 0);
}

#[test]
fn slider_reaches_both_ends_under_the_thumb() {
    let s = slider::Slider::new(ControlBase::new(1, 0, 0, 0, 216, 24));
    assert_eq!(s.value_from_x(-5), 0);
    assert_eq!(s.value_from_x(8), 0);
    assert_eq!(s.value_from_x(108), 50);
    assert_eq!(s.value_from_x(208), 100);
    assert_eq!(s.value_from_x(215), 100);
}

fn text_base(text: &str) -> control::TextControlBase {
    TextControlBase::new(ControlBase::new(1, 0, 0, 0, 240, 28)).with_text(text.as_bytes())
}

fn field(text: &str) -> textfield::TextField {
    textfield::TextField::new(text_base(text))
}

#[test]
fn utf8_caret_selection_and_deletion_use_complete_characters() {
    use control::*;
    let mut f = field("");
    for ch in "Aö界🙂Z".chars() {
        f.handle_key_down(0, ch as u32, 0);
    }
    assert_eq!(f.text_base.text, "Aö界🙂Z".as_bytes());
    for pos in [10, 6, 3, 1, 0] {
        f.handle_key_down(KEY_LEFT, 0, 0);
        assert_eq!(f.cursor_pos(), pos);
    }
    for pos in [1, 3, 6, 10, 11] {
        f.handle_key_down(KEY_RIGHT, 0, 0);
        assert_eq!(f.cursor_pos(), pos);
    }
    f.set_selection(9, 2);
    assert_eq!(f.selection(), (1, 6));
    f.handle_key_down(KEY_BACKSPACE, 0, 0);
    assert_eq!(f.text_base.text, "A🙂Z".as_bytes());
    f.handle_key_down(KEY_DELETE, 0, 0);
    assert_eq!(f.text_base.text, b"AZ");
    f.handle_key_down(0, 'ü' as u32, 0);
    f.handle_key_down(KEY_LEFT, 0, MOD_SHIFT);
    assert_eq!(f.selection(), (1, 3));
    f.handle_key_down(0, '🙂' as u32, 0);
    f.handle_key_down(KEY_BACKSPACE, 0, 0);
    assert_eq!(f.text_base.text, b"AZ");
}

#[test]
fn paste_preserves_selection_when_first_character_does_not_fit() {
    let mut f = field("AxZ");
    f.max_length = 4;
    f.set_selection(1, 2);
    for clip in ["🙂".as_bytes(), &[0xe2, 0x82]] {
        compositor::clipboard_set(clip);
        f.handle_key_down(0, 'v' as u32, control::MOD_CTRL);
        assert_eq!(f.text_base.text, b"AxZ");
        assert_eq!(f.selection(), (1, 2));
    }
    compositor::clipboard_set("ö界".as_bytes());
    f.handle_key_down(0, 'v' as u32, control::MOD_CTRL);
    assert_eq!(f.text_base.text, "AöZ".as_bytes());
    assert_eq!(f.cursor_pos(), 3);
}

#[test]
fn password_hit_positions_match_visible_masks() {
    let mut f = field("ö界🙂a");
    f.password_mode = true;
    for (column, pos) in [0, 2, 5, 9, 10].into_iter().enumerate() {
        f.handle_mouse_down(8 + 8 * column as i32, 12, 1);
        assert_eq!(f.cursor_pos(), pos);
    }
}

#[test]
fn hit_testing_never_measures_partial_utf8() {
    let text = "ö界🙂a".as_bytes();
    for (x, expected) in [(0, 0), (3, 0), (4, 2), (11, 2), (12, 5), (20, 9), (33, 10)] {
        assert_eq!(draw::text_hit_test(text, x, 13), expected);
    }
}

#[test]
fn docked_content_never_needs_a_horizontal_scrollbar() {
    use controls::scroll_view::{remeasure, update_scroll_bounds, viewport_size, ScrollView};
    for (height, bar) in [(300, false), (301, true), (2000, true)] {
        let mut scroll = ControlBase::new(1, 0, 0, 0, 208, 300);
        scroll.children.push(2);
        let mut content = ControlBase::new(2, 1, 0, 0, 208, height);
        content.dock = control::DockStyle::Top;
        content.color = 0xff123456;
        content.color_set = true;
        let mut all: Vec<Box<dyn Control>> = vec![
            Box::new(ScrollView::new(scroll)),
            Box::new(groupbox::GroupBox::new(TextControlBase::new(content))),
        ];
        // Bars must appear, vanish and settle in a single layout.
        for pass in 0..3 {
            all[1].base_mut().h = if pass == 1 { 100 } else { height };
            layout::perform_layout(&mut all, 1);
            update_scroll_bounds(&mut all);
            let (w, h) = viewport_size(&all, 1);
            let bar = bar && pass != 1;
            assert_eq!((w, h), (if bar { 208 - 12 } else { 208 }, 300));
            assert_eq!(all[1].base().w, w);
            assert!(!remeasure(&mut all, 0));
        }
        assert_eq!(controls::scroll_view::background(&all, 0), Some(0xff123456));
    }
}

#[test]
fn stored_colours_follow_a_theme_change() {
    let dark = *theme::colors();
    let mut light = dark;
    light.window_bg = 0xFFF5F5F7;
    light.card_bg = 0xFFFFFFFF;
    light.text = 0xFF1D1D1F;
    light.accent = 0xFF112233;
    let there = theme::PaletteChange { old: dark, new: light };
    let back = theme::PaletteChange { old: light, new: dark };
    let mut base = ControlBase::new(1, 0, 0, 0, 100, 20);
    base.color = dark.card_bg;
    base.color_set = true;
    let mut text = TextControlBase::new(base);
    text.text_style.text_color = dark.text;
    let mut group = groupbox::GroupBox::new(text);
    control::apply_palette(&mut group, &there);
    assert_eq!(group.base().color, light.card_bg);
    assert_eq!(group.text_base().unwrap().text_style.text_color, light.text);
    control::apply_palette(&mut group, &back);
    assert_eq!(group.base().color, dark.card_bg);
    assert_eq!(group.text_base().unwrap().text_style.text_color, dark.text);
    // Own colours, "theme default" and transparency survive.
    assert_eq!(there.fill(0xFF123457), 0xFF123457);
    assert_eq!(there.text(0), 0);
    assert_eq!(there.text(0x80000000 | dark.text & 0xFFFFFF), 0x80000000 | light.text & 0xFFFFFF);
    // Single-colour symbols follow, pictures stay.
    let mut symbol = [0, 0x40000000 | dark.text & 0xFFFFFF, dark.text];
    there.symbol(&mut symbol);
    assert_eq!(symbol, [0, 0x40000000 | light.text & 0xFFFFFF, light.text]);
    let mut shape = [0x20000000 | dark.card_bg & 0xFFFFFF, dark.card_bg];
    there.symbol(&mut shape);
    assert_eq!(shape, [0x20000000 | light.card_bg & 0xFFFFFF, light.card_bg]);
    let mut picture = [dark.text, 0xFF00FF00];
    there.symbol(&mut picture);
    assert_eq!(picture, [dark.text, 0xFF00FF00]);
}

/// Programs without file access use the built-in palette. It must look the
/// same as the theme files that every other program reads.
#[test]
fn built_in_palettes_match_the_theme_files() {
    let source = include_str!("../libs/libanyui/src/theme.rs");
    for (name, file) in [
        ("DARK", include_str!("../sysroot/System/compositor/themes/dark.conf")),
        ("LIGHT", include_str!("../sysroot/System/compositor/themes/light.conf")),
    ] {
        let start = source.find(&format!("static mut {name}: ThemeColors")).unwrap();
        let block = &source[start..start + source[start..].find("};").unwrap()];
        let mut seen = 0;
        for line in file.lines().filter(|l| !l.starts_with('#')) {
            let Some((key, value)) = line.trim().split_once('=') else { continue };
            let entry = format!(" {}: {},", key.to_lowercase(), value);
            assert!(block.contains(&entry), "{name}: {entry}");
            seen += 1;
        }
        assert!(seen > 30);
    }
}

#[cfg(test)]
mod timeline_tests {
    use super::control::{Control, ControlBase};
    use super::timeline::{Item, Timeline, NONE};

    fn item(row: u32, start: u64, end: u64) -> Item {
        Item { start, end, row, color: 0, height: 100, name: NONE }
    }

    fn timeline(items: &[Item]) -> Timeline {
        let mut t = Timeline::new(ControlBase::new(1, 0, 0, 0, 1100, 70));
        t.set_head(100);
        t.set_data(items, b"a\nb\nc\nd", b"", 1000);
        t
    }

    #[test]
    fn finds_what_is_under_the_pointer() {
        // Not sorted, one inside another, and one in a row that does not exist.
        let mut t = timeline(&[item(1, 500, 600), item(0, 0, 900), item(0, 100, 101), item(9, 0, 1)]);
        t.handle_mouse_move(100 + 101, 30);
        assert_eq!(t.hovered(), 2);
        t.handle_mouse_move(100 + 800, 30);
        assert_eq!(t.hovered(), 1);
        t.handle_mouse_move(100 + 950, 30);
        assert_eq!(t.hovered(), NONE);
        t.handle_mouse_move(100 + 550, 50);
        assert_eq!(t.hovered(), 0);
        for (x, y) in [(50, 50), (650, 5), (650, 5000), (-5, -5)] {
            t.handle_mouse_move(x, y);
            assert_eq!(t.hovered(), NONE);
        }
    }

    #[test]
    fn dragging_shows_a_part() {
        let mut t = timeline(&[item(0, 0, 900)]);
        t.handle_mouse_down(300, 40, 1);
        t.handle_mouse_move(200, 40);
        assert!(t.handle_mouse_up(200, 40, 1).fire_change);
        assert_eq!(t.view, (1000, 100, 200));
        // A click chooses, two of them show everything again.
        assert!(!t.handle_double_click(300, 40, 1).fire_change);
        t.handle_mouse_down(300, 40, 1);
        assert!(!t.handle_mouse_up(301, 40, 1).fire_change);
        assert_eq!(t.base().state, 0);
        assert!(t.handle_double_click(300, 40, 1).fire_change);
        assert_eq!(t.view, (1000, 0, 1000));
    }

    #[test]
    fn empty_and_tiny() {
        let mut t = timeline(&[]);
        t.set_data(&[], b"", b"", 0);
        t.base_mut().w = 0;
        t.base_mut().h = 0;
        t.handle_mouse_move(500, 40);
        t.handle_mouse_down(500, 40, 1);
        t.handle_mouse_up(700, 40, 1);
        assert_eq!(t.hovered(), NONE);
    }
}

#[test]
fn a_sidebar_keeps_its_size_when_the_window_changes() {
    use crate::control::Control;
    let mut split = split_view::SplitView::new(crate::control::ControlBase::new(1, 0, 0, 0, 800, 400));
    split.base.children = vec![2, 3];
    split.max_ratio = 40;
    let widths = |split: &split_view::SplitView| {
        let panes = split.layout_children(&[]).unwrap();
        (panes[0].w.unwrap(), panes[1].x, panes[1].w.unwrap())
    };
    split.split_ratio = 23;
    assert_eq!(widths(&split), (184, 185, 615));
    split.first_size = 190;
    assert_eq!(widths(&split), (190, 191, 609));
    split.base.w = 1600;
    assert_eq!(widths(&split), (190, 191, 1409));
    // A narrow window limits the sidebar.
    split.base.w = 400;
    assert_eq!(widths(&split), (160, 161, 239));
    // Dragging changes the fixed size, not only the ratio.
    split.base.w = 1000;
    split.handle_mouse_down(190, 50, 1);
    split.handle_mouse_move(260, 50);
    split.handle_mouse_up(260, 50, 1);
    split.base.w = 1500;
    assert_eq!(widths(&split), (260, 261, 1239));
}

/// A label as far as the layout is concerned.
struct Sentence(control::TextControlBase);
impl control::Control for Sentence {
    fn base(&self) -> &control::ControlBase { &self.0.base }
    fn base_mut(&mut self) -> &mut control::ControlBase { &mut self.0.base }
    fn text_base(&self) -> Option<&control::TextControlBase> { Some(&self.0) }
    fn kind(&self) -> control::ControlKind { control::ControlKind::Label }
    fn render(&self, _: &draw::Surface, _: i32, _: i32) {}
}

#[test]
fn a_docked_label_is_as_high_as_its_text() {
    use control::{ControlBase, DockStyle, TextControlBase};
    // 200 letters of 8 pixels, in words of 9 and a space.
    let text = "sentences ".repeat(20);
    for (width, auto, height) in [(2000, true, 20), (900, true, 36), (420, true, 68), (420, false, 22)] {
        let mut base = ControlBase::new(2, 1, 0, 0, width, 22);
        base.dock = DockStyle::Top;
        base.auto_size = auto;
        let mut label = TextControlBase::new(base).with_text(text.trim_end().as_bytes());
        label.text_style.font_id = 8;
        label.text_style.font_size = 12;
        let mut next = ControlBase::new(3, 1, 0, 0, 10, 10);
        next.dock = DockStyle::Top;
        let mut root = ControlBase::new(1, 0, 0, 0, width, 400);
        root.children.extend([2, 3]);
        let mut all: Vec<Box<dyn control::Control>> = vec![
            Box::new(groupbox::GroupBox::new(TextControlBase::new(root))),
            Box::new(Sentence(label)),
            Box::new(Sentence(TextControlBase::new(next))),
        ];
        layout::perform_layout(&mut all, 1);
        assert_eq!(all[1].base().h, height, "width {width}");
        assert_eq!(all[2].base().y, all[1].base().y + height as i32, "width {width}");
    }
}

#[test]
fn tab_reaches_rows_that_can_be_clicked() {
    use control::{Control, ControlBase, TextControlBase, EVENT_CLICK};
    extern "C" fn click(_: u32, _: u32, _: u64) {}
    let row = |id, children: &[u32], clicks| {
        let mut base = ControlBase::new(id, 1, 0, 0, 200, 40);
        base.children.extend(children.iter().copied());
        let mut row = view::View::new(base);
        if clicks {
            row.set_event_callback(EVENT_CLICK, click, 0);
        }
        Box::new(row) as Box<dyn Control>
    };
    let label = |id| Box::new(Sentence(TextControlBase::new(ControlBase::new(id, 2, 0, 0, 50, 20)))) as Box<dyn Control>;
    let mut all = vec![
        row(2, &[3], true),   // a row with a label
        label(3),
        row(4, &[5], false),  // only shows something
        label(5),
        row(6, &[2], true),   // contains a row of its own
        row(7, &[], true),    // an empty area that takes clicks
        Box::new(scroll_view::ScrollView::new(ControlBase::new(8, 1, 0, 0, 200, 90))),
    ];
    let stops: Vec<u32> = (2..9).filter(|&id| control::tab_stop(&all, id)).collect();
    assert_eq!(stops, [2]);
    assert!(all[0].handle_key_down(control::KEY_ENTER, 0, 0).fire_click);
    assert!(all[0].handle_key_down(control::KEY_SPACE, 0, 0).fire_click);
    assert!(!all[0].handle_key_down(b'a' as u32, 0, 0).consumed);
    // The outer row takes over once the inner one cannot be used.
    all[0].base_mut().disabled = true;
    assert!(control::tab_stop(&all, 6));
}

#[test]
fn arrow_keys_move_between_the_rows_of_a_list() {
    use control::{next_row, one_stop_per_group, Control, ControlBase, TextControlBase};
    use control::{EVENT_CLICK, KEY_DOWN, KEY_LEFT, KEY_RIGHT, KEY_UP};
    extern "C" fn click(_: u32, _: u32, _: u64) {}
    // Three rows of two cells each, 2 to 7, with a label inside every cell
    let mut root = ControlBase::new(1, 0, 0, 0, 200, 120);
    root.children.extend(2..8);
    let mut all: Vec<Box<dyn Control>> = vec![Box::new(view::View::new(root))];
    for id in 2..8u32 {
        let at = id as i32 - 2;
        let mut base = ControlBase::new(id, 1, at % 2 * 100, at / 2 * 40, 100, 40);
        base.children.push(id + 10);
        let mut cell = view::View::new(base);
        cell.set_event_callback(EVENT_CLICK, click, 0);
        all.push(Box::new(cell));
        all.push(Box::new(Sentence(TextControlBase::new(ControlBase::new(id + 10, id, 0, 0, 50, 20)))));
    }
    let stops = |focused| {
        let mut stops: Vec<u32> = (2..8).collect();
        one_stop_per_group(&all, &mut stops, focused);
        stops
    };
    assert_eq!(stops(None), [2]);
    assert_eq!(stops(Some(5)), [5]);
    assert_eq!(next_row(&all, 2, KEY_DOWN), Some(4));
    assert_eq!(next_row(&all, 5, KEY_UP), Some(3));
    assert_eq!(next_row(&all, 2, KEY_RIGHT), Some(3));
    assert_eq!(next_row(&all, 4, KEY_LEFT), None);
    assert_eq!(next_row(&all, 7, KEY_DOWN), None);
    assert_eq!(next_row(&all, 2, b'a' as u32), None);
    all[3].base_mut().visible = false;
    assert_eq!(next_row(&all, 2, KEY_RIGHT), None);
    all[1].base_mut().tab_index = control::NO_TAB_STOP;
    assert!(!control::tab_stop(&all, 2));
}

#[test]
fn only_a_view_that_is_a_button_shows_the_focus() {
    use control::{Control, ControlBase, EVENT_CLICK};
    extern "C" fn click(_: u32, _: u32, _: u64) {}
    let mut v = view::View::new(ControlBase::new(1, 0, 0, 0, 100, 40));
    v.handle_focus();
    let paint = |v: &view::View| {
        let mut pixels = vec![0u32; 100 * 40];
        v.render(&draw::Surface(pixels.as_mut_ptr(), 100, 40), 0, 0);
        pixels.iter().any(|&p| p != 0)
    };
    assert!(!paint(&v));
    v.set_event_callback(EVENT_CLICK, click, 0);
    assert!(paint(&v));
}

#[test]
fn the_text_cursor_blinks_and_stays_visible_while_typing() {
    use caret::{Clock, HALF_MS};
    let mut clock = Clock::default();
    // Without a text field nothing wakes the program.
    assert!(!clock.update(0, None));
    assert_eq!(clock.wait_ms(0), None);

    assert!(clock.update(1000, Some(7)));
    assert_eq!(clock.wait_ms(1000), Some(HALF_MS));
    assert!(!clock.update(1000 + HALF_MS - 1, Some(7)));
    assert!(clock.update(1000 + HALF_MS, Some(7)));
    assert!(clock.update(1000 + 2 * HALF_MS, Some(7)));
    // A key shows a hidden cursor and starts the time again.
    assert!(clock.update(1000 + 3 * HALF_MS, Some(7)));
    let typed = 1010 + 3 * HALF_MS;
    clock.wake(typed);
    assert!(clock.update(typed, Some(7)));
    assert!(!clock.update(typed + HALF_MS - 1, Some(7)));
    // Hidden and quiet while another window has the keys.
    clock.leave();
    assert!(clock.update(typed + 100, Some(7)));
    assert!(!clock.update(typed + 5000, Some(7)));
    assert_eq!(clock.wait_ms(typed + 5000), None);
    // The next field starts visible.
    assert!(clock.update(typed + 6000, Some(8)));
    assert_eq!(clock.wait_ms(typed + 6000), Some(HALF_MS));
    assert!(!clock.update(typed + 6100, None));
    assert_eq!(clock.wait_ms(typed + 6100), None);
}

#[test]
fn an_empty_field_shows_the_text_cursor_before_its_hint() {
    let mut f = field("");
    f.placeholder = b"Password".to_vec();
    f.text_base.base.w = 180;
    f.text_base.base.h = 30;
    // One row through the text, without the edges of the frame.
    let paint = |f: &textfield::TextField| {
        let mut pixels = vec![0xff101010u32; 200 * 40];
        f.render(&draw::Surface(pixels.as_mut_ptr(), 200, 40), 0, 0);
        let accent = theme::colors().accent;
        pixels[200 * 15 + 4..200 * 15 + 176].iter().filter(|&&p| p == accent).count()
    };
    assert_eq!(paint(&f), 0);
    f.handle_focus();
    assert_eq!(paint(&f), 2);
    assert!(f.has_caret());
}

#[test]
fn json_numbers_are_exact() {
    for text in ["0.1", "-2.5e-7", "123456.789", "1.7976931348623157e308"] {
        assert_eq!(json::Value::parse(text).unwrap().as_f64(), text.parse().ok());
    }
    assert_eq!(json::Value::parse("1e999").unwrap().as_f64(), Some(f64::MAX));
}
