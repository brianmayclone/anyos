//! A field of the user interface that lies above a page while it is open.
use crate::contract::{Edit, EditKind};
use crate::PageView;
use alloc::string::String;
use libanyui_client as ui;
use ui::Widget;

pub(crate) struct Field {
    pub edit: Edit,
    control: ui::Control,
    /// Enter was pressed or something was chosen. It ends at the next tick,
    /// because the control is still busy with its event.
    pub done: bool,
}

impl PageView {
    /// Says whether the user is writing in a field above the page.
    pub fn has_field(&self) -> bool {
        self.field.is_some()
    }

    pub(crate) fn open_field(&mut self, edit: &Edit) {
        self.close_field();
        let control = match &edit.kind {
            EditKind::Choice(options) => {
                let mut labels = String::new();
                for (i, label) in options.iter().enumerate() {
                    if i > 0 {
                        labels.push('|');
                    }
                    labels.extend(label.chars().map(|c| if c == '|' { '/' } else { c }));
                }
                let list = ui::DropDown::new(&labels);
                if let Some(i) = options.iter().position(|o| *o == edit.text) {
                    list.set_selected_index(i as u32);
                }
                if let Some(host) = self.host {
                    list.on_selection_changed(move |e| host.chosen(e.index as usize));
                }
                self.main.extent.add(&list);
                ui::Control::from_id(list.id())
            }
            _ => {
                let text = ui::TextArea::new();
                text.set_text(&edit.text);
                // The page is white in the dark design too.
                text.set_color(0xffff_ffff);
                text.set_text_color(0xff00_0000);
                self.main.extent.add(&text);
                if let Some(host) = self.host {
                    text.on_text_changed(move |e| host.written(e.text()));
                    text.on_key_down(move |e| {
                        if e.keycode == ui::KEY_ESCAPE {
                            host.finish();
                        }
                    });
                }
                text.set_cursor(edit.text.len() as u32);
                ui::Control::from_id(text.id())
            }
        };
        self.field = Some(Field { edit: edit.clone(), control, done: false });
        self.place_field();
        control.focus();
        self.redraw();
    }

    pub(crate) fn close_field(&mut self) {
        if let Some(field) = self.field.take() {
            field.control.remove();
            self.main.canvas.focus();
            self.redraw();
        }
    }

    /// Keeps the field at its place on the page, and large enough.
    pub(crate) fn place_field(&mut self) {
        let Some(field) = &self.field else { return };
        let Some(p) = self.layout.pages.get(field.edit.page) else { return };
        let (s, a) = (self.layout.scale, field.edit.area);
        let (x, y) = ((p.x + a[0] * s) as i32, (p.y + a[1] * s) as i32);
        let (w, h) = (((a[2] - a[0]) * s) as u32, ((a[3] - a[1]) * s) as u32);
        let control = &field.control;
        if field.edit.size > 0. {
            // The letters lie where they are on the page.
            control.set_font_size(((field.edit.size * s + 0.5) as u32).clamp(6, 200));
            control.set_position(x - 6, y - 5);
            control.set_size((w + 14).max(60), (h + 12).max(24));
        } else {
            control.set_font_size((h * 6 / 10).clamp(9, 14));
            // Notes at the edge stay in the window.
            let room = self.main.all.0.saturating_sub(w.max(60)) as i32;
            control.set_position(x.min(room).max(0), y);
            control.set_size(w.max(60), h.max(26));
        }
    }
}
