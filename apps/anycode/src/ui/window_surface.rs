//! Where a GTK window is drawn and worked on. Unlike on a form the widgets
//! have no places of their own: boxes and grids arrange them.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use core::cell::Cell;
use libanyui_client as ui;

use crate::logic::designer_arrange::Rect;
use crate::logic::form_editor::Event;
use crate::logic::gtk::catalog::{CLASSES, GROUPS};
use crate::logic::gtk::document::{holds_widgets, Document, Path};
use crate::logic::gtk::{catalog, edit, layout};
use crate::logic::window_editor as editor;
use crate::ui::design_sheet::{self, Send, BAR_H, BORDER, FORM_X, FORM_Y, HANDLE, TITLE_H};
use crate::ui::designer_toolbox::{Item, Toolbox};
use crate::ui::form_preview::{scale, scaled};
use crate::ui::window_preview::WindowPreview;

/// How far beside a handle it can still be caught.
const REACH: i32 = 6;

pub enum Hit {
    Nothing,
    /// Right, lower edge of the window.
    Edge(bool, bool),
    Widget(Path),
}

pub struct WindowSurface {
    pub panel: ui::View,
    toolbox: Toolbox,
    scroll: ui::ScrollView,
    content: ui::View,
    sheet: ui::Canvas,
    frame: ui::View,
    title: ui::Label,
    zoom: Rc<Cell<u32>>,
    zoom_label: ui::Label,
    preview: WindowPreview,
    file_path: String,
    doc: Document,
    /// The first number is the shown window's.
    selected: Path,
    places: Vec<(Path, Rect)>,
    mark: Option<Rect>,
}

impl WindowSurface {
    pub fn new(file_path: &str, doc: Document) -> Self {
        let tc = ui::theme::colors();
        let area = |color: u32| {
            let view = ui::View::new();
            view.set_dock(ui::DOCK_FILL);
            view.set_color(color);
            view
        };
        let panel = area(tc.window_bg);
        let path = String::from(file_path);
        let send: Send = Rc::new(move |event| editor::queue(&path, event));
        let items: Vec<Item> =
            CLASSES.iter().filter(|c| !c.group.is_empty()).map(|c| (c.name, c.title, c.icon, c.group)).collect();
        let toolbox = Toolbox::new(&GROUPS, &items, &send);
        panel.add(&toolbox.panel);
        let work = area(tc.window_bg);
        panel.add(&work);

        let bar = ui::View::new();
        bar.set_dock(ui::DOCK_TOP);
        bar.set_size(800, BAR_H);
        bar.set_color(tc.window_bg);
        work.add(&bar);
        let source = design_sheet::tool("code", "Show as text", 8);
        let path = String::from(file_path);
        source.on_click(move |_| crate::logic::design::show_text_soon(&path));
        bar.add(&source);
        let path = String::from(file_path);
        let zoom_label =
            design_sheet::view_tools(&bar, "Open the window with GTK", &send, move || editor::try_out(&path));

        let scroll = ui::ScrollView::new();
        scroll.set_dock(ui::DOCK_FILL);
        scroll.set_color(tc.sidebar_bg);
        work.add(&scroll);
        let content = ui::View::new();
        content.set_color(tc.sidebar_bg);
        scroll.add(&content);
        let (frame, title) = design_sheet::window_frame(&content, "");
        let root = ui::View::new();
        root.set_color(tc.window_bg);
        // The controls look alive but take neither keys nor the Tab focus.
        root.set_enabled(false);
        frame.add(&root);

        let sheet = ui::Canvas::new(100, 100);
        sheet.set_interactive(true);
        sheet.set_drop_target(true);
        content.add(&sheet);
        let menu = ui::ContextMenu::new(t("Cut|Copy|Paste|Duplicate|-|Delete"));
        sheet.set_context_menu(&menu);
        content.add(&menu);
        menu.on_item_click(|e| match e.index {
            0 => editor::cut(),
            1 => {
                editor::copy();
            }
            2 => editor::paste(),
            3 => editor::duplicate(),
            5 => editor::delete_selected(),
            _ => {}
        });
        let zoom = Rc::new(Cell::new(100));
        design_sheet::wire_mouse(sheet, scroll, &zoom, &toolbox, &send);

        let selected = edit::first_window(&doc);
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
            preview: WindowPreview::new(root),
            file_path: String::from(file_path),
            doc,
            selected,
            places: Vec::new(),
            mark: None,
        };
        this.render();
        this
    }

    pub fn file_path(&self) -> &str {
        &self.file_path
    }

    pub fn document(&self) -> &Document {
        &self.doc
    }

    pub fn selected(&self) -> &Path {
        &self.selected
    }

    pub fn places(&self) -> &[(Path, Rect)] {
        &self.places
    }

    /// The sheet has the keys.
    pub fn has_focus(&self) -> bool {
        self.sheet.has_focus()
    }

    pub fn focus(&self) {
        self.sheet.focus();
    }

    pub fn clear_tool(&self) {
        self.toolbox.choose_pointer();
    }

    pub fn show(&mut self, doc: Document, selected: Path) {
        self.mark = None;
        let same = doc == self.doc && selected.first() == self.selected.first();
        self.selected = selected;
        if same {
            return self.draw_sheet();
        }
        self.doc = doc;
        self.render();
    }

    /// While dragging: where the widget would go.
    pub fn show_mark(&mut self, mark: Option<Rect>) {
        if self.mark != mark {
            self.mark = mark;
            self.draw_sheet();
        }
    }

    pub fn zoom_by(&mut self, delta: i32) {
        let next = if delta == 0 { 100 } else { (self.zoom.get() as i32 + delta).clamp(50, 200) };
        self.zoom.set(next as u32);
        self.zoom_label.set_text(&alloc::format!("{}%", next));
        self.render();
    }

    fn render(&mut self) {
        let top = &self.selected[..1];
        self.places = layout::place(&self.doc, top);
        let zoom = self.zoom.get();
        let (w, h) = self.size();
        let size = (scaled((w + FORM_X + BORDER) as u32, zoom), scaled((h + FORM_Y + BORDER) as u32, zoom));
        self.content.set_size(size.0, size.1);
        self.sheet.set_size(size.0, size.1);
        let title_h = scale(TITLE_H, zoom);
        let (w, h) = (scaled(w as u32, zoom), scaled(h as u32, zoom));
        self.frame.set_position(scale(FORM_X, zoom) - 1, scale(FORM_Y, zoom) - title_h);
        self.frame.set_size(w + 2, h + title_h as u32 + 1);
        let title = self.doc.property(top, "title").or_else(|| self.doc.id(top));
        self.title.set_text(&title.unwrap_or_default());
        self.title.set_font_size(scaled(13, zoom));
        self.title.set_position(8, scale(7, zoom));
        self.title.set_size(w.saturating_sub(16), scaled(18, zoom));
        self.preview.root.set_position(1, title_h);
        self.preview.root.set_size(w, h);
        self.preview.show(&self.doc, &self.places, zoom);
        self.draw_sheet();
    }

    fn size(&self) -> (i32, i32) {
        self.places.first().map_or((1, 1), |(_, r)| (r.w, r.h))
    }

    fn bounds(&self, path: &[usize]) -> Option<Rect> {
        self.places.iter().find(|(p, _)| p == path).map(|(_, r)| *r)
    }

    pub fn hit(&self, x: i32, y: i32) -> Hit {
        let (w, h) = self.size();
        if self.selected.len() == 1 && layout::is_window(&self.doc.class(&self.selected)) {
            let reach = REACH * 100 / self.zoom.get() as i32;
            let right = (x - w).abs() <= reach && y >= 0 && y <= h + reach;
            let below = (y - h).abs() <= reach && x >= 0 && x <= w + reach;
            if right || below {
                return Hit::Edge(right, below);
            }
        }
        // Thin lines count a little beside them.
        let slim = |r: Rect| if r.h < 6 { Rect { y: r.y - 3, h: r.h + 6, ..r } } else { r };
        if let Some((path, _)) = self.places.iter().rev().find(|(_, r)| slim(*r).contains(x, y)) {
            return Hit::Widget(path.clone());
        }
        let title = Rect { x: 0, y: -TITLE_H, w, h: TITLE_H };
        if title.contains(x, y) { Hit::Widget(self.selected[..1].to_vec()) } else { Hit::Nothing }
    }

    fn draw_sheet(&self) {
        let tc = ui::theme::colors();
        let zoom = self.zoom.get();
        let sheet = &self.sheet;
        sheet.clear(0);
        let px = |x: i32| scale(FORM_X + x, zoom);
        let py = |y: i32| scale(FORM_Y + y, zoom);
        let outline = |r: Rect, color: u32, out: i32| {
            let (x, y) = (px(r.x) - out, py(r.y) - out);
            let (w, h) = (px(r.right()) + out - x, py(r.bottom()) + out - y);
            sheet.draw_rect(x, y, w.max(1) as u32, h.max(1) as u32, color, 1);
        };
        // What would be invisible gets a quiet dashed frame.
        for (path, r) in &self.places[1..] {
            let class = self.doc.class(path);
            let bare = holds_widgets(&class) && class != "GtkFrame" || catalog::find(&class).is_none();
            if bare && class != "GtkHeaderBar" {
                self.dashed(*r, tc.separator);
            }
        }
        let handle = |x: i32, y: i32| {
            let half = HANDLE / 2;
            sheet.fill_rect(x - half, y - half, HANDLE as u32, HANDLE as u32, tc.accent);
            sheet.fill_rect(x - half + 1, y - half + 1, HANDLE as u32 - 2, HANDLE as u32 - 2, 0xFFFF_FFFF);
        };
        if self.selected.len() > 1 {
            // The container says why the widget is where it is.
            if let Some(r) = self.bounds(&self.selected[..self.selected.len() - 1]) {
                outline(r, (tc.accent & 0x00FF_FFFF) | 0x5000_0000, 0);
            }
            if let Some(r) = self.bounds(&self.selected) {
                outline(r, tc.accent, 1);
                outline(r, tc.accent, 0);
            }
        } else if layout::is_window(&self.doc.class(&self.selected)) {
            let (w, h) = self.size();
            handle(px(w), py(h / 2));
            handle(px(w / 2), py(h));
            handle(px(w), py(h));
        }
        if let Some(mark) = self.mark {
            let (x, y) = (px(mark.x), py(mark.y));
            let (w, h) = ((px(mark.right()) - x).max(2) as u32, (py(mark.bottom()) - y).max(2) as u32);
            if mark.w > 2 && mark.h > 2 {
                sheet.fill_rect(x, y, w, h, (tc.accent & 0x00FF_FFFF) | 0x2000_0000);
                outline(mark, tc.accent, 0);
            } else {
                sheet.fill_rect(x, y, w, h, tc.accent);
            }
        }
    }

    fn dashed(&self, r: Rect, color: u32) {
        let zoom = self.zoom.get();
        let (x0, y0) = (scale(FORM_X + r.x, zoom), scale(FORM_Y + r.y, zoom));
        let (x1, y1) = (scale(FORM_X + r.right(), zoom) - 1, scale(FORM_Y + r.bottom(), zoom) - 1);
        for x in (x0..x1).step_by(8) {
            [y0, y1].iter().for_each(|y| self.sheet.draw_line(x, *y, (x + 3).min(x1), *y, color));
        }
        for y in (y0..y1).step_by(8) {
            [x0, x1].iter().for_each(|x| self.sheet.draw_line(*x, y, *x, (y + 3).min(y1), color));
        }
    }

    /// Bring a widget into view that was chosen in the list of elements.
    pub fn reveal(&self, path: &[usize]) {
        let Some(r) = self.bounds(path) else { return };
        let zoom = self.zoom.get();
        let (x, y) = (scale(FORM_X + r.x, zoom), scale(FORM_Y + r.y, zoom));
        let ((sx, sy), (w, h)) = (self.scroll.scroll_offsets(), self.scroll.get_size());
        let shown = x >= sx && y >= sy && x < sx + w as i32 - 20 && y < sy + h as i32 - 20;
        if !shown {
            self.scroll.set_scroll_offsets((x - 40).max(0), (y - 40).max(0));
        }
    }
}
