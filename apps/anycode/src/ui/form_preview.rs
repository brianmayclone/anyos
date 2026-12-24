//! A form made of real controls: inside the designer, and in a window of its
//! own to try it out.

use alloc::string::String;
use alloc::vec::Vec;
use libanyui_client as ui;
use ui::Widget;

use crate::logic::designer::{
    is_paged_kind, normalized_layout_value, paged_content_height, paged_content_offset_y, parse_box_edges,
    parse_boolish, parse_u32, DesignerControl, DesignerDocument,
};

/// The controls of a form inside `root`, in the order of the document.
pub struct FormPreview {
    pub root: ui::View,
    pub controls: Vec<(String, ui::Control)>,
    pages: Vec<(String, Vec<ui::View>)>,
    bars: Vec<(String, Bar)>,
    shape: String,
    zoom: u32,
    live: bool,
}

enum Bar {
    Tabs(ui::TabBar),
    Segments(ui::SegmentedControl),
}

impl FormPreview {
    /// `live` is for trying the form out: hidden controls are hidden, and the
    /// controls follow the window.
    pub fn new(root: ui::View, live: bool) -> Self {
        Self { root, controls: Vec::new(), pages: Vec::new(), bars: Vec::new(), shape: String::new(), zoom: 100, live }
    }

    pub fn show(&mut self, doc: &DesignerDocument, zoom: u32) {
        self.root.set_size(scaled(doc.width, zoom), scaled(doc.height, zoom));
        self.root.set_color(color(&doc.background).unwrap_or(ui::theme::colors().window_bg));
        let shape = shape_of(doc);
        if shape != self.shape || zoom != self.zoom {
            self.shape = shape;
            self.zoom = zoom;
            self.rebuild(doc);
        }
        self.place(doc);
        if self.live {
            for control in &doc.controls {
                if let Some(made) = self.control(&control.name) {
                    made.set_anchor(control.sides());
                }
                for page in self.pages_of(&control.name) {
                    page.set_anchor(control.sides());
                }
            }
        }
    }

    pub fn control(&self, name: &str) -> Option<ui::Control> {
        self.controls.iter().find(|(n, _)| n == name).map(|(_, control)| *control)
    }

    fn pages_of(&self, name: &str) -> &[ui::View] {
        self.pages.iter().find(|(n, _)| n == name).map_or(&[], |(_, pages)| pages)
    }

    /// Dragging only moves the controls there are.
    fn place(&self, doc: &DesignerDocument) {
        let zoom = self.zoom;
        for control in &doc.controls {
            let Some(made) = self.control(&control.name) else { continue };
            made.set_position(scale(control.x, zoom), scale(control.y, zoom));
            made.set_size(scaled(control.width, zoom), scaled(control.height, zoom));
            for page in self.pages_of(&control.name) {
                page.set_position(scale(control.x, zoom), scale(control.y + paged_content_offset_y(control), zoom));
                page.set_size(scaled(control.width, zoom), scaled(paged_content_height(control), zoom));
            }
        }
    }

    fn rebuild(&mut self, doc: &DesignerDocument) {
        // Inner ones first: removing a container takes its content along.
        for (_, control) in self.controls.drain(..).rev() {
            control.remove();
        }
        self.bars.clear();
        for (_, pages) in self.pages.drain(..) {
            pages.iter().for_each(|page| page.remove());
        }
        for control in &doc.controls {
            let made = match crate::logic::designer::windows_forms::shown_text(doc, control) {
                Some(text) => self.make(&DesignerControl { text, ..control.clone() }),
                None => self.make(control),
            };
            decorate(&made, control, self.zoom, self.live);
            let class = control.set_value("Class");
            if !class.is_empty() && doc.children(Some(&control.name)).is_empty() {
                // Cannot be shown here, so it says what it is.
                let label = ui::Label::new(&class);
                label.set_dock(ui::DOCK_FILL);
                label.set_text_align(ui::TEXT_ALIGN_CENTER);
                label.set_text_color(ui::theme::colors().text_secondary);
                made.add_child(label.id());
                made.set_color(ui::theme::colors().control_bg);
            }
            self.controls.push((control.name.clone(), made));
            if is_paged_kind(&control.kind) && !doc.children(Some(&control.name)).is_empty() {
                let count = control.property_value("Items").split('|').count().max(1);
                let pages: Vec<ui::View> = (0..count).map(|_| ui::View::new()).collect();
                self.pages.push((control.name.clone(), pages));
            }
        }
        // Sizes first: a held side keeps the distance it has when it is added.
        self.place(doc);
        for control in &doc.controls {
            let Some(made) = self.control(&control.name) else { continue };
            let container = doc.container_of(control);
            self.holder(control, container).add_child(made.id());
            for page in self.pages_of(&control.name) {
                self.holder(control, container).add_child(page.id());
            }
        }
        for control in doc.controls.iter().filter(|c| is_paged_kind(&c.kind)) {
            let pages = self.pages_of(&control.name);
            let refs: Vec<&ui::View> = pages.iter().collect();
            if self.live && !refs.is_empty() {
                match self.bars.iter().find(|(name, _)| *name == control.name) {
                    Some((_, Bar::Tabs(bar))) => bar.connect_panels(&refs),
                    Some((_, Bar::Segments(bar))) => bar.connect_panels(&refs),
                    None => {}
                }
            }
            let active = parse_u32(&control.property_value("ActivePage")).unwrap_or(0);
            pages.iter().enumerate().for_each(|(i, page)| page.set_visible(i as u32 == active));
        }
    }

    fn make(&mut self, control: &DesignerControl) -> ui::Control {
        let items = control.property_value("Items");
        let (id, bar) = match control.kind.as_str() {
            "TabBar" => {
                let bar = ui::TabBar::new(&items);
                (bar.id(), Bar::Tabs(bar))
            }
            "SegmentedControl" => {
                let bar = ui::SegmentedControl::new(&items);
                (bar.id(), Bar::Segments(bar))
            }
            _ => return make(control),
        };
        self.bars.push((control.name.clone(), bar));
        ui::Control::from_id(id)
    }

    fn holder(&self, control: &DesignerControl, container: Option<&DesignerControl>) -> ui::Control {
        let root = ui::Control::from_id(self.root.id());
        let Some(container) = container else { return root };
        if is_paged_kind(&container.kind) {
            let pages = self.pages_of(&container.name);
            let page = pages.get(control.page_index() as usize).or(pages.last());
            return page.map_or(root, |page| ui::Control::from_id(page.id()));
        }
        self.control(&container.name).unwrap_or(root)
    }
}

/// Everything about the document but the places; if it is the same as before,
/// the controls can stay.
fn shape_of(doc: &DesignerDocument) -> String {
    let mut out = String::new();
    for control in &doc.controls {
        for part in [control.name.as_str(), control.kind.as_str(), control.text.as_str()] {
            out.push_str(part);
            out.push('\x1f');
        }
        for property in control.properties.iter().filter(|p| p.name != "PageHeight" && p.name != "Anchor") {
            out.push_str(&property.name);
            out.push('\x1f');
            out.push_str(&property.value);
            out.push('\x1f');
        }
        out.push('\x1e');
    }
    out
}

/// The same form in a window that can be resized and used.
pub fn try_out(doc: &DesignerDocument) {
    let window = ui::Window::new(&doc.title, -1, -1, doc.width, doc.height);
    let root = ui::View::new();
    let mut preview = FormPreview::new(root, true);
    preview.show(doc, 100);
    root.set_dock(ui::DOCK_FILL);
    window.add(&root);
    window.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            window.destroy();
        }
    });
    window.on_close(move |_| window.destroy());
}

pub fn scale(value: i32, zoom: u32) -> i32 {
    (value as i64 * zoom as i64).div_euclid(100) as i32
}

pub fn scaled(value: u32, zoom: u32) -> u32 {
    (value as u64 * zoom as u64 / 100).max(1) as u32
}

fn color(value: &str) -> Option<u32> {
    u32::from_str_radix(value.trim().strip_prefix('#')?, 16).ok()
}

fn make(control: &DesignerControl) -> ui::Control {
    let text = control.text.as_str();
    let items = control.property_value("Items");
    let placeholder = control.property_value("Placeholder");
    let (w, h) = (control.width, control.height);
    let state = parse_u32(&control.property_value("Value")).unwrap_or(0);
    let id = match control.kind.as_str() {
        "Alert" => ui::Alert::new(text).id(),
        "AutoCompleteTextField" => {
            let c = ui::AutoCompleteTextField::new();
            c.set_text(text);
            c.set_placeholder(&placeholder);
            c.id()
        }
        "Badge" => ui::Badge::new(text).id(),
        "Button" => ui::Button::new(text).id(),
        "Canvas" => ui::Canvas::new(w, h).id(),
        "Card" => ui::Card::new().id(),
        "CheckBox" => ui::Checkbox::new(text).id(),
        "ColorWell" => ui::ColorWell::new().id(),
        "ComboBox" => {
            let c = ui::ComboBox::new();
            c.set_items(&items);
            c.set_placeholder(&placeholder);
            c.id()
        }
        "DataGrid" => {
            let c = ui::DataGrid::new(w, h);
            let columns = control.property_value("Columns");
            let titles = columns.split('|').map(str::trim).filter(|title| !title.is_empty());
            let columns: Vec<ui::ColumnDef> = titles.map(ui::ColumnDef::new).collect();
            c.set_columns(&columns);
            c.id()
        }
        "DatePicker" => ui::DatePicker::new().id(),
        "DateTimePicker" => ui::DateTimePicker::new().id(),
        "Divider" => ui::Divider::new().id(),
        "DropDown" => ui::DropDown::new(&items).id(),
        "Expander" => ui::Expander::new(text).id(),
        "FlowPanel" => ui::FlowPanel::new().id(),
        "GroupBox" => ui::GroupBox::new(text).id(),
        "IconButton" => ui::IconButton::new(text).id(),
        "ImageButton" => ui::ImageButton::new(w, h).id(),
        "ImageView" => ui::ImageView::new(w, h).id(),
        "Label" => ui::Label::new(text).id(),
        "LinkLabel" => ui::LinkLabel::new(text).id(),
        "ListBox" => ui::ListBox::new(&items).id(),
        "NavigationBar" => ui::NavigationBar::new(text).id(),
        "PlainButton" => ui::PlainButton::new(text).id(),
        "ProgressBar" => ui::ProgressBar::new(state).id(),
        "RadioButton" => ui::RadioButton::new(text).id(),
        "RadioGroup" => {
            let c = ui::RadioGroup::new();
            c.set_text(&items);
            c.id()
        }
        "ScrollView" => ui::ScrollView::new().id(),
        "SearchField" => {
            let c = ui::SearchField::new();
            c.set_text(text);
            c.set_textfield_placeholder(&placeholder);
            c.id()
        }
        "Slider" => ui::Slider::new(state).id(),
        "Spinner" => ui::Spinner::new().id(),
        "SplitView" => ui::SplitView::new().id(),
        "StackPanel" => ui::StackPanel::new(ui::ORIENTATION_VERTICAL).id(),
        "StatusIndicator" => ui::StatusIndicator::new(text).id(),
        "Stepper" => ui::Stepper::new().id(),
        "TableLayout" => ui::TableLayout::new(2).id(),
        "TableView" => ui::TableView::new().id(),
        "Tag" => ui::Tag::new(text).id(),
        "TextArea" => {
            let c = ui::TextArea::new();
            c.set_text(text);
            c.id()
        }
        "TextEditor" => {
            let c = ui::TextEditor::new(w, h);
            c.set_text(text);
            c.id()
        }
        "TextField" => {
            let c = ui::TextField::new();
            c.set_text(text);
            c.set_placeholder(&placeholder);
            c.id()
        }
        "TimePicker" => ui::TimePicker::new().id(),
        "Toggle" => ui::Toggle::new(false).id(),
        "Toolbar" => ui::Toolbar::new().id(),
        "Tooltip" => ui::Tooltip::new(text).id(),
        "TreeView" => ui::TreeView::new(w, h).id(),
        _ => ui::View::new().id(),
    };
    ui::Control::from_id(id)
}

/// The properties the made code sets as well.
fn decorate(made: &ui::Control, control: &DesignerControl, zoom: u32, live: bool) {
    let mut font_size = None;
    for property in &control.properties {
        let value = property.value.as_str();
        let number = parse_u32(value).unwrap_or(0);
        let on = parse_boolish(value).unwrap_or(false);
        let edges = || {
            let (l, t, r, b) = parse_box_edges(value);
            (scale(l, zoom), scale(t, zoom), scale(r, zoom), scale(b, zoom))
        };
        match property.name.as_str() {
            "Dock" => made.set_dock(match normalized_layout_value(value) {
                "top" => ui::DOCK_TOP,
                "bottom" => ui::DOCK_BOTTOM,
                "left" => ui::DOCK_LEFT,
                "right" => ui::DOCK_RIGHT,
                "fill" => ui::DOCK_FILL,
                _ => ui::DOCK_NONE,
            }),
            "Margin" => {
                let (l, t, r, b) = edges();
                made.set_margin(l, t, r, b);
            }
            "Padding" => {
                let (l, t, r, b) = edges();
                made.set_padding(l, t, r, b);
            }
            "Orientation" => made.set_orientation(if normalized_layout_value(value) == "horizontal" {
                ui::ORIENTATION_HORIZONTAL
            } else {
                ui::ORIENTATION_VERTICAL
            }),
            "SelectedIndex" | "ActivePage" | "Value" => made.set_state(number),
            "Checked" => made.set_state(on as u32),
            "TextAlign" => made.set_state(match value {
                "Center" => ui::TEXT_ALIGN_CENTER,
                "Right" => ui::TEXT_ALIGN_RIGHT,
                _ => ui::TEXT_ALIGN_LEFT,
            }),
            "FontWeight" => made.set_font(value.eq_ignore_ascii_case("Bold") as u32),
            "FontSize" => font_size = Some(number),
            "TextColor" => {
                if let Some(color) = color(value) {
                    made.set_text_color(color);
                }
            }
            "BackgroundColor" => {
                if let Some(color) = color(value) {
                    made.set_color(color);
                }
            }
            "Enabled" => made.set_enabled(on),
            // Something hidden still has to be found in the designer.
            "Visible" if live => made.set_visible(on),
            "Tooltip" if live => made.set_tooltip(value),
            "ReadOnly" if control.kind.as_str() == "TextArea" => made.set_textarea_read_only(on),
            "ReadOnly" => made.set_textfield_read_only(on),
            "Password" => made.set_textfield_password_mode(on),
            _ => {}
        }
    }
    if zoom != 100 || font_size.is_some() {
        made.set_font_size(scaled(font_size.unwrap_or(14), zoom).max(5));
    }
}
