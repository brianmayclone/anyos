//! The field to write a text box or a note in, right on the page.
use crate::ui::Widget;
use crate::layout::{from_page, to_page, view};
use crate::{app, changed, commands, files, ui, Tool};
use anyos_std::i18n::{t, tf};
use anyos_std::String;
use libpdf::Rect;
use libpdfedit::{FieldKind, Kind, Line, Shape};

pub struct Field {
    page: usize,
    /// The note that is changed. Nothing for a new one.
    pub note: Option<usize>,
    /// Its text lies where the field is.
    pub covers: bool,
    /// On the page.
    area: Rect,
    text: String,
    control: Control,
    /// A field of a form, and whether it has several lines.
    pub form: Option<bool>,
    /// A line of the page itself.
    pub line: Option<Line>,
}
enum Control {
    Text(ui::TextArea),
    List(ui::DropDown),
}
impl Control {
    fn any(&self) -> ui::Control {
        ui::Control::from_id(match self {
            Control::Text(t) => t.id(),
            Control::List(l) => l.id(),
        })
    }
}

const NOTE: (u32, u32) = (240, 110);

/// From the page to the points of everything that is scrolled.
fn whole_view(page: usize) -> [f64; 6] {
    let a = app();
    let p = a.layout.pages[page];
    view(a.doc.as_ref().unwrap().editor.document(), page, p.x, p.y, p.w, p.h)
}

fn begin(page: usize, note: Option<usize>, covers: bool, area: Rect, text: &str, form: Option<bool>) {
    let a = app();
    let control = ui::TextArea::new();
    control.set_text(text);
    // The page is white in the dark design too.
    control.set_color(0xffff_ffff);
    control.set_text_color(0xff00_0000);
    a.main.extent.add(&control);
    control.on_text_changed(|e| {
        if let Some(field) = &mut app().field {
            field.text = e.text();
            // In a field with one line, Enter ends it.
            if field.form == Some(false) && field.text.contains('\n') {
                field.text.retain(|c| c != '\n');
                finish();
                return changed();
            }
        }
        follow();
    });
    control.on_key_down(|e| {
        if e.keycode == ui::KEY_ESCAPE {
            finish();
            changed();
        }
    });
    a.field = Some(Field { page, note, covers, area, text: text.into(), control: Control::Text(control), form, line: None });
    follow();
    if let Some(Control::Text(control)) = a.field.as_ref().map(|f| &f.control) {
        control.focus();
        control.set_cursor(text.len() as u32);
    }
    a.dirty = true;
}

/// Keeps the field at its place on the page, and large enough.
pub fn follow() {
    let a = app();
    let Some(field) = &a.field else { return };
    let b = from_page(whole_view(field.page), field.area);
    let control = field.control.any();
    if let Some(line) = &field.line {
        let size = (line.size * a.layout.scale + 0.5) as u32;
        let room = a.main.all.0 as f64 - b[0];
        control.set_font_size(size.clamp(8, 200));
        control.set_position(b[0] as i32 - 6, b[1] as i32 - 5);
        control.set_size(((b[2] - b[0]) * 1.4 + 60.).min(room).max(120.) as u32, (b[3] - b[1]).max(18.) as u32 + 12);
    } else if field.form.is_some() {
        let (w, h) = ((b[2] - b[0]) as u32, (b[3] - b[1]) as u32);
        control.set_font_size((h * 6 / 10).clamp(9, 14));
        control.set_position(b[0] as i32, b[1] as i32);
        control.set_size(w.max(60), h.max(26));
    } else if field.covers {
        let size = a.doc.as_ref().and_then(|d| d.editor.note(field.note?)).map_or(a.styles[0].size, |n| n.style.size);
        let width = (b[2] - b[0]) / a.layout.scale;
        let height = a.doc.as_ref().map_or(20., |d| d.editor.text_height(&field.text, width, size)) * a.layout.scale;
        control.set_font_size(((size * a.layout.scale + 0.5) as u32).clamp(6, 200));
        control.set_position(b[0] as i32 - 4, b[1] as i32 - 4);
        control.set_size((b[2] - b[0]) as u32 + 14, height.max(b[3] - b[1]) as u32 + 14);
    } else {
        let room = a.main.all.0.saturating_sub(NOTE.0 + 8) as i32;
        control.set_font_size(13);
        control.set_position((b[2] as i32 + 6).min(room).max(0), b[1] as i32);
        control.set_size(NOTE.0, NOTE.1);
    }
}

pub fn begin_text(page: usize, x: i32, y: i32) {
    let a = app();
    let (ox, oy) = a.main.offset();
    let p = a.layout.pages[page];
    let (s, size) = (a.layout.scale, a.styles[0].size);
    let x = ((x + ox) as f64).clamp(p.x, (p.x + p.w - 60. * s).max(p.x));
    let height = (size * 1.25 + 6.) * s;
    let y = ((y + oy) as f64 - height / 2.).clamp(p.y, (p.y + p.h - height).max(p.y));
    let right = (x + 240. * s).min(p.x + p.w - 6.);
    begin(page, None, true, to_page(whole_view(page), [x, y, right, y + height]), "", None);
}
pub fn begin_note(page: usize, at: [f64; 2], _x: i32, _y: i32) {
    begin(page, None, false, [at[0], at[1] - 20., at[0] + 20., at[1]], "", None);
}
/// Writes in the note that is chosen.
pub fn edit() {
    let a = app();
    let Some((page, object)) = a.note else { return edit_line() };
    let Some(note) = a.doc.as_ref().and_then(|d| d.editor.note(object)) else { return };
    if matches!(note.kind, Kind::Text | Kind::Note) && !note.locked {
        begin(page, Some(object), note.kind == Kind::Text, note.area, &note.text, None);
    }
}

/// The line of the page with the chosen text, if it can be changed.
pub fn chosen_line() -> Option<(usize, Line)> {
    let a = app();
    let ((page, range), doc) = (a.chosen.as_ref()?, a.doc.as_ref()?);
    let line = doc.editor.line_at(&a.paint.drawing(doc, *page), range.start)?;
    (range.end <= line.letters.end).then_some((*page, line))
}
/// Changes the line with the chosen text.
fn edit_line() {
    let Some((page, line)) = chosen_line() else { return };
    app().chosen = None;
    begin(page, None, true, line.area, &line.text, Some(false));
    if let Some(field) = &mut app().field {
        field.line = Some(line);
    }
    follow();
}
/// `other` takes the font of the system for what is new.
fn write_line(page: usize, line: &Line, text: &str, other: bool) {
    let a = app();
    let Some(doc) = &mut a.doc else { return };
    let drawing = a.paint.drawing(doc, page);
    if doc.editor.line_at(&drawing, line.letters.start).is_none_or(|l| l.letters != line.letters || l.text != line.text) {
        return;
    }
    if let Some(letter) = doc.editor.lacking(page, &drawing, line, text).filter(|_| !other) {
        let (line, text) = (line.clone(), String::from(text));
        let question = tf("The font of this text has no “{}”. Another font can take its place.", &[&letter]);
        // No command may go on without the change that is still open.
        a.asking = true;
        return ui::MessageBox::question(&a.win, t("Edit text"), t("Use another font?"), &question, t("Use another font"), false, move |yes| {
            app().asking = false;
            if yes {
                write_line(page, &line, &text, true);
                changed();
            }
        });
    }
    if doc.editor.rewrite(page, &drawing, line, text, other) {
        commands::page_changed(page);
    } else {
        ui::MessageBox::show(ui::MessageBoxType::Warning, t("This line could not be changed."), Some(t("OK")));
    }
}

/// Fills in the field of a form that was clicked.
pub fn fill(page: usize, object: usize) {
    let a = app();
    let Some(doc) = &mut a.doc else { return };
    let (Some(field), Some(note)) = (doc.editor.field(object), doc.editor.note(object)) else { return };
    if field.read_only {
        return;
    }
    match field.kind {
        FieldKind::Text { lines } => begin(page, Some(object), true, note.area, &field.value, Some(lines)),
        FieldKind::Check | FieldKind::Radio => {
            if doc.editor.tick(object) {
                a.paint.forget(false);
                a.thumbs.pages_changed();
            }
        }
        FieldKind::Choice(options) => {
            let mut labels = String::new();
            for (i, (_, label)) in options.iter().enumerate() {
                if i > 0 {
                    labels.push('|');
                }
                labels.extend(label.chars().map(|c| if c == '|' { '/' } else { c }));
            }
            let list = ui::DropDown::new(&labels);
            if let Some(i) = options.iter().position(|o| o.0 == field.value) {
                list.set_selected_index(i as u32);
            }
            a.main.extent.add(&list);
            list.on_selection_changed(move |e| {
                if let (Some(field), Some(option)) = (&mut app().field, options.get(e.index as usize)) {
                    field.text = option.0.clone();
                }
                // Not here: the list is still busy with this event.
                app().finish_soon = true;
            });
            a.field = Some(Field { page, note: Some(object), covers: true, area: note.area, text: field.value, control: Control::List(list), form: Some(false), line: None });
            follow();
            if let Some(field) = &a.field {
                field.control.any().focus();
            }
        }
        FieldKind::Other => {}
    }
}

/// Takes over what was written. Says whether there was a field.
pub fn finish() -> bool {
    let a = app();
    let Some(field) = a.field.take() else { return false };
    field.control.any().remove();
    a.main.canvas.focus();
    a.dirty = true;
    let Some(doc) = &mut a.doc else { return true };
    let text = field.text.trim_end();
    let page = field.page;
    if let Some(line) = &field.line {
        if text != line.text.trim_end() {
            write_line(page, line, text, false);
        }
        return true;
    }
    if let Some(letter) = doc.editor.unknown_letter(text).filter(|_| field.covers) {
        ui::MessageBox::show(ui::MessageBoxType::Warning, &tf("The fonts of the system have no “{}”. A question mark takes its place.", &[&letter]), Some(t("OK")));
    }
    if let (Some(_), Some(object)) = (field.form, field.note) {
        if doc.editor.field(object).is_some_and(|f| f.value != field.text) {
            doc.editor.fill(object, &field.text);
            // The same field can be on other pages too.
            a.paint.forget(false);
            a.thumbs.pages_changed();
        }
        return true;
    }
    match field.note {
        Some(object) => {
            if doc.editor.note(object).is_some_and(|n| n.text != text) {
                if text.is_empty() && field.covers {
                    doc.editor.remove_note(page, object);
                    a.note = None;
                } else {
                    doc.editor.change_text(object, text);
                }
                commands::notes_changed(page);
            }
        }
        None if text.trim().is_empty() => a.tool = Tool::Select,
        None => {
            let style = a.styles[commands::style_of(if field.covers { Tool::Text } else { Tool::Note })].clone();
            let made = if field.covers {
                let b = from_page(whole_view(page), field.area);
                let s = a.layout.scale;
                // As wide as the text, or as wide as the field for more lines.
                let width = doc.editor.text_width(text, style.size).min((b[2] - b[0]) / s);
                let height = doc.editor.text_height(text, width, style.size);
                let area = to_page(whole_view(page), [b[0], b[1], b[0] + width * s, b[1] + height * s]);
                doc.editor.add_note(page, Shape::Text { area, text }, &style)
            } else {
                doc.editor.add_note(page, Shape::Note { at: [field.area[0], field.area[3]], text }, &style)
            };
            files::placed(page, made);
        }
    }
    true
}
