//! Where a form is drawn and worked on: the toolbox, the form itself made of
//! real controls, and a transparent sheet above it that takes the mouse and
//! shows selection, handles and guides.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use libanyui_client as ui;
use anyos_std::i18n::t;
use ui::{IconType, Widget};

use crate::logic::designer::{self, is_paged_kind, paged_content_height, paged_content_offset_y, DesignerDocument};
use crate::logic::designer_arrange::{Align, Edges, Guide, Rect, BOTTOM, LEFT, RIGHT, TOP};
use crate::logic::form_editor::{self as editor, Event};
use crate::ui::designer_toolbox::Toolbox;
use crate::ui::form_preview::{scale, scaled, FormPreview};

/// The form's inside on the sheet, before zooming.
const FORM_X: i32 = 40;
const FORM_Y: i32 = 68;
const TITLE_H: i32 = 30;
const BORDER: i32 = 40;
const BAR_H: u32 = 38;
const HANDLE: i32 = 7;
/// How far beside a handle it can still be caught.
const REACH: i32 = 6;

/// What the mouse got hold of.
#[derive(Clone, PartialEq, Debug)]
pub enum Hit {
    Nothing,
    Form,
    FormEdge(Edges),
    Control(String),
    ControlEdge(String, Edges),
}

pub struct DesignerSurface {
    pub panel: ui::View,
    toolbox: Toolbox,
    scroll: ui::ScrollView,
    content: ui::View,
    sheet: ui::Canvas,
    frame: ui::View,
    title: ui::Label,
    zoom: Rc<Cell<u32>>,
    zoom_label: ui::Label,
    line_up: Vec<(Align, ui::PlainButton)>,
    preview: RefCell<FormPreview>,
    /// Places a container gave its content, as anyUI laid it out.
    measured: RefCell<Vec<(String, Rect)>>,
    file_path: String,
    doc: DesignerDocument,
    selected: Vec<String>,
    guides: Vec<Guide>,
    band: Option<Rect>,
}

impl DesignerSurface {
    pub fn new(file_path: &str, doc: DesignerDocument) -> Self {
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_FILL);
        panel.set_color(tc.window_bg);

        let toolbox = Toolbox::new(file_path);
        panel.add(&toolbox.panel);

        let work = ui::View::new();
        work.set_dock(ui::DOCK_FILL);
        work.set_color(tc.window_bg);
        panel.add(&work);

        let bar = ui::View::new();
        bar.set_dock(ui::DOCK_TOP);
        bar.set_size(800, BAR_H);
        bar.set_color(tc.window_bg);
        work.add(&bar);
        let button = |icon: &str, hint: &str, left: i32| {
            let button = ui::PlainButton::new("");
            button.set_dock(ui::DOCK_LEFT);
            button.set_size(30, 30);
            button.set_margin(left, 4, 0, 4);
            button.set_system_icon(icon, IconType::Outline, tc.text, 18);
            button.set_tooltip(t(hint));
            button
        };
        let tools = [
            (Align::Left, "layout-align-left", "Align left edges"),
            (Align::Center, "layout-align-center", "Align centres"),
            (Align::Right, "layout-align-right", "Align right edges"),
            (Align::Top, "layout-align-top", "Align top edges"),
            (Align::Middle, "layout-align-middle", "Align middles"),
            (Align::Bottom, "layout-align-bottom", "Align bottom edges"),
            (Align::SameWidth, "arrow-autofit-width", "Same width"),
            (Align::SameHeight, "arrow-autofit-height", "Same height"),
            (Align::SpreadAcross, "layout-distribute-vertical", "Equal gaps side by side"),
            (Align::SpreadDown, "layout-distribute-horizontal", "Equal gaps one below the other"),
        ];
        // Where it is narrow, the right part covers the end of the left one.
        let arrange = ui::View::new();
        arrange.set_dock(ui::DOCK_LEFT);
        arrange.set_size(340, BAR_H);
        arrange.set_color(tc.window_bg);
        bar.add(&arrange);
        let view_tools = ui::View::new();
        view_tools.set_dock(ui::DOCK_RIGHT);
        view_tools.set_size(158, BAR_H);
        view_tools.set_color(tc.window_bg);
        bar.add(&view_tools);
        let mut line_up = Vec::new();
        for (how, icon, hint) in tools {
            // A little room before each group.
            let first = matches!(how, Align::Left | Align::Top | Align::SameWidth | Align::SpreadAcross);
            let tool = button(icon, hint, if first { 8 } else { 0 });
            tool.on_click(move |_| editor::align_selected(how));
            arrange.add(&tool);
            line_up.push((how, tool));
        }
        let zoom = Rc::new(Cell::new(100));
        let zoom_label = ui::Label::new("100%");
        let zoomer = |icon: &str, hint: &str, delta: i32| {
            let tool = button(icon, hint, 0);
            tool.set_dock(ui::DOCK_RIGHT);
            let path = String::from(file_path);
            tool.on_click(move |_| editor::queue(&path, Event::Zoom(delta)));
            tool
        };
        let try_out = button("player-play", "Try the form", 0);
        try_out.set_dock(ui::DOCK_RIGHT);
        try_out.set_margin(8, 4, 8, 4);
        let path = String::from(file_path);
        try_out.on_click(move |_| {
            if let Some(doc) = designer::load_designer(&path) {
                crate::ui::form_preview::try_out(&doc);
            }
        });
        view_tools.add(&try_out);
        view_tools.add(&zoomer("plus", "Zoom in", 10));
        zoom_label.set_dock(ui::DOCK_RIGHT);
        zoom_label.set_size(44, 30);
        zoom_label.set_margin(0, 4, 0, 0);
        zoom_label.set_text_align(ui::TEXT_ALIGN_CENTER);
        zoom_label.set_font_size(12);
        zoom_label.set_text_color(tc.text_secondary);
        zoom_label.set_tooltip(t("Reset zoom"));
        let path = String::from(file_path);
        zoom_label.on_click(move |_| editor::queue(&path, Event::Zoom(0)));
        view_tools.add(&zoom_label);
        view_tools.add(&zoomer("minus", "Zoom out", -10));

        let scroll = ui::ScrollView::new();
        scroll.set_dock(ui::DOCK_FILL);
        scroll.set_color(tc.sidebar_bg);
        work.add(&scroll);
        let content = ui::View::new();
        content.set_color(tc.sidebar_bg);
        scroll.add(&content);

        // The window the form will be shown in.
        let frame = ui::View::new();
        frame.set_color(tc.toolbar_bg);
        frame.set_style(ui::STYLE_BORDER, tc.input_border);
        frame.set_style(ui::STYLE_RADIUS, 10);
        content.add(&frame);
        let title = ui::Label::new(&doc.title);
        title.set_text_align(ui::TEXT_ALIGN_CENTER);
        title.set_text_color(tc.text_secondary);
        frame.add(&title);
        let root = ui::View::new();
        // The controls look alive but take neither keys nor the Tab focus.
        root.set_enabled(false);
        frame.add(&root);

        let sheet = ui::Canvas::new(100, 100);
        sheet.set_interactive(true);
        sheet.set_drop_target(true);
        content.add(&sheet);
        let menu = ui::ContextMenu::new(t("Cut|Copy|Paste|Duplicate|-|Bring to Front|Send to Back|-|Select All|-|Delete"));
        sheet.set_context_menu(&menu);
        content.add(&menu);
        menu.on_item_click(|e| match e.index {
            0 => editor::cut(),
            1 => {
                editor::copy();
            }
            2 => editor::paste(),
            3 => editor::duplicate(),
            5 => editor::reorder_selected(true),
            6 => editor::reorder_selected(false),
            8 => editor::select_all(),
            10 => editor::delete_selected(),
            _ => {}
        });
        wire_mouse(file_path, sheet, scroll, &zoom, &toolbox);

        let mut this = Self {
            panel,
            toolbox,
            scroll,
            content,
            sheet,
            frame,
            title,
            zoom,
            zoom_label,
            line_up,
            preview: RefCell::new(FormPreview::new(root, false)),
            measured: RefCell::new(Vec::new()),
            file_path: String::from(file_path),
            doc,
            selected: Vec::new(),
            guides: Vec::new(),
            band: None,
        };
        this.render();
        this
    }

    pub fn set_visible(&self, visible: bool) {
        self.panel.set_visible(visible);
    }

    pub fn remove(&self) {
        self.panel.remove();
    }

    pub fn file_path(&self) -> &str {
        &self.file_path
    }

    pub fn document(&self) -> &DesignerDocument {
        &self.doc
    }

    /// The sheet has the keys: arrows and Delete belong to the form.
    pub fn has_focus(&self) -> bool {
        self.sheet.has_focus()
    }

    pub fn focus(&self) {
        self.sheet.focus();
    }

    pub fn show(&mut self, doc: DesignerDocument, selected: &[String]) {
        self.doc = doc;
        self.selected = selected.to_vec();
        self.guides.clear();
        self.band = None;
        self.render();
    }

    /// While dragging: the document so far with its guides, or a selection band.
    pub fn show_drag(&mut self, doc: Option<DesignerDocument>, guides: Vec<Guide>, band: Option<Rect>) {
        self.guides = guides;
        self.band = band;
        match doc {
            Some(doc) => {
                self.doc = doc;
                self.render();
            }
            None => self.draw_sheet(),
        }
    }

    pub fn zoom_by(&mut self, delta: i32) {
        let next = if delta == 0 { 100 } else { (self.zoom.get() as i32 + delta).clamp(50, 200) };
        self.zoom.set(next as u32);
        self.zoom_label.set_text(&alloc::format!("{}%", next));
        self.render();
    }

    fn render(&mut self) {
        let zoom = self.zoom.get();
        let (w, h) = (self.doc.width, self.doc.height);
        let size = (scaled(w + (FORM_X + BORDER) as u32, zoom), scaled(h + (FORM_Y + BORDER) as u32, zoom));
        self.content.set_size(size.0, size.1);
        self.sheet.set_size(size.0, size.1);
        let title_h = scale(TITLE_H, zoom);
        self.frame.set_position(scale(FORM_X, zoom) - 1, scale(FORM_Y, zoom) - title_h);
        self.frame.set_size(scaled(w, zoom) + 2, scaled(h, zoom) + title_h as u32 + 1);
        self.title.set_text(&self.doc.title);
        self.title.set_font_size(scaled(13, zoom));
        self.title.set_position(8, scale(7, zoom));
        self.title.set_size(scaled(w, zoom).saturating_sub(16), scaled(18, zoom));
        let mut preview = self.preview.borrow_mut();
        preview.root.set_position(1, title_h);
        preview.show(&self.doc, zoom);
        drop(preview);
        let free = self.selected.iter().filter(|name| self.doc.is_free(name)).count();
        for (how, button) in &self.line_up {
            let needed = if matches!(how, Align::SpreadAcross | Align::SpreadDown) { 3 } else { 2 };
            button.set_enabled(free >= needed);
        }
        self.draw_sheet();
        if self.doc.controls.iter().any(|c| self.doc.placed_by_container(&c.name)) {
            editor::measure_soon(&self.file_path);
        }
    }

    /// anyUI has placed what panels arrange themselves. Read it back.
    pub fn measure(&mut self) {
        let preview = self.preview.borrow();
        let (root_x, root_y) = preview.root.get_abs_position();
        let zoom = self.zoom.get() as i32;
        let mut measured = Vec::new();
        for (name, control) in preview.controls.iter().filter(|(name, _)| self.doc.placed_by_container(name)) {
            let ((x, y), (w, h)) = (control.get_abs_position(), control.get_size());
            let back = |v: i32| (v * 100 + zoom / 2).div_euclid(zoom);
            measured.push((name.clone(), Rect { x: back(x - root_x), y: back(y - root_y), w: back(w as i32), h: back(h as i32) }));
        }
        drop(preview);
        if *self.measured.borrow() != measured {
            *self.measured.borrow_mut() = measured;
            self.draw_sheet();
        }
    }

    /// Where a control is on the form, or nothing if its page is not shown.
    pub fn bounds(&self, name: &str) -> Option<Rect> {
        let mut inner = self.doc.control(name)?;
        for _ in 0..16 {
            let Some(outer) = self.doc.container_of(inner) else { break };
            if is_paged_kind(&outer.kind) {
                let active = outer.property_value("ActivePage").parse::<u32>().unwrap_or(0);
                if inner.page_index() != active {
                    return None;
                }
            }
            inner = outer;
        }
        if let Some((_, rect)) = self.measured.borrow().iter().find(|(n, _)| n == name) {
            if self.doc.placed_by_container(name) {
                return Some(*rect);
            }
        }
        let (x, y, w, h) = self.doc.control_absolute_bounds(name)?;
        Some(Rect { x, y, w: w as i32, h: h as i32 })
    }

    /// The area of the form that holds a container's content.
    pub fn inside(&self, container: Option<&str>) -> Rect {
        let form = Rect { x: 0, y: 0, w: self.doc.width as i32, h: self.doc.height as i32 };
        let Some((control, r)) = container.and_then(|name| self.doc.control(name).zip(self.bounds(name))) else {
            return form;
        };
        if is_paged_kind(&control.kind) {
            return Rect { y: r.y + paged_content_offset_y(control), h: paged_content_height(control) as i32, ..r };
        }
        let header = crate::logic::designer_arrange::header(control);
        Rect { y: r.y + header, h: r.h - header, ..r }
    }

    /// The innermost container at a place, except those in `without`.
    pub fn container_at(&self, x: i32, y: i32, without: &[String]) -> Option<String> {
        let free = |name: &String| !without.iter().any(|w| w == name || self.doc.is_inside(name, w));
        let holds = |c: &&designer::DesignerControl| {
            designer::holds_controls(&c.kind)
                && free(&c.name)
                && self.bounds(&c.name).is_some()
                && self.inside(Some(&c.name)).contains(x, y)
        };
        self.doc.controls.iter().filter(holds).max_by_key(|c| self.depth(&c.name)).map(|c| c.name.clone())
    }

    fn depth(&self, name: &str) -> usize {
        self.doc.controls.iter().filter(|c| self.doc.is_inside(name, &c.name)).count()
    }

    pub fn hit(&self, x: i32, y: i32) -> Hit {
        let reach = REACH * 100 / self.zoom.get() as i32;
        let near = |a: i32, b: i32| (a - b).abs() <= reach;
        // Handles of the selected control win over what lies below them.
        let edges = |r: Rect| {
            let across = x >= r.x - reach && x <= r.right() + reach;
            let along = y >= r.y - reach && y <= r.bottom() + reach;
            let (mx, my) = (near(x, r.x + r.w / 2), near(y, r.y + r.h / 2));
            let edges = Edges {
                left: along && near(x, r.x),
                right: along && near(x, r.right()) && !(near(x, r.x) && r.w < reach),
                top: across && near(y, r.y),
                bottom: across && near(y, r.bottom()) && !(near(y, r.y) && r.h < reach),
            };
            let corner = (edges.left || edges.right) && (edges.top || edges.bottom);
            let side = ((edges.left || edges.right) && my) || ((edges.top || edges.bottom) && mx);
            (corner || side).then_some(edges)
        };
        if let [name] = &self.selected[..] {
            // On a small control the handles leave the middle for moving.
            if let Some(r) = self.bounds(name) {
                let middle = Rect { x: r.x + reach / 2, y: r.y + reach / 2, w: r.w - reach, h: r.h - reach };
                let small = r.h <= reach * 3 && middle.contains(x, y);
                if let Some(edges) = edges(r).filter(|_| !small) {
                    return Hit::ControlEdge(name.clone(), edges);
                }
            }
        }
        let form = self.inside(None);
        let grip = edges(Rect { h: form.h, ..form });
        if let Some(e) = grip.filter(|e| (e.right || e.bottom) && !e.left && !e.top) {
            if self.selected.is_empty() {
                return Hit::FormEdge(e);
            }
        }
        // Lines are thin; a little beside them counts.
        let slim = |r: Rect| if r.h < 6 { Rect { y: r.y - 3, h: r.h + 6, ..r } } else { r };
        let on = |c: &&designer::DesignerControl| self.bounds(&c.name).is_some_and(|r| slim(r).contains(x, y));
        let top = self.doc.controls.iter().enumerate().filter(|(_, c)| on(c));
        if let Some((_, control)) = top.max_by_key(|(i, c)| (self.depth(&c.name), *i)) {
            return Hit::Control(control.name.clone());
        }
        let whole = Rect { y: -TITLE_H, h: form.h + TITLE_H, ..form };
        if whole.contains(x, y) { Hit::Form } else { Hit::Nothing }
    }

    /// Controls a band touches: the outermost ones, containers only as a whole.
    pub fn in_band(&self, band: Rect) -> Vec<String> {
        let children = self.doc.children(None);
        let caught = |name: &String| {
            let Some(r) = self.bounds(name) else { return false };
            let container = self.doc.control(name).is_some_and(|c| designer::is_addable_container_kind(&c.kind));
            let whole = band.contains(r.x, r.y) && band.contains(r.right() - 1, r.bottom() - 1);
            if container { whole } else { band.touches(&r) }
        };
        children.into_iter().filter(caught).collect()
    }

    fn draw_sheet(&self) {
        let tc = ui::theme::colors();
        let zoom = self.zoom.get();
        let sheet = &self.sheet;
        sheet.clear(0);
        let px = |x: i32| scale(FORM_X + x, zoom);
        let py = |y: i32| scale(FORM_Y + y, zoom);
        let soft = (tc.accent & 0x00FF_FFFF) | 0x7000_0000;
        let outline = |r: Rect, color: u32, out: i32| {
            let (x, y) = (px(r.x) - out, py(r.y) - out);
            let (w, h) = (px(r.right()) + out - x, py(r.bottom()) + out - y);
            sheet.draw_rect(x, y, w.max(1) as u32, h.max(1) as u32, color, 1);
        };
        // What would be invisible gets a quiet dashed frame.
        for control in &self.doc.controls {
            let bare = matches!(
                control.kind.as_str(),
                "Panel" | "Canvas" | "ImageView" | "ImageButton" | "ScrollView" | "StackPanel" | "FlowPanel"
                    | "TableLayout" | "SplitView"
            );
            if bare || is_paged_kind(&control.kind) {
                if self.bounds(&control.name).is_some() {
                    self.dashed(self.inside(Some(&control.name)), tc.separator);
                }
            }
        }
        let handle = |x: i32, y: i32| {
            let half = HANDLE / 2;
            sheet.fill_rect(x - half, y - half, HANDLE as u32, HANDLE as u32, tc.accent);
            sheet.fill_rect(x - half + 1, y - half + 1, HANDLE as u32 - 2, HANDLE as u32 - 2, 0xFFFF_FFFF);
        };
        for name in &self.selected {
            let Some(r) = self.bounds(name) else { continue };
            outline(r, tc.accent, 1);
            if self.selected.len() > 1 || !self.doc.is_free(name) {
                continue;
            }
            self.draw_held_sides(name, r, soft);
            let (left, right, top, bottom) = (px(r.x) - 1, px(r.right()), py(r.y) - 1, py(r.bottom()));
            let (mx, my) = ((left + right) / 2, (top + bottom) / 2);
            for (x, y) in [(left, top), (right, top), (left, bottom), (right, bottom)] {
                handle(x, y);
            }
            // Handles in the middle only where there is room for them.
            if right - left > 40 {
                handle(mx, top);
                handle(mx, bottom);
            }
            if bottom - top > 40 {
                handle(left, my);
                handle(right, my);
            }
        }
        if self.selected.is_empty() {
            let form = self.inside(None);
            handle(px(form.w), py(form.h / 2));
            handle(px(form.w / 2), py(form.h));
            handle(px(form.w), py(form.h));
        }
        for guide in &self.guides {
            if guide.upright {
                sheet.draw_line(px(guide.at), py(guide.from), px(guide.at), py(guide.to), tc.accent);
            } else {
                sheet.draw_line(px(guide.from), py(guide.at), px(guide.to), py(guide.at), tc.accent);
            }
        }
        if let Some(band) = self.band {
            let (x, y) = (px(band.x), py(band.y));
            let (w, h) = ((px(band.right()) - x).max(1) as u32, (py(band.bottom()) - y).max(1) as u32);
            sheet.fill_rect(x, y, w, h, (tc.accent & 0x00FF_FFFF) | 0x2000_0000);
            outline(band, tc.accent, 0);
        }
    }

    /// Lines to the edges the control keeps its distance to.
    fn draw_held_sides(&self, name: &str, r: Rect, color: u32) {
        let Some(control) = self.doc.control(name) else { return };
        let zoom = self.zoom.get();
        let room = self.inside(self.doc.container_of(control).map(|c| c.name.as_str()));
        let (px, py) = (|x: i32| scale(FORM_X + x, zoom), |y: i32| scale(FORM_Y + y, zoom));
        let (mx, my) = (px(r.x + r.w / 2), py(r.y + r.h / 2));
        let sides = control.sides();
        let across = |a: i32, b: i32| {
            (a..b).step_by(6).for_each(|x| self.sheet.draw_line(x, my, (x + 2).min(b), my, color));
        };
        let down = |a: i32, b: i32| {
            (a..b).step_by(6).for_each(|y| self.sheet.draw_line(mx, y, mx, (y + 2).min(b), color));
        };
        if sides & LEFT != 0 {
            across(px(room.x), px(r.x) - 4);
        }
        if sides & RIGHT != 0 {
            across(px(r.right()) + 4, px(room.right()));
        }
        if sides & TOP != 0 {
            down(py(room.y), py(r.y) - 4);
        }
        if sides & BOTTOM != 0 {
            down(py(r.bottom()) + 4, py(room.bottom()));
        }
    }

    fn dashed(&self, r: Rect, color: u32) {
        let zoom = self.zoom.get();
        let (x0, y0) = (scale(FORM_X + r.x, zoom), scale(FORM_Y + r.y, zoom));
        let (x1, y1) = (scale(FORM_X + r.right(), zoom) - 1, scale(FORM_Y + r.bottom(), zoom) - 1);
        for x in (x0..x1).step_by(8) {
            for y in [y0, y1] {
                self.sheet.draw_line(x, y, (x + 3).min(x1), y, color);
            }
        }
        for y in (y0..y1).step_by(8) {
            for x in [x0, x1] {
                self.sheet.draw_line(x, y, x, (y + 3).min(y1), color);
            }
        }
    }

    /// Bring a control into view that was chosen in the list of elements.
    pub fn reveal(&self, name: &str) {
        let Some(r) = self.bounds(name) else { return };
        let zoom = self.zoom.get();
        let (x, y) = (scale(FORM_X + r.x, zoom), scale(FORM_Y + r.y, zoom));
        let ((sx, sy), (w, h)) = (self.scroll.scroll_offsets(), self.scroll.get_size());
        let shown = x >= sx && y >= sy && x < sx + w as i32 - 20 && y < sy + h as i32 - 20;
        if !shown {
            self.scroll.set_scroll_offsets((x - 40).max(0), (y - 40).max(0));
        }
    }

    pub fn clear_tool(&self) {
        self.toolbox.choose_pointer();
    }
}

fn wire_mouse(file_path: &str, sheet: ui::Canvas, scroll: ui::ScrollView, zoom: &Rc<Cell<u32>>, toolbox: &Toolbox) {
    let to_form = {
        let zoom = zoom.clone();
        move |x: i32, y: i32| {
            let back = |v: i32| (v * 100).div_euclid(zoom.get() as i32);
            (back(x) - FORM_X, back(y) - FORM_Y)
        }
    };
    // The middle button moves the view.
    let pan = Rc::new(Cell::new(None::<(i32, i32, i32, i32)>));
    let path = String::from(file_path);
    let (place, chosen, held) = (to_form.clone(), toolbox.chosen(), pan.clone());
    sheet.on_mouse_down(move |x, y, button| {
        if button & 4 != 0 {
            let (sx, sy) = scroll.scroll_offsets();
            held.set(Some((x - sx, y - sy, sx, sy)));
            return;
        }
        sheet.focus();
        let (x, y) = place(x, y);
        let more = ui::get_modifiers() & (ui::MOD_SHIFT | ui::MOD_CTRL) != 0;
        match chosen.take().filter(|_| button & 1 != 0) {
            Some(kind) => editor::queue(&path, Event::Drop { x, y, kind }),
            None => editor::queue(&path, Event::Down { x, y, more, drag: button & 1 != 0 }),
        }
    });
    let path = String::from(file_path);
    let (place, held) = (to_form.clone(), pan.clone());
    sheet.on_mouse_move(move |x, y| {
        let (_, _, button) = sheet.get_mouse();
        if let Some((from_x, from_y, sx, sy)) = held.get() {
            if button & 4 != 0 {
                let (now_x, now_y) = scroll.scroll_offsets();
                scroll.set_scroll_offsets(sx - (x - now_x - from_x), sy - (y - now_y - from_y));
                return;
            }
            held.set(None);
        }
        let (x, y) = place(x, y);
        editor::queue(&path, Event::Move { x, y });
    });
    let path = String::from(file_path);
    let place = to_form.clone();
    sheet.on_mouse_up(move |x, y, _| {
        pan.set(None);
        let (x, y) = place(x, y);
        editor::queue(&path, Event::Up { x, y });
    });
    let path = String::from(file_path);
    let place = to_form.clone();
    sheet.on_double_click(move |_| {
        let (x, y, _) = sheet.get_mouse();
        let (x, y) = place(x, y);
        editor::queue(&path, Event::DoubleClick { x, y });
    });
    sheet.on_drag_enter(|_| {
        ui::drag_accept(ui::DND_EFFECT_COPY);
    });
    let path = String::from(file_path);
    sheet.on_drop(move |_| {
        let (x, y) = match ui::drag_pos() {
            Some((x, y)) => {
                let (left, top) = sheet.get_abs_position();
                (x - left, y - top)
            }
            None => {
                let (x, y, _) = sheet.get_mouse();
                (x, y)
            }
        };
        let (x, y) = to_form(x, y);
        if let Some(kind) = crate::ui::designer_toolbox::dragged_kind() {
            editor::queue(&path, Event::Drop { x, y, kind });
        }
    });
}

impl Widget for DesignerSurface {
    fn id(&self) -> u32 {
        self.panel.id()
    }
}
