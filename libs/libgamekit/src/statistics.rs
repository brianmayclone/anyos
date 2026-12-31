//! Won and lost games per kind of game, and the window that shows them.

use anyos_std::json::Value;
use anyos_std::{format, i18n::t, String, Vec};
use libanyui_client::{self as ui, form, Widget};

use crate::clock;

/// The numbers of one kind of game, such as a level.
#[derive(Clone, Copy, Default)]
pub struct Record {
    pub played: u64,
    pub won: u64,
    /// 0: none yet.
    pub best_seconds: u64,
    pub all_seconds: u64,
    pub best_points: u64,
    pub row: u64,
    pub best_row: u64,
}

impl Record {
    pub fn read(value: &Value) -> Self {
        let number = |key: &str| value[key].as_u64().unwrap_or(0);
        Self {
            played: number("played"),
            won: number("won").min(number("played")),
            best_seconds: number("best_seconds"),
            all_seconds: number("all_seconds"),
            best_points: number("best_points"),
            row: number("row"),
            best_row: number("best_row"),
        }
    }

    pub fn write(&self) -> Value {
        let mut value = Value::new_object();
        for (key, number) in [
            ("played", self.played), ("won", self.won), ("best_seconds", self.best_seconds), ("all_seconds", self.all_seconds),
            ("best_points", self.best_points), ("row", self.row), ("best_row", self.best_row),
        ] {
            value.set(key, number.into());
        }
        value
    }

    pub fn lose(&mut self) {
        self.played = self.played.saturating_add(1);
        self.row = 0;
    }

    /// Only a win without help counts for the best time.
    pub fn win(&mut self, seconds: u64, points: u64, alone: bool) {
        self.played = self.played.saturating_add(1);
        self.won = self.won.saturating_add(1);
        self.row = self.row.saturating_add(1);
        self.best_row = self.best_row.max(self.row);
        self.all_seconds = self.all_seconds.saturating_add(seconds);
        self.best_points = self.best_points.max(points);
        if alone && (self.best_seconds == 0 || seconds < self.best_seconds) {
            self.best_seconds = seconds.max(1);
        }
    }
}

/// `points` adds the most points. `on_clear` runs after the user has agreed.
pub fn show(owner: &ui::Window, records: &[(String, Record)], points: bool, on_clear: impl Fn() + 'static) {
    let height = (120 + records.len() as u32 * (if points { 5 } else { 4 } * 45 + 44)).min(560);
    let win = ui::Window::new_with_flags(t("Statistics"), -1, -1, 420, height, ui::WIN_FLAG_NO_MAXIMIZE | ui::WIN_FLAG_NO_MINIMIZE);
    win.set_modal(owner);
    let footer = form::footer(&win);
    let id = win.id();
    let close = move || ui::Window::from_id(id).destroy();
    let done = form::action(&footer, t("Close"), 110, ui::DOCK_RIGHT);
    form::primary(&done);
    done.on_click(move |_| close());
    let clear = form::action(&footer, t("Reset..."), 130, ui::DOCK_LEFT);
    let on_clear = alloc::rc::Rc::new(on_clear);
    clear.on_click(move |_| {
        let run = on_clear.clone();
        ui::MessageBox::confirm(t("Reset the statistics?"), t("All numbers start again at zero."), t("Reset"), move || {
            run();
            close();
        });
    });
    let page = form::page(&win);
    for (name, record) in records {
        let (_, card) = form::section(&page, name);
        let share = if record.played == 0 { 0 } else { record.won * 100 / record.played };
        let time = |seconds: u64| if seconds == 0 { String::from("–") } else { clock::shown(seconds) };
        let mut lines: Vec<(&str, String)> = anyos_std::vec![
            (t("Games won"), format!("{} / {}  ({share} %)", record.won, record.played)),
            (t("Best time"), time(record.best_seconds)),
            (t("Average time"), time(record.all_seconds / record.won.max(1))),
            (t("Won in a row"), format!("{}  ({} {})", record.row, t("best:"), record.best_row)),
        ];
        if points {
            lines.push((t("Most points"), format!("{}", record.best_points)));
        }
        let count = lines.len();
        for (n, (title, value)) in lines.into_iter().enumerate() {
            let label = ui::Label::new(&value);
            label.set_dock(ui::DOCK_FILL);
            label.set_margin(170, 14, 0, 8);
            label.set_font_size(13);
            label.set_text_align(ui::TEXT_ALIGN_RIGHT);
            label.set_text_color(ui::theme::colors().text);
            form::line(&card, title, n + 1 == count).add(&label);
        }
    }
    win.on_key_down(move |key| {
        if key.keycode == ui::KEY_ESCAPE {
            close();
        }
    });
    win.on_close(move |_| close());
}
