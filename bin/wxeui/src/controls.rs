//! Translate Win32 child handles into native widgets. Only handles allocated
//! here can be addressed, never arbitrary IDs from the compositor.
extern crate alloc;
use alloc::{rc::Rc, string::String, vec, vec::Vec};
use anyos_std::news;
use core::{cell::Cell, sync::atomic::Ordering};
use libanyui_client::{self as ui, dpi, Widget};
use libwxeui::*;

use crate::combo::Combo;

#[path = "sprites.rs"]
mod sprites;

struct Band {
    hwnd: u32,
    id: u32,
    break_line: bool,
    width: u32,
    height: u32,
}

struct Tool {
    tip: u32,
    owner: u32,
    id: u64,
    target: u32,
}

// A Windows tab control includes the document area. anyUI's TabBar
// draws just the single row of labels, leaving the page to the client.
const TAB_ROW_HEIGHT: u32 = 28;
const COMBO_HEIGHT: u32 = 26;
struct Child {
    tab_height: u32,
    page: Option<ui::View>, // holds the windows inside a tab control
    z_order: i64, // highest first. A new child starts below the others.
    kind: u32,
    parent: u32,
    bands: Vec<Band>,
    combo: Option<Combo>,
    links: Option<crate::syslink::Links>,
    items: Vec<(String, u32, u32)>,
    list_focus: Option<Rc<Cell<u32>>>,
    hwnd: u32,
    id: u32,
    ctrl: ui::Control,
    edit: Option<ui::TextArea>,
    modified: Rc<Cell<bool>>,
    incomplete: bool,
    visible: bool,
    enabled: bool,
    tab_stop: bool,
    read_only: bool,
    progress: (i32, i32, i32, i32), // low, high, position, step
    label_color: u32,
    appearance: u32,
    shade: Option<u32>, // middle of the last frame a program-drawn window presented
    button_type: u32,
    mark: Rc<Cell<u32>>, // BST_ value of buttons that the program checks itself
    caption_style: mnemonic::CaptionStyle,
    requested_font: u16,
    face: Option<ui::ImageView>,
    layer: Option<(u32, u32, u32)>,
    sprites: Option<sprites::Sprites>,
    pushed: bool,
    caption: Option<String>,
    keys: Vec<char>,
    group: bool,
}

impl Child {
    fn pixel_alpha(&self) -> bool {
        self.layer.is_some_and(|(flags, ..)| flags & 4 != 0)
    }

    fn owner_drawn(&self) -> bool {
        matches!((self.kind, self.button_type), (STATIC, 13) | (BUTTON, 11))
    }

    fn reflow(&self) {
        if self.caption_style.wrap {
            if let Some(source) = &self.caption {
                let text = mnemonic::parse(source, self.caption_style.literal).0;
                let (width, height) = self.ctrl.get_size();
                let (font, display) = mnemonic::fit_label(
                    self.requested_font,
                    height,
                    |size| crate::draw_text::wrap_label(&text, width, size),
                    |size| ui::measure_text("Ag", 0, size).1,
                );
                if self.ctrl.get_font_size() != u32::from(font) {
                    self.ctrl.set_font_size(u32::from(font));
                }
                self.ctrl.set_text(&display);
            }
        }
    }

    // Reserve the backing image before attaching nested HWNDs. The native
    // view paints in insertion order, even when the parent draws last.
    fn backing_view(&mut self) -> ui::ImageView {
        let ctrl = &self.ctrl;
        // Dialog units can map square SS_ICON placeholders to rectangular pixels.
        let icon = self.kind == STATIC && self.button_type == 3;
        *self.face.get_or_insert_with(|| {
            let view = ui::ImageView::new(0, 0);
            view.set_scale_mode(if icon { ui::SCALE_FIT } else { ui::SCALE_STRETCH });
            if !icon {
                // An empty ImageView draws a placeholder.
                view.set_pixels(&[0], 1, 1);
            }
            ctrl.add_child(view.id());
            view
        })
    }

    fn present(&mut self, pixels: &[u32], width: u32, height: u32) {
        let (w, h) = self.ctrl.get_size();
        let face = self.backing_view();
        face.set_size(w, h);
        let Some((flags, key, alpha)) = self.layer else {
            face.set_pixels(pixels, width, height);
            return;
        };
        if flags & 4 != 0 {
            // DirectComposition works with premultiplied colors.
            let mut frame = Vec::new();
            if frame.try_reserve_exact(pixels.len()).is_err() { return; }
            frame.extend(pixels.iter().map(|&pixel| {
                let a = pixel >> 24;
                if a == 0 || a == 255 { return if a == 0 { 0 } else { pixel }; }
                let channel = |shift: u32| ((((pixel >> shift) & 255) * 255 + a / 2) / a).min(255) << shift;
                a << 24 | channel(16) | channel(8) | channel(0)
            }));
            face.set_pixels(&frame, width, height);
            return;
        }
        // Apply the COLORREF key to the source before applying global alpha.
        // ImageView composites straight ARGB against the actual parent.
        let rgb = (key & 0xff00) | ((key & 255) << 16) | ((key >> 16) & 255);
        let opacity = if flags & 2 != 0 { alpha } else { 255 };
        let mut frame = Vec::new();
        if frame.try_reserve_exact(pixels.len()).is_err() { return; }
        frame.extend(pixels.iter().map(|pixel| {
            let color = pixel & 0xffffff;
            if flags & 1 != 0 && color == rgb { 0 } else { color | (opacity << 24) }
        }));
        face.set_pixels(&frame, width, height);
    }

    fn checked(&self) -> u32 {
        match self.button_type {
            _ if self.kind != BUTTON => 0,
            2 | 4 | 5 => self.mark.get(),
            3 | 6 | 9 => self.ctrl.get_state(),
            _ => 0,
        }
    }

    fn transparent(&self) -> bool {
        matches!(self.kind, STATIC | SYSLINK) || (self.kind == BUTTON && matches!(self.button_type, 2..=6 | 9))
    }
}

// Windows reports UTF-16 offsets. TextArea stores UTF-8 byte positions.
// Clip out-of-range positions and never split a surrogate pair.
fn edit_offset(text: &str, units: u32) -> u32 {
    let mut left = units as usize;
    for (offset, ch) in text.char_indices() {
        let Some(n) = left.checked_sub(ch.len_utf16()) else { return offset as u32 };
        left = n;
    }
    text.len() as u32
}

// Keep original captions for GetWindowText. Only labels and buttons
// opt into access keys, so edit text and SS_NOPREFIX stay literal.
fn caption(text: &str, literal: bool) -> (String, Vec<char>, u32) {
    let (display, marks) = mnemonic::parse(text, literal);
    let cue = marks.first().map_or(0, |p| *p as u32 + 1);
    let keys = marks.into_iter().filter_map(|p| display[p..].chars().next()).collect();
    (display, keys, cue)
}

fn button_color(style: u32, pushed: bool) -> u32 {
    let theme = ui::theme::colors();
    match (style, pushed) {
        (1, true) => theme.accent_hover,
        (1, false) => theme.accent,
        (_, true) => theme.control_pressed,
        _ => 0,
    }
}

pub struct Controls {
    pub pointer: crate::pointer::Pointer,
    scale: u32,
    children: Vec<Child>,
    tools: Vec<Tool>,
    parent: u32,
    title: String,
    /// The window reports what is chosen in its menu.
    menu: bool,
    control_base: u32,
    next_child: u32,
    radio_click: Rc<Cell<u32>>,
    focus: u32,
    buf: Vec<u8>,
    control_pixels: Vec<u32>,
    /// The composition tree between the window's own picture and its children.
    backdrop: Option<sprites::Sprites>,
    canvas: Option<ui::Control>,
    canvas_size: (u32, u32),
    svg_ready: bool,
    fonts_ready: bool,
    labels_changed: bool,
    progress: anyos_std::dock::Progress,
    icon: Option<crate::dock_icon::Published>,
}

impl Controls {
    fn refresh_list(child: &Child) {
        let grid = ui::DataGrid::from_id(child.ctrl.id());
        let mut data = Vec::new();
        for (i, (text, ..)) in child.items.iter().enumerate() {
            if i != 0 { data.push(0x1e); }
            data.extend(text.bytes().map(|b| if matches!(b, 0x1e | 0x1f) { b' ' } else { b }));
        }
        grid.set_row_count(child.items.len() as u32);
        grid.set_data_raw(&data);
    }

    // Native edit widgets handle their own input. Registered child HWNDs
    // receive key messages through the PE message queue.
    pub fn focused_window(&self) -> u32 {
        self.children.iter().find(|c| c.hwnd == self.focus && c.kind == CUSTOM_CHILD)
            .map_or(0, |c| c.hwnd)
    }

    pub fn new(parent: u32, title: &str, scale: u32, control_base: u32) -> Self {
        Self {
            backdrop: None,
            canvas: None,
            canvas_size: (0, 0),
            scale,
            children: Vec::new(),
            tools: Vec::new(),
            parent,
            title: String::from(title),
            menu: false,
            control_base,
            next_child: 0,
            radio_click: Rc::new(Cell::new(0)),
            focus: 0,
            buf: vec![0; TEXT_CAP],
            control_pixels: Vec::new(),
            svg_ready: false,
            fonts_ready: false,
            labels_changed: false,
            pointer: Default::default(),
            progress: anyos_std::dock::Progress::Hidden,
            icon: None,
        }
    }

    /// The canvas holds the window's own picture.
    pub fn set_canvas(&mut self, canvas: ui::Control) {
        self.canvas = Some(canvas);
    }

    /// The tree resolves relative sizes against the window.
    pub fn fit_backdrop(&mut self) {
        let Some(canvas) = self.canvas else { return };
        let size = canvas.get_size();
        if size != self.canvas_size {
            self.canvas_size = size;
            if let Some(scene) = &self.backdrop {
                let _ = scene.update(size, self.scale);
            }
        }
    }

    pub fn present_child(&mut self, hwnd: u32, pixels: &[u32], width: u32, height: u32, alpha: bool) {
        if let Some(child) = self.children.iter_mut().find(|c| c.hwnd == hwnd && (c.kind == CUSTOM_CHILD || c.owner_drawn())) {
            if alpha { child.layer = Some((4, 0, 0)); }
            child.present(pixels, width, height);
            if alpha { return; }
            child.shade = pixels.get((height / 2 * width + width / 2) as usize).copied();
            self.match_contrast(hwnd, |x, y| {
                (x < width).then(|| pixels.get(y as usize * width as usize + x as usize).copied()).flatten()
            });
        }
    }

    /// Controls sit directly over the PE's own canvas. Keep the look of the
    /// desktop unless its text would blend into that surface.
    pub fn match_label_contrast(&mut self, pixels: &[u32], width: u32, painted: bool) {
        if !painted && !self.labels_changed {
            return;
        }
        if self.labels_changed {
            // Labels can arrive after their panel has painted itself.
            for i in 0..self.children.len() {
                let (hwnd, shade) = (self.children[i].hwnd, self.children[i].shade);
                if shade.is_some() { self.match_contrast(hwnd, |_, _| shade); }
            }
        }
        self.labels_changed = false;
        self.match_contrast(self.parent, |x, y| {
            (x < width).then(|| pixels.get(y as usize * width as usize + x as usize).copied()).flatten()
        });
    }

    fn match_contrast(&mut self, parent: u32, sample: impl Fn(u32, u32) -> Option<u32>) {
        fn brightness(color: u32) -> i32 {
            let rgb = color as i32;
            (54 * ((rgb >> 16) & 255) + 183 * ((rgb >> 8) & 255) + 19 * (rgb & 255)) / 256
        }
        let native = brightness(ui::theme::colors().text);
        for ch in &mut self.children {
            let group = ch.kind == BUTTON && ch.button_type == 7;
            if ch.parent != parent {
                continue;
            }
            let (x, y) = ch.ctrl.get_position();
            let (w, h) = ch.ctrl.get_size();
            let x = dpi::edge(x.saturating_add((w / 2) as i32), self.scale);
            let y = dpi::edge(y.saturating_add((h / 2) as i32), self.scale);
            if x < 0 || y < 0 {
                continue;
            }
            let Some(pixel) = sample(x as u32, y as u32) else {
                continue;
            };
            let bg = brightness(pixel);
            let color = if (native - bg).abs() >= 115 {
                0 // restore the theme default
            } else if bg >= 128 {
                0xff161616
            } else {
                0xfffafafa
            };
            // Buttons, lists and fields take the appearance that belongs to
            // the background, disabled ones too.
            let appearance = match color {
                0 => 0,
                _ if bg >= 128 => 2,
                _ => 1,
            };
            if ch.appearance != appearance {
                ch.ctrl.set_appearance(appearance);
                ch.appearance = appearance;
            }
            if !(group || ch.transparent()) || !ch.enabled {
                continue;
            }
            if group && ch.label_color != color {
                // The card of the theme would hide the background that the
                // labels on it are matched with.
                let shade = |shift: u32| {
                    let c = (pixel >> shift) & 255;
                    if bg >= 128 { c - c * 6 / 255 } else { c + (255 - c) * 14 / 255 }
                };
                ch.ctrl.set_color(if color == 0 { 0 } else { 0xff00_0000 | shade(16) << 16 | shade(8) << 8 | shade(0) });
                ch.ctrl.set_text_color(color);
                ch.label_color = color;
            } else if ch.label_color != color {
                if let Some(links) = &mut ch.links {
                    links.set_label_color(color);
                } else {
                    ch.ctrl.set_text_color(color);
                }
                ch.label_color = color;
            }
        }
    }

    fn check_radio(&self, index: usize) {
        let parent = self.children[index].parent;
        let first = self.children[..=index].iter()
            .rposition(|c| c.parent == parent && c.group).unwrap_or(0);
        for (i, ch) in self.children.iter().enumerate().skip(first) {
            if ch.parent != parent { continue; }
            if i != first && ch.group { break; }
            if ch.kind == BUTTON && ch.button_type == 9 {
                ch.ctrl.set_state((i == index) as u32);
            }
        }
    }

    // Handle a physical Alt chord in the window that owns these controls.
    // Ctrl+Alt and AltGr stay available for keyboard layout input.
    pub fn access_key(&mut self, surface: &Surface, key: char) -> bool {
        let eligible = |ch: &Child| ch.parent == self.parent && ch.visible && ch.enabled;
        let count = self.children.len();
        let start = self.children.iter().position(|c| c.hwnd == self.focus)
            .map_or(0, |i| i + 1);
        let Some(index) = (0..count).map(|i| (start + i) % count).find(|&i| {
            let child = &self.children[i];
            eligible(child) && child.keys.iter().any(|c| c.to_lowercase().eq(key.to_lowercase()))
        }) else { return false };
        let source = &self.children[index];
        // Static labels and group boxes transfer focus to their next tab stop.
        let label = source.kind == STATIC || source.button_type == 7;
        let target = if label {
            let Some(i) = (1..count).map(|n| (index + n) % count).find(|&i| {
                let ch = &self.children[i];
                eligible(ch) && ch.tab_stop && ch.kind != STATIC
            }) else { return false };
            i
        } else {
            index
        };
        let child = &self.children[target];
        child.ctrl.focus();
        self.focus = child.hwnd;
        if label {
            return true;
        }
        match child.button_type {
            3 | 6 => child.ctrl.set_state((child.ctrl.get_state() == 0) as u32),
            9 => self.check_radio(target),
            _ => {}
        }
        surface.push(WM_COMMAND, child.id & 0xffff, child.hwnd);
        true
    }

    pub fn poll(
        &mut self,
        win: &ui::Window,
        surface: &'static Surface,
        position: impl FnOnce([u32; 6]) -> bool,
    ) {
        // Native radio widgets are siblings in the dialog's existing view.
        // Settle WS_GROUP selection before the parent can query BM_GETCHECK.
        let clicked = self.radio_click.replace(0);
        if clicked != 0 {
            if let Some(i) = self.children.iter().position(|ch| ch.hwnd == clicked) {
                self.check_radio(i);
            }
        }
        let cmd = &surface.command;
        let op = cmd.op.load(Ordering::Acquire);
        if op != 0 {
            surface.begin_control_command(op);
        }
        if matches!(op, OPEN_FILE_W | SAVE_FILE_W) {
            let default = cmd.read_text(&mut self.buf).map(String::from);
            if cmd.target.load(Ordering::Relaxed) != self.parent || default.is_none() {
                cmd.result.store(0, Ordering::Relaxed);
                cmd.op.store(0, Ordering::Release);
                news::tell_owner();
                return;
            }
            let mut title_buf = [0; 1024];
            let title = cmd.dialog_title(&mut title_buf).unwrap_or("");
            // Acknowledge before the nested event loop. The guest waits on
            // dialog_result without a command timeout while the user chooses.
            cmd.result.store(1, Ordering::Relaxed);
            cmd.op.store(0, Ordering::Release);
            news::tell_owner();
            let path = ui::FileDialog::file_with_title(
                title,
                if op == SAVE_FILE_W { default.as_deref() } else { None },
            );
            let ok = path.is_some_and(|p| !p.is_empty() && cmd.set_text(&p));
            cmd.set_args(&[self.children.iter().any(|ch| ch.kind == RICHEDIT) as u32]);
            surface.dialog_result.store(ok as u32, Ordering::Release);
            return;
        }
        if op != 0 {
            let result = if op == SET_POS && cmd.target.load(Ordering::Relaxed) == self.parent {
                position(cmd.args()) as u32
            } else {
                self.execute(win, surface, op).unwrap_or(0)
            };
            cmd.result.store(result, Ordering::Relaxed);
            cmd.op.store(0, Ordering::Release);
            news::tell_owner();
        }
    }

    fn update_title(&self, win: &ui::Window, surface: &Surface) {
        let incomplete = self.children.iter().any(|ch| ch.incomplete);
        surface
            .incomplete_edit
            .store(incomplete as u32, Ordering::Release);
        if incomplete {
            win.set_title(&alloc::format!(
                "WXE: document not loaded, Ctrl+S disabled - {}",
                self.title
            ));
        } else {
            win.set_title(&self.title);
        }
    }

    // A reparented child may be older than its parent.
    fn subtree(&self, hwnd: u32) -> [bool; CONTROL_LIMIT as usize] {
        let mut affected = [false; CONTROL_LIMIT as usize];
        let Some(slot) = affected.get_mut(hwnd.wrapping_sub(self.control_base) as usize) else {
            return affected;
        };
        *slot = true;
        loop {
            let mut changed = false;
            for child in &self.children {
                let slot = (child.hwnd - self.control_base) as usize;
                let parent = child.parent.wrapping_sub(self.control_base) as usize;
                if !affected[slot] && affected.get(parent) == Some(&true) {
                    affected[slot] = true;
                    changed = true;
                }
            }
            if !changed { break; }
        }
        affected
    }

    // The tab strip of the desktop is one row high. Windows inside the tab
    // control get an area of its full size, behind the strip and all siblings.
    fn tab_page(&mut self, win: &ui::Window, hwnd: u32) -> Option<ui::View> {
        let idx = self.children.iter().position(|c| c.hwnd == hwnd)?;
        let Child { page, parent, ctrl, tab_height, visible, .. } = &self.children[idx];
        if let Some(page) = page { return Some(*page); }
        let page = ui::View::new();
        let (x, y) = ctrl.get_position();
        page.set_position(x, y);
        page.set_size(ctrl.get_size().0, *tab_height);
        page.set_visible(*visible);
        let parent = *parent;
        match self.children.iter().find(|c| c.hwnd == parent) {
            Some(up) => up.page.unwrap_or(ui::View::from_id(up.ctrl.id())).add(&page),
            None => win.add(&page),
        }
        for sibling in self.children.iter().filter(|c| c.parent == parent) {
            sibling.ctrl.bring_to_front();
        }
        self.children[idx].page = Some(page);
        Some(page)
    }

    // Custom child windows have explicit positions. Only publish their
    // root-relative rectangles after anyUI has applied the move. A moved
    // parent changes every nested client origin, even without WM_SIZE.
    fn publish_geometry(&self, surface: &Surface, hwnd: u32) {
        let affected = self.subtree(hwnd);
        for child in &self.children {
            if !affected[(child.hwnd - self.control_base) as usize] {
                continue;
            }
            let (x, y) = child.ctrl.get_abs_position();
            let (w, h) = child.ctrl.get_size();
            let (x, w) = dpi::span(x, w, self.scale);
            let (y, h) = dpi::span(y, h, self.scale);
            surface.publish_child_rect(child.hwnd, x, y, w, h);
        }
    }

    fn layout_bands(&self, idx: usize, surface: &Surface) {
        let bar = &self.children[idx];
        let width = bar.ctrl.get_size().0;
        let (mut x, mut y, mut height) = (0u32, 0u32, 0u32);
        for band in &bar.bands {
            let Some(ch) = self
                .children
                .iter()
                .find(|ch| ch.hwnd == band.hwnd && ch.visible)
            else {
                continue;
            };
            if band.break_line || x + band.width > width {
                x = 0;
                y += height;
                height = 0;
            }
            ch.ctrl.set_position(x as i32, y as i32);
            ch.ctrl.set_size(band.width.min(width), band.height);
            x += band.width;
            height = height.max(band.height);
        }
        bar.ctrl.set_size(width, (y + height).min(4096));
        self.publish_geometry(surface, bar.hwnd);
    }

    fn execute(&mut self, win: &ui::Window, surface: &'static Surface, op: u32) -> Option<u32> {
        let cmd = &surface.command;
        let target = cmd.target.load(Ordering::Relaxed);
        let [a, b, c, d, e, f] = cmd.args();
        let scale = self.scale;
        let pos = |v: u32| dpi::logical_edge((v as i32).clamp(-4096, 4096), scale);
        let size = |v: u32| dpi::logical_size(v.min(4096), scale).max(u32::from(v != 0));
        if op == CHILD_SPRITES && target == self.parent && a as usize <= SPRITE_LIMIT {
            let bytes = if a == 0 { &[][..] } else { cmd.read_bytes(&mut self.buf)? };
            if bytes.len() != a as usize * SPRITE_BYTES { return None; }
            let canvas = self.canvas?;
            sprites::Sprites::attach(&mut self.backdrop, canvas, bytes, scale)?;
            self.canvas_size = canvas.get_size();
            return Some(1);
        }
        if op == WINDOW_REGION && target == self.parent && a <= 3 {
            // The kernel has refused regions that cut a native title bar and
            // passes client coordinates.
            let rect = (a & 1 != 0).then_some([b as i32, c as i32, d as i32, e as i32]);
            if !win.set_clip(rect, scale) {
                return None;
            }
            if a & 2 != 0 {
                surface.push(WM_PAINT, 0, 0);
            }
            return Some(1);
        }
        if op == WINDOW_CURSOR && target == self.parent && a <= 3 {
            if a == 2 {
                self.pointer.replace(b, cmd.read_bytes(&mut self.buf)?)?;
            } else {
                self.pointer.replace(0, &[])?;
            }
            match a {
                1 => win.set_cursor_visible(true),
                3 => win.set_cursor_visible(false), // Relative motion until shown or replaced
                _ => win.use_software_cursor(),
            }
            return Some(1);
        }
        if op == DRAW_TEXT && target == self.parent {
            if !self.fonts_ready {
                self.fonts_ready = libfont_client::init();
            }
            return self.fonts_ready.then(|| crate::draw_text::execute(cmd, &mut self.buf))?;
        }
        if op == RELATED_WINDOW && a != 5 {
            let item = self.children.iter().find(|ch| ch.hwnd == target)?;
            let peers = self.children.iter().filter(|ch| ch.parent == item.parent);
            let sibling = match a {
                0 => peers.max_by_key(|ch| ch.z_order),
                1 => peers.min_by_key(|ch| ch.z_order),
                2 => peers.filter(|ch| ch.z_order < item.z_order).max_by_key(|ch| ch.z_order),
                3 => peers.filter(|ch| ch.z_order > item.z_order).min_by_key(|ch| ch.z_order),
                6 => Some(item),
                _ => None,
            };
            return Some(sibling.map_or(0, |ch| ch.hwnd));
        }
        if op == TOP_WINDOW || op == RELATED_WINDOW {
            return Some(self.children.iter().filter(|ch| ch.parent == target)
                .max_by_key(|ch| ch.z_order).map_or(0, |ch| ch.hwnd));
        }
        if op == BRING_TO_TOP {
            // A PE can only address this host's window or one of its controls.
            if target != self.parent {
                // Keep keyboard traversal and dialog IDs independent of stacking.
                let next = self.children.iter().map(|ch| ch.z_order).max().unwrap_or(0) + 1;
                let child = self.children.iter_mut().find(|ch| ch.hwnd == target)?;
                child.ctrl.bring_to_front();
                child.z_order = next;
            }
            // The desktop keeps a hidden window like a minimized one and would
            // put it on the screen. In Windows it stays hidden.
            let shown = surface.window_style.load(Ordering::Acquire) & WS_VISIBLE != 0;
            if shown || surface.lent.load(Ordering::Acquire) != 0 {
                if surface.background.load(Ordering::Acquire) == 0 { ui::focus_by_tid(anyos_std::process::getpid()); }
            }
            return Some(1);
        }
        if op == WINDOW_PROGRESS && target == self.parent {
            use anyos_std::dock::{set_progress, Progress};
            let (kind, value) = self.progress.parts();
            let next = if a == u32::MAX {
                Progress::from_parts(kind.max(2), b)?
            } else {
                Progress::from_parts(a, value)?
            };
            if next != self.progress {
                if !set_progress(target, next) {
                    return None;
                }
                self.progress = next;
            }
            return Some(1);
        }
        if op == WINDOW_MENU && target == self.parent {
            let bytes = cmd.read_bytes(&mut self.buf)?;
            // Without menus the desktop shows its own menu for the program.
            const EMPTY: [u8; 8] = [0x55, 0x4e, 0x45, 0x4d, 0, 0, 0, 0];
            let menu = ui::MenuBar::set(win.id(), if bytes.is_empty() { &EMPTY } else { bytes });
            if !self.menu {
                self.menu = true;
                let window = self.parent;
                menu.on_item(move |e| {
                    if e.item_id >> 16 == 1 {
                        surface.push_to(window, WM_COMMAND, e.item_id & 0xffff, 0);
                    }
                });
            }
            return Some(1);
        }
        if op == WINDOW_ICON && target == self.parent {
            let bytes = cmd.read_bytes(&mut self.buf)?;
            // Without an icon of its own the Dock shows that of the program.
            self.icon = if a == 0 && b == 0 && bytes.is_empty() {
                None
            } else {
                Some(crate::dock_icon::publish(a, b, bytes)?)
            };
            return Some(1);
        }
        if op == GET_FOCUS && target == self.parent {
            return Some(self.focus);
        }
        if op == NEXT_DLG_TAB {
            let count = self.children.len();
            if count == 0 {
                return None;
            }
            let back = b != 0;
            let mut index = if a == 0 || a == target {
                if back { 0 } else { count - 1 }
            } else {
                self.children.iter().position(|ch| ch.hwnd == a && ch.parent == target)?
            };
            for _ in 0..count {
                index = (index + if back { count - 1 } else { 1 }) % count;
                let ch = &self.children[index];
                if ch.parent == target && ch.visible && ch.enabled && ch.tab_stop {
                    return Some(ch.hwnd);
                }
            }
            return Some(a);
        }
        if op == GET_DLG_ITEM {
            let hwnd = self
                .children
                .iter()
                .find(|ch| ch.parent == target && ch.id == a)
                .map(|ch| ch.hwnd)?;
            if target == self.parent {
                surface.publish_root_item(a, hwnd);
            }
            return Some(hwnd);
        }
        if op == CREATE_CONTROL && self.children.len() < CONTROL_LIMIT as usize {
            // CW_USEDEFAULT applies to overlapped windows only. For child
            // windows it resets both values in the position or size pair.
            const DEFAULT: u32 = i32::MIN as u32;
            let (c, d) = if c == DEFAULT { (0, 0) } else { (c, d) };
            let (e, f) = if e == DEFAULT { (0, 0) } else { (e, f) };
            let kind = a & 0xff;
            let parent_view = if kind == TOOLTIP {
                if target != self.parent && !self.children.iter().any(|ch| ch.hwnd == target) {
                    return None;
                }
                None
            } else if target == self.parent {
                None
            } else if self.children.iter().any(|ch| ch.hwnd == target && ch.kind == TAB_CONTROL) {
                Some(self.tab_page(win, target)?)
            } else {
                let parent = self
                    .children
                    .iter_mut()
                    .find(|ch| ch.hwnd == target && matches!(ch.kind, REBAR | CUSTOM_CHILD))?;
                if kind == REBAR && parent.kind != CUSTOM_CHILD { return None; }
                if parent.kind == CUSTOM_CHILD {
                    parent.backing_view();
                }
                Some(ui::View::from_id(parent.ctrl.id()))
            };
            let mut combo = None;
            let text = cmd.read_text(&mut self.buf)?;
            // Rotate through the reserved HWND range before reusing a slot.
            // A wizard may destroy its old page again after it has created
            // the next one. Immediate reuse would destroy the new page.
            let hwnd = (0..CONTROL_LIMIT)
                .filter_map(|i| self.control_base.checked_add((self.next_child + i) % CONTROL_LIMIT))
                .find(|h| self.children.iter().all(|child| child.hwnd != *h))?;
            self.next_child = (hwnd - self.control_base + 1) % CONTROL_LIMIT;
            let mut edit = None;
            let mut list_focus = None;
            let modified = Rc::new(Cell::new(false));
            let read_only = matches!(kind, EDIT | RICHEDIT) && (a >> 16) & 0x800 != 0;
            // ES_MULTILINE with ES_CENTER or ES_RIGHT, without ES_AUTOHSCROLL.
            let aligned_edit = read_only && (a >> 16) & 0x84 == 4 && matches!((a >> 16) & 3, 1 | 2);
            let button_type = (a >> 16) & if kind == STATIC { 31 } else { 15 };
            let mark = Rc::new(Cell::new(0));
            let caption_style = if kind == STATIC {
                mnemonic::CaptionStyle::from_static(a >> 16)
            } else {
                mnemonic::CaptionStyle::default()
            };
            let source = matches!(kind, BUTTON | STATIC).then(|| String::from(text));
            let (display, keys, cue) = source.as_deref()
                .map(|s| caption(s, caption_style.literal)).unwrap_or_default();
            let text = if source.is_some() { display.as_str() } else { text };
            let ctrl = match kind {
                REBAR | SYSLINK | CUSTOM_CHILD | TOOLTIP => **ui::View::new(),
                LIST_VIEW => {
                    let grid = ui::DataGrid::new(size(e), size(f));
                    grid.set_columns(&[ui::ColumnDef::new("").width(size(e).saturating_sub(16))]);
                    grid.set_header_height(0);
                    grid.set_row_height(20);
                    let focus = Rc::new(Cell::new(u32::MAX));
                    list_focus = Some(focus.clone());
                    grid.on_selection_changed(move |event| focus.set(event.index));
                    *grid
                }
                TAB_CONTROL => {
                    let tabs = ui::TabBar::new("");
                    tabs.show_plus(false);
                    // Link notifications use a zero-based link index. Reserve
                    // the all-ones value for the tab selection notification.
                    tabs.on_active_changed(move |_| surface.push(WM_NOTIFY, u32::MAX, hwnd));
                    **tabs
                }
                COMBO => {
                    let list = ui::ComboBox::new();
                    list.set_editable((a >> 16) & 3 != 3); // CBS_DROPDOWNLIST
                    list.on_selection_changed(move |_| {
                        surface.push(WM_COMMAND, (1 << 16) | (b & 0xffff), hwnd); // CBN_SELCHANGE
                    });
                    let ctrl = *list;
                    combo = Some(Combo::new(list, (a >> 16) & 0x100 != 0));
                    ctrl
                }
                EDIT | RICHEDIT => {
                    let area = ui::TextArea::new();
                    area.set_max_length(TEXT_CAP as u32 - 1);
                    area.set_read_only(read_only);
                    if aligned_edit {
                        area.set_state(button_type & 3);
                        area.set_color(0);
                    } else if kind == EDIT && (a >> 16) & 4 == 0 {
                        area.set_state(single_line(a >> 16));
                    } else if (a >> 16) & 0x87 == 4 {
                        // Left-aligned ES_MULTILINE without ES_AUTOHSCROLL.
                        // Visual wrapping must not add bytes to EM_GETSEL.
                        area.set_state(3);
                    }
                    area.set_text(text);
                    let dirty = modified.clone();
                    area.on_text_changed(move |_| {
                        dirty.set(true);
                        if kind == EDIT {
                            surface.push(WM_COMMAND, (0x300 << 16) | (b & 0xffff), hwnd); // EN_CHANGE
                        }
                    });
                    edit = Some(area);
                    *area
                }
                // Keep the original text available through GET_TEXT_W. An
                // owner-drawn static paints only the pixels from WM_DRAWITEM.
                STATIC if button_type == 13 => **ui::View::new(),
                STATIC | STATUS => {
                    let label = ui::Label::new(text);
                    let style = (a >> 16) & 0x1f;
                    if kind == STATIC && style <= 2 {
                        label.set_text_align(style);
                    }
                    *label
                }
                PROGRESS => *ui::ProgressBar::new(0),
                BUTTON if button_type == 7 => **ui::GroupBox::new(text),
                // The program decides about the mark of these kinds: a click only
                // reports, the state changes with BM_SETCHECK.
                BUTTON if button_type == 4 => {
                    let radio = ui::RadioButton::new(text);
                    let (id, mark) = (radio.id(), mark.clone());
                    radio.on_checked_changed(move |_| {
                        ui::Control::from_id(id).set_state((mark.get() != 0) as u32);
                        surface.push(WM_COMMAND, b & 0xffff, hwnd);
                    });
                    *radio
                }
                BUTTON if matches!(button_type, 2 | 5) => {
                    let check = ui::Checkbox::new(text);
                    let (id, mark) = (check.id(), mark.clone());
                    check.on_checked_changed(move |_| {
                        ui::Control::from_id(id).set_state((mark.get() != 0) as u32);
                        surface.push(WM_COMMAND, b & 0xffff, hwnd);
                    });
                    *check
                }
                BUTTON if button_type == 9 => {
                    let radio = ui::RadioButton::new(text);
                    let clicked = self.radio_click.clone();
                    radio.on_checked_changed(move |e| {
                        if e.checked {
                            clicked.set(hwnd);
                            surface.push(WM_COMMAND, b & 0xffff, hwnd);
                        }
                    });
                    *radio
                }
                BUTTON if matches!(button_type, 3 | 6) => {
                    let check = ui::Checkbox::new(text);
                    check.on_checked_changed(move |_| surface.push(WM_COMMAND, b & 0xffff, hwnd));
                    *check
                }
                BUTTON => {
                    let button = ui::Button::new(text);
                    button.set_color(button_color(button_type, false));
                    button.on_click(move |_| surface.push(WM_COMMAND, b & 0xffff, hwnd));
                    *button
                }
                _ => return None,
            };
            if ctrl.id() == 0 {
                return None;
            }
            // anyOS currently has no global keyboard-cue preference. Keep
            // the accelerator visible for keyboard and mouse users alike.
            if cue != 0 {
                ctrl.set_style(ui::STYLE_MNEMONIC, cue);
            }
            if kind == REBAR {
                ctrl.set_position(0, 0);
                ctrl.set_size(parent_view.as_ref().map_or_else(|| win.get_size(), |v| v.get_size()).0, 0);
            } else if kind == STATUS {
                let (width, height) = parent_view.as_ref().map_or_else(|| win.get_size(), |v| v.get_size());
                ctrl.set_position(10, height.saturating_sub(25) as i32);
                ctrl.set_size(width.saturating_sub(20), 25);
            } else {
                ctrl.set_position(pos(c), pos(d));
                let height = match kind {
                    COMBO => COMBO_HEIGHT,
                    TAB_CONTROL => size(f).min(TAB_ROW_HEIGHT),
                    _ => size(f),
                };
                ctrl.set_size(size(e), height);
            }
            if let Some(view) = parent_view {
                view.add(&ctrl);
            } else {
                win.add(&ctrl);
            }
            // A group box frames sibling controls even if the template
            // creates the frame last. Keep the edit and browse button above it.
            if kind == BUTTON && button_type == 7 {
                for ch in &self.children {
                    if ch.parent == target && !(ch.kind == BUTTON && ch.button_type == 7) {
                        ch.ctrl.bring_to_front();
                    }
                }
            }
            let mut links = (kind == SYSLINK).then(|| crate::syslink::Links::new(text, 13));
            if let Some(links) = &mut links {
                links.render(ctrl, hwnd, surface);
            }
            let visible = a & CHILD_HIDDEN == 0;
            let enabled = a & CHILD_DISABLED == 0;
            if !visible {
                ctrl.set_visible(false);
            }
            if !enabled {
                ctrl.set_enabled(false);
            }
            self.labels_changed = true;
            let z_order = self.children.iter().map(|ch| ch.z_order).min().unwrap_or(0) - 1;
            self.children.push(Child {
                z_order,
                button_type,
                mark,
                caption_style,
                requested_font: if caption_style.wrap { ctrl.get_font_size().max(1) as u16 } else { 0 },
                face: None,
                layer: None,
                sprites: None,
                pushed: false,
                // The text of a window that the program paints itself is not shown.
                caption: source.or_else(|| (kind == CUSTOM_CHILD).then(|| String::from(text))),
                keys,
                group: a & CHILD_GROUP != 0,
                links,
                parent: target,
                kind,
                combo,
                bands: Vec::new(),
                items: Vec::new(),
                list_focus,
                tab_height: size(f),
                page: None,
                hwnd,
                id: b,
                ctrl,
                edit,
                modified,
                incomplete: false,
                visible,
                enabled,
                tab_stop: a & CHILD_TABSTOP != 0,
                read_only,
                progress: (0, 100, 0, 10),
                label_color: 0,
                appearance: 0,
                shade: None,
            });
            self.children.last()?.reflow();
            surface.publish_visibility(hwnd, Some(visible));
            surface.publish_enabled(hwnd, enabled);
            if kind == CUSTOM_CHILD { surface.publish_exact(hwnd); }
            self.publish_geometry(surface, hwnd);
            return Some(hwnd);
        }
        if target == self.parent {
            match op {
                SVG_RENDER => {
                    let count = a.checked_mul(b)? as usize;
                    if !self.svg_ready {
                        self.svg_ready = libsvg_client::init();
                    }
                    if count == 0 || count > TEXT_CAP / 4 || !self.svg_ready {
                        return None;
                    }
                    let data = cmd.read_bytes(&mut self.buf)?;
                    let mut pixels = Vec::new();
                    pixels.try_reserve_exact(count).ok()?;
                    pixels.resize(count, 0u32);
                    let xml = svg_text(data)?;
                    if !libsvg_client::render(xml.as_bytes(), &mut pixels, a, b) {
                        return None;
                    }
                    for (dst, pixel) in self.buf.chunks_exact_mut(4).zip(pixels) {
                        dst.copy_from_slice(&pixel.to_le_bytes());
                    }
                    return Some(cmd.set_bytes(&self.buf[..count * 4]) as u32);
                }
                SHOW_DIALOG => {
                    let data = cmd.read_text(&mut self.buf)?;
                    let (caption, text) = data.split_at_checked(b as usize)?;
                    return Some(crate::show_dialog(a, caption, text, Some((*win, surface))) as u32);
                }
                SET_TEXT_W => {
                    self.title = String::from(cmd.read_text(&mut self.buf)?);
                    self.update_title(win, surface);
                    return Some(1);
                }
                GET_TEXT_W => return Some(cmd.set_text(&self.title) as u32),
                _ => return None,
            }
        }
        let idx = self.children.iter().position(|ch| ch.hwnd == target)?;
        if op == REPARENT_CHILD {
            if self.children[idx].kind != CUSTOM_CHILD {
                return None;
            }
            if self.children[idx].parent == a {
                return Some(1);
            }
            // Validate the entire chain before passing control IDs to anyUI.
            let mut up = a;
            for _ in 0..CONTROL_LIMIT {
                if up == target {
                    return None;
                }
                if up == self.parent {
                    break;
                }
                up = self.children.iter().find(|c| c.hwnd == up && c.kind == CUSTOM_CHILD)?.parent;
            }
            if up != self.parent {
                return None;
            }
            let ctrl = self.children[idx].ctrl;
            let (x, y) = ctrl.get_abs_position();
            let (px, py) = if a == self.parent {
                win.add(&ctrl);
                (0, 0)
            } else {
                let parent = self.children.iter_mut().find(|c| c.hwnd == a)?;
                parent.backing_view();
                parent.ctrl.add_child(ctrl.id());
                parent.ctrl.get_abs_position()
            };
            ctrl.set_position(x.saturating_sub(px), y.saturating_sub(py));
            self.children[idx].parent = a;
            self.publish_geometry(surface, target);
            self.children[idx].z_order = self.children.iter().map(|c| c.z_order).max().unwrap_or(0) + 1;
            return Some(1);
        }
        if op == WINDOW_DPI {
            return Some(dpi::scale_size(96, scale));
        }
        if op == SEND_W && self.children[idx].kind == TOOLTIP {
            if a == TTM_GETTOOLCOUNT {
                return Some(self.tools.iter().filter(|tool| tool.tip == target).count() as u32);
            }
            let id = (d as u64) << 32 | c as u64;
            let index = self.tools.iter().position(|tool| {
                tool.tip == target && tool.owner == b && tool.id == id
            });
            if matches!(a, TTM_DELTOOLA | TTM_DELTOOLW) {
                let tool = self.tools.remove(index?);
                if let Some(ch) = self.children.iter().find(|ch| ch.hwnd == tool.target) {
                    ch.ctrl.set_tooltip("");
                }
                return Some(0);
            }
            // TTF_IDISHWND identifies the control directly. Rectangle tools
            // use their containing control until per-region hover is available.
            let hwnd = if e & 1 != 0 { u32::try_from(id).ok()? } else { b };
            let ctrl = self.children.iter().find(|ch| ch.hwnd == hwnd).map(|ch| ch.ctrl);
            if (ctrl.is_none() && hwnd != self.parent)
                || (b != self.parent && !self.children.iter().any(|ch| ch.hwnd == b)) {
                return None;
            }
            let text = cmd.read_text(&mut self.buf)?;
            match a {
                TTM_ADDTOOLA | TTM_ADDTOOLW if index.is_none() && self.tools.len() < 4096 => {
                    self.tools.push(Tool { tip: target, owner: b, id, target: hwnd });
                }
                TTM_UPDATETIPTEXTA | TTM_UPDATETIPTEXTW if self.tools.get(index?).is_some_and(|t| t.target == hwnd) => {}
                _ => return None,
            }
            if let Some(ctrl) = ctrl {
                ctrl.set_tooltip(text);
            }
            return Some(1);
        }
        if op == REBAR_INSERT {
            if self.children[idx].kind != REBAR
                || self.children[idx].bands.iter().any(|band| band.id == b)
                || self.children[idx].bands.iter().any(|band| band.hwnd == a)
            {
                return None;
            }
            let ctrl = self
                .children
                .iter()
                .find(|ch| ch.hwnd == a && ch.parent == target)?
                .ctrl;
            let (w, h) = ctrl.get_size();
            self.children[idx].bands.push(Band {
                hwnd: a,
                id: b,
                break_line: c & 1 != 0,
                width: size(d).max(w),
                height: size(e).max(h),
            });
            self.layout_bands(idx, surface);
            return Some(1);
        }
        if op == SEND_W && self.children[idx].kind == REBAR {
            let bands = &self.children[idx].bands;
            return match a {
                0x410 => Some(
                    bands
                        .iter()
                        .position(|band| band.id == b)
                        .map_or(u32::MAX, |i| i as u32),
                ),
                0x41b => Some(dpi::scale_size(self.children[idx].ctrl.get_size().1, scale)),
                0x423 => {
                    let hwnd = bands.get(b as usize)?.hwnd;
                    let child = self.children.iter_mut().find(|ch| ch.hwnd == hwnd)?;
                    child.visible = c != 0;
                    child.ctrl.set_visible(child.visible);
                    surface.publish_visibility(hwnd, Some(child.visible));
                    self.layout_bands(idx, surface);
                    Some(1)
                }
                _ => None,
            };
        }
        let child = &mut self.children[idx];
        let ctrl = child.ctrl;
        match op {
            CHILD_SPRITES if child.kind == CUSTOM_CHILD && a as usize <= SPRITE_LIMIT => {
                let bytes = if a == 0 { &[][..] } else { cmd.read_bytes(&mut self.buf)? };
                if bytes.len() != a as usize * SPRITE_BYTES { return None; }
                sprites::Sprites::set(child, bytes, scale)?;
                return Some(1);
            }
            CHILD_LAYER if child.kind == CUSTOM_CHILD && (1..=4).contains(&a) && c <= 255 => {
                child.layer = Some((a, b, c));
                return Some(1);
            }
            CONTROL_PIXELS if child.kind == CUSTOM_CHILD
                || child.owner_drawn()
                || (child.kind == STATIC && matches!(child.button_type, 3 | 14)) => {
                // GDI surfaces use BGRX. SS_ICON supplies an ARGB image
                // with transparency, including the legacy AND mask.
                let bytes = cmd.read_bytes(&mut self.buf)?;
                let count = a.checked_mul(b)? as usize;
                if count == 0 || count > 1024 * 1024 || c.checked_add(d)? > b
                    || bytes.len() != (a.checked_mul(d)? as usize) * 4
                {
                    return None;
                }
                let pixels = &mut self.control_pixels;
                if c == 0 {
                    pixels.clear();
                    pixels.try_reserve(count).ok()?;
                }
                if pixels.len() != (a * c) as usize {
                    return None;
                }
                let alpha = child.pixel_alpha() || (child.kind == STATIC && !child.owner_drawn());
                pixels.extend(bytes.chunks_exact(4).map(|p| {
                    u32::from_le_bytes([p[0], p[1], p[2], if alpha { p[3] } else { 255 }])
                }));
                if pixels.len() == count {
                    child.present(pixels, a, b);
                    pixels.clear();
                }
                return Some(1);
            }
            EDIT_LOAD_FAILED | SET_TEXT_W => {
                let text = cmd.read_text(&mut self.buf)?;
                if op == EDIT_LOAD_FAILED || (child.edit.is_some() && text.len() >= TEXT_CAP) {
                    child.edit?.set_read_only(true);
                    child.incomplete = true;
                    self.update_title(win, surface);
                    return Some((op == EDIT_LOAD_FAILED) as u32);
                }
                if let Some(links) = &mut child.links {
                    links.clear();
                    *links = crate::syslink::Links::new(text, links.font);
                    links.set_label_color(child.label_color);
                    links.render(ctrl, target, surface);
                } else {
                    if child.kind == CUSTOM_CHILD {
                        child.caption = Some(String::from(text));
                    } else if let Some(source) = &mut child.caption {
                        *source = String::from(text);
                        let (display, keys, cue) = caption(text, child.caption_style.literal);
                        child.keys = keys;
                        ctrl.set_style(ui::STYLE_MNEMONIC, cue);
                        ctrl.set_text(&display);
                    } else {
                        ctrl.set_text(text);
                    }
                }
                child.reflow();
                // A new text starts at its first line, with the caret in front.
                if let Some(edit) = &child.edit {
                    edit.set_cursor(0);
                }
                child.modified.set(false);
                if child.incomplete {
                    child.edit?.set_read_only(child.read_only);
                    child.incomplete = false;
                    self.update_title(win, surface);
                }
            }
            GET_TEXT_W => {
                if let Some(source) = &child.caption {
                    return Some(cmd.set_text(source) as u32);
                }
                if let Some(links) = &child.links {
                    return Some(cmd.set_text(&links.source) as u32);
                }
                let len = ctrl.get_text(&mut self.buf) as usize;
                return Some(cmd.set_text(core::str::from_utf8(self.buf.get(..len)?).ok()?) as u32);
            }
            GET_PARENT => return Some(child.parent),
            CONTROL_KIND => return Some(child.kind),
            IS_VISIBLE => return Some(child.visible as u32),
            IS_ENABLED => return Some(child.enabled as u32),
            FONT_SIZE if (1..=256).contains(&a) => {
                let font = size(a).max(1);
                child.requested_font = font as u16;
                ctrl.set_font_size(font);
                child.reflow();
                if let Some(links) = &mut child.links {
                    links.font = font;
                    links.render(ctrl, target, surface);
                }
            }
            SEND_W if child.kind == LIST_VIEW => {
                let grid = ui::DataGrid::from_id(ctrl.id());
                let index = b as usize;
                let items = &mut child.items;
                match a {
                    LVM_GETITEMCOUNT => return Some(items.len() as u32),
                    LVM_GETSELECTEDCOUNT => return Some((grid.selected_row() < items.len() as u32) as u32),
                    LVM_GETNEXTITEM => {
                        let selected = grid.selected_row();
                        let focus = child.list_focus.as_ref()?.get();
                        let next = if c & !3 != 0 { u32::MAX }
                            else if c & 2 != 0 { selected }
                            else if c & 1 != 0 { focus } else { b.wrapping_add(1) };
                        let valid = next < items.len() as u32 && (b == u32::MAX || next > b)
                            && (c & 1 == 0 || next == focus);
                        return Some(if valid { next } else { u32::MAX });
                    }
                    LVM_GETITEMSTATE if index < items.len() => {
                        let selected = grid.selected_row() == b;
                        let focus = child.list_focus.as_ref()?.get() == b;
                        return Some((u32::from(focus) | (u32::from(selected) << 1)) & c);
                    }
                    LVM_SETITEMSTATE if d & !3 == 0 => {
                        let focus = child.list_focus.as_ref()?;
                        if index >= items.len() && (b != u32::MAX || c & d != 0) { return Some(0); }
                        if d & 2 != 0 {
                            if c & 2 != 0 { grid.set_selected_row(b); }
                            else if b == u32::MAX || grid.selected_row() == b { grid.set_selected_row(u32::MAX); }
                        }
                        if d & 1 != 0 {
                            if c & 1 != 0 { focus.set(b); }
                            else if b == u32::MAX || focus.get() == b { focus.set(u32::MAX); }
                        }
                        return Some(1);
                    }
                    LVM_GETITEMTEXTW => return Some(cmd.set_text(&items.get(index)?.0) as u32),
                    LVM_DELETEALLITEMS => {
                        child.list_focus.as_ref()?.set(u32::MAX);
                        grid.set_selected_row(u32::MAX);
                        items.clear();
                    }
                    LVM_DELETEITEM if index < items.len() => { items.remove(index); }
                    LVM_ENSUREVISIBLE if index < items.len() => {
                        grid.set_scroll_offset(b);
                        return Some(1);
                    }
                    LVM_INSERTITEMW | LVM_SETITEMTEXTW => {
                        let text = cmd.read_text(&mut self.buf)?;
                        if a == LVM_INSERTITEMW {
                            if items.len() >= 65536 { return Some(u32::MAX); }
                            let at = index.min(items.len());
                            items.insert(at, (String::from(text), 0, 0));
                        } else {
                            items.get_mut(index)?.0 = String::from(text);
                        }
                    }
                    _ => return None,
                }
                if child.visible {
                    Self::refresh_list(child);
                }
                return Some(if a == LVM_INSERTITEMW { b.min(child.items.len() as u32 - 1) } else { 1 });
            }
            SEND_W if child.kind == TAB_CONTROL => {
                let items = &mut child.items;
                let mut selected = ctrl.get_state();
                let index = b as usize;
                match a {
                    TCM_GETROWCOUNT => return Some(u32::from(!items.is_empty())),
                    TCM_GETITEMRECT => {
                        if index >= items.len() {
                            return Some(0);
                        }
                        // Follow the native TabBar's one-pixel gaps and
                        // 200-pixel maximum label width before DPI scaling.
                        let n = items.len() as u32;
                        let available = ctrl.get_size().0.saturating_sub(n + 1);
                        let width = (available / n).min(200);
                        let left = 1 + b * (width + 1);
                        let (x, w) = dpi::span(left as i32, width, scale);
                        cmd.set_args(&[x as u32, 0, w, dpi::scale_size(TAB_ROW_HEIGHT, scale)]);
                        return Some(1);
                    }
                    TCM_GETITEMCOUNT => return Some(items.len() as u32),
                    TCM_GETCURSEL => return Some(if items.is_empty() { u32::MAX } else { selected }),
                    TCM_SETCURSEL => {
                        if index >= items.len() {
                            return Some(u32::MAX);
                        }
                        ctrl.set_state(b);
                        return Some(selected);
                    }
                    TCM_GETITEMW => {
                        let (text, lo, hi) = items.get(index)?;
                        cmd.set_args(&[*lo, *hi]);
                        return Some(cmd.set_text(text) as u32);
                    }
                    TCM_DELETEALLITEMS => {
                        items.clear();
                        selected = 0;
                    }
                    TCM_DELETEITEM => {
                        if index >= items.len() {
                            return Some(0);
                        }
                        items.remove(index);
                        if b < selected || selected as usize >= items.len() {
                            selected = selected.saturating_sub(1);
                        }
                    }
                    TCM_INSERTITEMW | TCM_SETITEMW => {
                        let text = cmd.read_text(&mut self.buf)?;
                        if text.len() > 1024 || text.contains('|') {
                            return Some(if a == TCM_INSERTITEMW { u32::MAX } else { 0 });
                        }
                        if a == TCM_INSERTITEMW {
                            if index > items.len() || items.len() >= 256 {
                                return Some(u32::MAX);
                            }
                            if !items.is_empty() && b <= selected {
                                selected += 1;
                            }
                            items.insert(index, (String::from(text), d, e));
                        } else {
                            let item = items.get_mut(index)?;
                            if c & 1 != 0 { item.0 = String::from(text); }
                            if c & 8 != 0 { item.1 = d; item.2 = e; }
                        }
                    }
                    _ => return None,
                }
                let labels = items.iter().map(|item| item.0.as_str()).collect::<Vec<_>>().join("|");
                ctrl.set_text(&labels);
                ctrl.set_state(selected);
                return Some(if a == TCM_INSERTITEMW { b } else { 1 });
            }
            SEND_W if child.kind == SYSLINK => {
                let links = child.links.as_mut()?;
                let result = links.message(cmd, ctrl, scale)?;
                if a == LM_SETITEM {
                    links.render(ctrl, target, surface);
                }
                return Some(result);
            }
            ENABLE_WINDOW => {
                let was_disabled = !child.enabled;
                child.enabled = a != 0;
                self.labels_changed = true;
                ctrl.set_enabled(child.enabled);
                surface.publish_enabled(target, child.enabled);
                return Some(was_disabled as u32);
            }
            SEND_W if child.kind == BUTTON => match a {
                0xf0 => return Some(child.checked()),
                0xf2 => {
                    let state = child.checked();
                    return Some(state | ((child.pushed as u32) << 2) | (((self.focus == target) as u32) << 3));
                }
                0xf3 if matches!(child.button_type, 0 | 1) => {
                    child.pushed = b != 0;
                    ctrl.set_color(button_color(child.button_type, child.pushed));
                    return Some(0);
                }
                0xf1 if child.transparent() && b < 2 + matches!(child.button_type, 5 | 6) as u32 => {
                    child.mark.set(b);
                    ctrl.set_state((b != 0) as u32);
                    return Some(0);
                }
                _ => return None,
            },
            SEND_W if child.kind == PROGRESS => {
                let (low, high, pos, step) = &mut child.progress;
                let old = match a {
                    0x401 | 0x409 => {
                        let range = (*low as u16 as u32) | ((*high as u32) << 16);
                        let (lo, hi) = if a == 0x401 {
                            (c as i16 as i32, (c >> 16) as i16 as i32)
                        } else {
                            (b as i32, c as i32)
                        };
                        if hi <= lo { return None; }
                        *low = lo;
                        *high = hi;
                        range
                    }
                    0x402 => core::mem::replace(pos, b as i32) as u32,
                    0x404 => return Some(core::mem::replace(step, b as i32) as u32),
                    0x405 => {
                        let old = *pos;
                        let next = i64::from(old) + i64::from(*step);
                        *pos = if next > i64::from(*high) {
                            *low
                        } else if next < i64::from(*low) {
                            *high
                        } else {
                            next as i32
                        };
                        old as u32
                    }
                    0x403 => {
                        let old = *pos;
                        *pos = old.saturating_add(b as i32);
                        old as u32
                    }
                    _ => return None,
                };
                *pos = (*pos).clamp(*low, *high);
                let ratio = (*pos as i64 - *low as i64) * 100 / (*high as i64 - *low as i64);
                ctrl.set_state(ratio as u32);
                surface.publish_progress_pos(target, *pos);
                return Some(old);
            }
            REBAR_CONFIG if child.kind == REBAR => self.layout_bands(idx, surface),
            COMBO_INSERT => {
                let combo = child.combo.as_mut()?;
                return Some(combo.insert(a, cmd.read_text(&mut self.buf)?, [b, c]));
            }
            COMBO_PARAM => cmd.set_args(&child.combo.as_ref()?.data(a)?),
            SEND_W if child.combo.is_some() => {
                return match a {
                    0x406 | 0x407 => Some(child.hwnd),
                    _ => child.combo.as_mut()?.message(cmd, &mut self.buf),
                };
            }
            GET_RECT | GET_WINDOW_RECT => {
                let (x, y) = if op == GET_RECT {
                    (0, 0)
                } else {
                    ctrl.get_abs_position()
                };
                let (w, h) = ctrl.get_size();
                let h = if child.kind == TAB_CONTROL { child.tab_height } else { h };
                let (x, w) = dpi::span(x, w, scale);
                let (y, h) = dpi::span(y, h, scale);
                cmd.set_args(&[x as u32, y as u32, w, h]);
            }
            SET_FOCUS => {
                ctrl.focus();
                return Some(core::mem::replace(&mut self.focus, target));
            }
            SET_POS => {
                self.labels_changed = true;
                if e & 2 == 0 {
                    ctrl.set_position(pos(a), pos(b));
                }
                if e & 0xc0 != 0 {
                    child.visible = e & 0x40 != 0;
                    ctrl.set_visible(child.visible);
                    if let Some(page) = &child.page { page.set_visible(child.visible); }
                    surface.publish_visibility(target, Some(child.visible));
                }
                if e & 1 == 0 {
                    if child.kind == TAB_CONTROL {
                        child.tab_height = size(d);
                        ctrl.set_size(size(c), child.tab_height.min(TAB_ROW_HEIGHT));
                    } else if child.kind == COMBO {
                        // The height of a combo box includes its open list.
                        ctrl.set_size(size(c), COMBO_HEIGHT);
                    } else {
                        ctrl.set_size(size(c), size(d));
                        child.reflow();
                        if let Some(scene) = &child.sprites {
                            scene.update(ctrl.get_size(), scale)?;
                        }
                        if let Some(face) = &child.face {
                            face.set_size(size(c), size(d));
                        }
                    }
                    if let Some(links) = &mut child.links {
                        links.render(ctrl, target, surface);
                    }
                }
                if let Some(page) = &child.page {
                    let (x, y) = ctrl.get_position();
                    page.set_position(x, y);
                    page.set_size(ctrl.get_size().0, child.tab_height);
                    self.publish_geometry(surface, target);
                } else if child.kind == REBAR && e & 1 == 0 && !child.bands.is_empty() {
                    self.layout_bands(idx, surface);
                } else if e & 3 != 3 {
                    self.publish_geometry(surface, target);
                }
            }
            SHOW => {
                if a != 0 && child.kind == LIST_VIEW { Self::refresh_list(child); }
                ctrl.set_visible(a != 0);
                if let Some(page) = &child.page { page.set_visible(a != 0); }
                surface.publish_visibility(target, Some(a != 0));
                return Some(core::mem::replace(&mut child.visible, a != 0) as u32);
            }
            DESTROY => {
                ctrl.remove();
                if let Some(page) = &child.page { page.remove(); }
                let base = self.control_base;
                let removed = self.subtree(target);
                let gone = |h: u32| removed.get(h.wrapping_sub(base) as usize) == Some(&true);
                for ch in &self.children {
                    if gone(ch.hwnd) { surface.publish_visibility(ch.hwnd, None); }
                }
                self.children.retain(|ch| !gone(ch.hwnd));
                self.tools.retain(|tool| {
                    if gone(tool.target) {
                        return false;
                    }
                    if gone(tool.tip) || gone(tool.owner) {
                        if let Some(ch) = self.children.iter().find(|ch| ch.hwnd == tool.target) {
                            ch.ctrl.set_tooltip("");
                        }
                        return false;
                    }
                    true
                });
                if gone(self.focus) {
                    self.focus = 0;
                }
                for ch in &mut self.children {
                    ch.bands.retain(|band| !gone(band.hwnd));
                }
                self.update_title(win, surface);
            }
            SEND_W => {
                let edit = child.edit?;
                match a {
                    0xb0 => {
                        let pos = edit.cursor();
                        let (start, end) = edit.selection().unwrap_or((pos, pos));
                        let n = edit.get_text(&mut self.buf) as usize;
                        let text = core::str::from_utf8(self.buf.get(..n)?).ok()?;
                        let start = text.get(..start as usize)?.encode_utf16().count() as u32;
                        let end = text.get(..end as usize)?.encode_utf16().count() as u32;
                        cmd.set_args(&[start, end]);
                        return Some(if start.max(end) > 65535 {
                            u32::MAX
                        } else {
                            start | (end << 16)
                        });
                    }
                    0xb1 | 0x437 => {
                        let n = edit.get_text(&mut self.buf) as usize;
                        let text = core::str::from_utf8(self.buf.get(..n)?).ok()?;
                        let end = edit_offset(text, c);
                        let (start, end) = if b == u32::MAX {
                            let pos = if a == 0x437 { n as u32 } else { edit.cursor() };
                            (pos, pos)
                        } else {
                            (edit_offset(text, b), end)
                        };
                        edit.set_selection(start, end);
                        if a == 0x437 {
                            return Some(text.get(..end as usize)?.encode_utf16().count() as u32);
                        }
                    }
                    0xc2 => {
                        // Replace atomically on the UI thread, preserving the
                        // read-only protection of failed document loads.
                        if child.incomplete { return Some(0); }
                        let replacement = String::from(cmd.read_text(&mut self.buf)?);
                        let pos = edit.cursor();
                        let (start, end) = edit.selection().unwrap_or((pos, pos));
                        let n = edit.get_text(&mut self.buf) as usize;
                        let text = core::str::from_utf8(self.buf.get(..n)?).ok()?;
                        let before = text.get(..start as usize)?;
                        let after = text.get(end as usize..)?;
                        let size = before.len() + replacement.len() + after.len();
                        if size >= TEXT_CAP { return Some(0); }
                        let mut updated = String::with_capacity(size);
                        updated.push_str(before);
                        updated.push_str(&replacement);
                        let caret = updated.len() as u32;
                        updated.push_str(after);
                        edit.set_text(&updated);
                        edit.set_cursor(caret);
                        child.modified.set(true);
                        child.reflow();
                    }
                    0xb8 => return Some(child.modified.get() as u32),
                    0xb9 => child.modified.set(b != 0),
                    0xbb | 0xc9 => {
                        let n = edit.get_text(&mut self.buf) as usize;
                        let text = core::str::from_utf8(self.buf.get(..n)?).ok()?;
                        let pos = if b == u32::MAX { edit.cursor() } else { b } as usize;
                        return Some(if a == 0xbb {
                            let mut line = 0;
                            let mut start = 0;
                            for (i, u) in text.encode_utf16().enumerate() {
                                if line == pos {
                                    break;
                                }
                                if u == 10 {
                                    line += 1;
                                    start = i + 1;
                                }
                            }
                            if line == pos {
                                start as u32
                            } else {
                                u32::MAX
                            }
                        } else {
                            text.encode_utf16().take(pos).filter(|u| *u == 10).count() as u32
                        });
                    }
                    0xcc => { // EM_SETPASSWORDCHAR
                        let state = edit.get_state();
                        if state & ui::TEXT_SINGLE != 0 {
                            edit.set_state(if b != 0 { state | ui::TEXT_PASSWORD } else { state & !ui::TEXT_PASSWORD });
                        }
                    }
                    0xc5 => edit.set_max_length(if b == 0 {
                        TEXT_CAP as u32 - 1
                    } else {
                        b.min(TEXT_CAP as u32 - 1)
                    }),
                    _ => return None,
                }
                return Some(0);
            }
            _ => return None,
        }
        Some(1)
    }
}

/// State of the text area for an edit control without ES_MULTILINE.
fn single_line(style: u32) -> u32 {
    let wanted = [
        (3, 1, ui::TEXT_CENTER),
        (3, 2, ui::TEXT_RIGHT),
        (0x08, 0x08, ui::TEXT_UPPER),
        (0x10, 0x10, ui::TEXT_LOWER),
        (0x20, 0x20, ui::TEXT_PASSWORD),
        (0x2000, 0x2000, ui::TEXT_DIGITS),
    ];
    wanted.iter().filter(|(mask, value, _)| style & mask == *value)
        .fold(ui::TEXT_SINGLE, |state, (_, _, bit)| state | bit)
}

// WinRT callers can pass an XML stream over the original UTF-16 string.
// Respect the byte order mark, or infer the order from the opening tag.
fn svg_text(data: &[u8]) -> Option<alloc::borrow::Cow<'_, str>> {
    use alloc::borrow::Cow;
    let (big_endian, bytes) = match data {
        [0xfe, 0xff, rest @ ..] => (true, rest),
        [0xff, 0xfe, rest @ ..] => (false, rest),
        [0, b'<', ..] => (true, data),
        [b'<', 0, ..] => (false, data),
        _ => return core::str::from_utf8(data).ok().map(Cow::Borrowed),
    };
    if bytes.len() % 2 != 0 {
        return None;
    }
    let units = bytes.chunks_exact(2).map(|p| {
        if big_endian {
            u16::from_be_bytes([p[0], p[1]])
        } else {
            u16::from_le_bytes([p[0], p[1]])
        }
    });
    let text = core::char::decode_utf16(units).collect::<Result<String, _>>().ok()?;
    Some(Cow::Owned(text))
}
