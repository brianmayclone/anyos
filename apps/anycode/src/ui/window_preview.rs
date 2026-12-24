//! A GTK window shown with anyUI's controls, at the places GTK would use.
use alloc::string::String;
use alloc::vec::Vec;
use libanyui_client as ui;
use ui::{IconType, Widget};

use crate::logic::designer_arrange::Rect;
use crate::logic::gtk::document::{Document, Path};
use crate::ui::form_preview::{scale, scaled};

pub struct WindowPreview {
    pub root: ui::View,
    controls: Vec<ui::Control>,
}

impl WindowPreview {
    pub fn new(root: ui::View) -> Self {
        Self { root, controls: Vec::new() }
    }

    /// All controls lie side by side in `root`; `places` has outer ones first.
    pub fn show(&mut self, doc: &Document, places: &[(Path, Rect)], zoom: u32) {
        self.controls.drain(..).for_each(|control| control.remove());
        for (path, r) in places {
            let Some((id, font)) = make(doc, path, r, zoom) else { continue };
            let control = ui::Control::from_id(id);
            control.set_position(scale(r.x, zoom), scale(r.y, zoom));
            control.set_size(scaled(r.w as u32, zoom), scaled(r.h as u32, zoom));
            if font {
                control.set_font_size(scaled(14, zoom).max(5));
            }
            if doc.flag(path, "sensitive") == Some(false) {
                control.set_enabled(false);
            }
            self.root.add(&control);
            self.controls.push(control);
        }
    }
}

/// The control for a widget and whether it shows text. Boxes and the like
/// have no look of their own.
fn make(doc: &Document, path: &[usize], r: &Rect, zoom: u32) -> Option<(u32, bool)> {
    let tc = ui::theme::colors();
    let text = |name: &str| doc.property(path, name).unwrap_or_default();
    let on = |name: &str| doc.flag(path, name) == Some(true);
    let fraction = |value: &str, from: f32, to: f32| {
        let value = value.trim().parse::<f32>().unwrap_or(from);
        if to > from { ((value - from) / (to - from) * 100.0).clamp(0.0, 100.0) as u32 } else { 0 }
    };
    let class = doc.class(path);
    let id = match class.as_str() {
        "GtkLabel" => {
            let label = ui::Label::new(&text("label"));
            label.set_text_color(tc.text);
            // GTK centres text; only the ends have an alignment of their own.
            let place = text("xalign").parse::<f32>().unwrap_or(0.5);
            label.set_text_align(match place {
                p if p < 0.25 => ui::TEXT_ALIGN_LEFT,
                p if p > 0.75 => ui::TEXT_ALIGN_RIGHT,
                _ => ui::TEXT_ALIGN_CENTER,
            });
            // Labels draw at the top, GTK in the middle.
            let line = 17 * text("label").lines().count().max(1) as i32;
            label.set_padding(0, scale((r.h - line).max(0) / 2, zoom), 0, 0);
            label.id()
        }
        "GtkButton" | "GtkToggleButton" => {
            let label = if doc.children(path).is_empty() { text("label") } else { String::new() };
            if label.is_empty() && !text("icon-name").is_empty() {
                let button = ui::IconButton::new("");
                button.set_system_icon("photo", IconType::Outline, tc.text, scaled(16, zoom));
                return Some((button.id(), false));
            }
            ui::Button::new(&label).id()
        }
        "GtkCheckButton" => {
            let check = ui::Checkbox::new(&text("label"));
            ui::Control::from_id(check.id()).set_state(on("active") as u32);
            check.id()
        }
        "GtkSwitch" => ui::Toggle::new(on("active")).id(),
        "GtkEntry" => {
            let field = ui::TextField::new();
            field.set_text(&text("text"));
            field.set_placeholder(&text("placeholder-text"));
            field.id()
        }
        "GtkSearchEntry" => {
            let field = ui::SearchField::new();
            field.set_textfield_placeholder(&text("placeholder-text"));
            field.id()
        }
        "GtkSpinButton" => {
            let field = ui::TextField::new();
            let value = text("adjustment/value");
            field.set_text(if value.is_empty() { "0" } else { &value });
            field.id()
        }
        "GtkDropDown" => ui::DropDown::new(&text("items")).id(),
        "GtkTextView" => ui::TextArea::new().id(),
        "GtkImage" => {
            let icon = ui::Icon::system("photo", IconType::Outline, tc.text_secondary, scaled(r.w.min(r.h) as u32, zoom))?;
            let image = ui::ImageView::new(icon.width, icon.height);
            image.set_pixels(&icon.pixels, icon.width, icon.height);
            return Some((image.id(), false));
        }
        "GtkProgressBar" => ui::ProgressBar::new(fraction(&text("fraction"), 0.0, 1.0)).id(),
        "GtkLevelBar" => ui::ProgressBar::new(fraction(&text("value"), 0.0, 1.0)).id(),
        "GtkScale" => {
            let end = |name: &str| text(name).trim().parse::<f32>().unwrap_or(0.0);
            let slider = ui::Slider::new(fraction(&text("adjustment/value"), end("adjustment/lower"), end("adjustment/upper")));
            if crate::logic::gtk::layout::is_vertical(doc, path) {
                ui::Control::from_id(slider.id()).set_orientation(ui::ORIENTATION_VERTICAL);
            }
            slider.id()
        }
        "GtkSpinner" => ui::Spinner::new().id(),
        "GtkFrame" => ui::GroupBox::new(&text("label")).id(),
        "GtkSeparator" => {
            let line = ui::View::new();
            line.set_color(tc.separator);
            return Some((line.id(), false));
        }
        "GtkListBox" => {
            let list = ui::View::new();
            list.set_color(tc.control_bg);
            return Some((list.id(), false));
        }
        "GtkHeaderBar" => {
            let bar = ui::View::new();
            bar.set_color(tc.toolbar_bg);
            return Some((bar.id(), false));
        }
        _ => return None,
    };
    Some((id, true))
}
