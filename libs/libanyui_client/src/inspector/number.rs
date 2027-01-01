//! The field for a number in an inspector: less, the value, more.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use core::cell::{Cell, RefCell};

use super::amount::{shown, typed, Range};
use crate::{events, theme, IconType, PlainButton, TextField, View, Widget, DOCK_FILL, DOCK_LEFT, DOCK_RIGHT};

/// Values are hundredths: 1250 is 12.5.
#[derive(Clone)]
pub struct Number {
    inner: Rc<Inner>,
}

struct Inner {
    row: View,
    field: TextField,
    less: PlainButton,
    more: PlainButton,
    unit: String,
    range: Range,
    value: Cell<Option<i32>>,
    changed: RefCell<Option<Box<dyn FnMut(i32)>>>,
}

impl Number {
    pub(super) fn new(unit: &str, range: Range) -> Self {
        let row = View::new();
        let (less, field, more) = (button("minus"), TextField::new(), button("plus"));
        less.set_dock(DOCK_LEFT);
        more.set_dock(DOCK_RIGHT);
        field.set_dock(DOCK_FILL);
        field.set_margin(2, 1, 2, 1);
        field.set_font_size(12);
        row.add(&less);
        row.add(&more);
        row.add(&field);
        let inner = Inner {
            row,
            field,
            less,
            more,
            unit: String::from(unit),
            range,
            value: Cell::new(None),
            changed: RefCell::new(None),
        };
        let new = Self { inner: Rc::new(inner) };
        for (up, button) in [(false, &new.inner.less), (true, &new.inner.more)] {
            let own = new.clone();
            button.on_click(move |_| {
                own.take_typed();
                let from = own.inner.value.get().unwrap_or(own.inner.range.least.max(0));
                own.choose(own.inner.range.next(from, up));
            });
        }
        let own = new.clone();
        new.inner.field.on_submit(move |_| {
            own.take_typed();
            own.inner.field.select_all();
        });
        let own = new.clone();
        let (thunk, data) = events::register(move |_, _| own.take_typed());
        new.inner.field.on_blur_raw(thunk, data);
        new
    }

    pub(super) fn row(&self) -> &View {
        &self.inner.row
    }

    /// Shows a value without telling the program. `None` stays empty, for a
    /// selection with several values.
    /// The same value again leaves alone what the user is typing.
    pub fn set(&self, value: Option<i32>) {
        if self.inner.value.get() != value {
            self.show(value);
        }
    }

    fn show(&self, value: Option<i32>) {
        self.inner.value.set(value);
        let text = value.map_or_else(String::new, |v| shown(v, &self.inner.unit, comma()));
        if content(&self.inner.field) != text {
            self.inner.field.set_text(&text);
        }
    }

    pub fn value(&self) -> Option<i32> {
        self.inner.value.get()
    }

    /// Called when the user has chosen another value.
    pub fn on_changed(&self, f: impl FnMut(i32) + 'static) {
        *self.inner.changed.borrow_mut() = Some(Box::new(f));
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.inner.field.set_enabled(enabled);
        self.inner.less.set_enabled(enabled);
        self.inner.more.set_enabled(enabled);
    }

    fn take_typed(&self) {
        let text = content(&self.inner.field);
        let before = self.inner.value.get();
        if text == before.map_or_else(String::new, |v| shown(v, &self.inner.unit, comma())) {
            return;
        }
        match typed(&text) {
            Some(value) => self.choose(value.clamp(self.inner.range.least, self.inner.range.most)),
            None => self.show(before),
        }
    }

    fn choose(&self, value: i32) {
        let other = self.inner.value.get() != Some(value);
        self.show(Some(value));
        if !other {
            return;
        }
        // The program may set this field again from here.
        let taken = self.inner.changed.borrow_mut().take();
        if let Some(mut tell) = taken {
            tell(value);
            self.inner.changed.borrow_mut().get_or_insert(tell);
        }
    }
}

fn button(icon: &str) -> PlainButton {
    let button = PlainButton::new("");
    button.set_size(24, 26);
    button.set_system_icon(icon, IconType::Outline, theme::colors().text_secondary, 14);
    button
}

fn comma() -> char {
    if anyos_std::i18n::decimal(5).contains(',') { ',' } else { '.' }
}

fn content(field: &TextField) -> String {
    let mut buffer = [0u8; 64];
    let length = field.get_text(&mut buffer) as usize;
    String::from_utf8_lossy(&buffer[..length.min(64)]).into_owned()
}
