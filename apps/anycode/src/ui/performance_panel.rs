//! What a recorded program has spent its time on.
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use core::cell::Cell;
use libanyui_client as ui;
use ui::{ColumnDef, IconType, Widget};

use crate::logic::profile::{short_name, Function, Profile};
use crate::util::path;

/// The chart has a fixed number of columns and is stretched to its place.
const WIDTH: u32 = 900;
const HEIGHT: u32 = 44;
/// So many functions are listed.
const MOST: usize = 500;

pub struct PerformancePanel {
    empty: ui::View,
    hint: ui::Label,
    pub start: ui::Button,
    result: ui::View,
    summary: ui::Label,
    pub views: ui::SegmentedControl,
    pub again: ui::PlainButton,
    pub everything: ui::PlainButton,
    pub timeline: ui::Canvas,
    pub functions: ui::DataGrid,
    calls: ui::DataGrid,
    /// Chosen part of the chart, in thousandths.
    marked: Cell<Option<(u32, u32)>>,
    from: Cell<u32>,
}

impl PerformancePanel {
    /// Second, the view to show in the tab.
    pub fn new() -> (Self, ui::View) {
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_FILL);
        panel.set_color(tc.editor_bg);
        let view = |parent: &ui::View| {
            let view = ui::View::new();
            view.set_dock(ui::DOCK_FILL);
            view.set_color(tc.editor_bg);
            parent.add(&view);
            view
        };

        let empty = view(&panel);
        let hint = ui::Label::new("");
        hint.set_position(14, 14);
        hint.set_size(640, 20);
        hint.set_text_color(tc.text_secondary);
        empty.add(&hint);
        let start = ui::Button::new(t("Record Performance"));
        start.set_position(14, 44);
        start.set_size(190, 30);
        start.set_color(tc.accent);
        empty.add(&start);

        let result = view(&panel);
        result.set_visible(false);
        let header = ui::View::new();
        header.set_dock(ui::DOCK_TOP);
        header.set_size(600, 36);
        header.set_color(tc.editor_bg);
        result.add(&header);
        let icon = |name: &str, tooltip: &str| {
            let button = ui::PlainButton::new("");
            button.set_dock(ui::DOCK_RIGHT);
            button.set_size(28, 28);
            button.set_margin(0, 4, 8, 4);
            button.set_system_icon(name, IconType::Outline, tc.text_secondary, 17);
            button.set_tooltip(tooltip);
            header.add(&button);
            button
        };
        let again = icon("player-record", t("Record Again"));
        let views = ui::SegmentedControl::new(&format!("{}|{}", t("Functions"), t("System Calls")));
        views.set_dock(ui::DOCK_RIGHT);
        views.set_size(216, 26);
        views.set_margin(0, 5, 10, 5);
        header.add(&views);
        let everything = icon("zoom-reset", t("Show the Whole Recording"));
        everything.set_visible(false);
        let summary = ui::Label::new("");
        summary.set_dock(ui::DOCK_FILL);
        summary.set_margin(14, 10, 8, 0);
        summary.set_text_color(tc.text);
        header.add(&summary);

        let timeline = ui::Canvas::new(600, HEIGHT);
        timeline.set_dock(ui::DOCK_TOP);
        timeline.set_margin(14, 0, 14, 6);
        timeline.set_pixel_size(WIDTH, HEIGHT);
        timeline.set_tooltip(t("Used processors and memory. Drag to look at a part."));
        result.add(&timeline);

        let grid = |columns: &[ColumnDef]| {
            let grid = ui::DataGrid::new(600, 200);
            grid.set_dock(ui::DOCK_FILL);
            grid.set_row_height(22);
            grid.set_columns(columns);
            result.add(&grid);
            grid
        };
        let number = |title: &str, width| ColumnDef::new(title).width(width).align(ui::ALIGN_RIGHT).numeric();
        let functions = grid(&[
            ColumnDef::new(t("Function")).width(224),
            number(t("Own Time"), 92),
            number("%", 54),
            number(t("With Calls"), 96),
            number("%", 54),
            ColumnDef::new(t("Place")).width(130),
        ]);
        let calls = grid(&[
            ColumnDef::new(t("System Call")).width(150),
            number(t("Count"), 74),
            number(t("Duration"), 96),
            number(t("Average"), 104),
            number(t("Longest"), 110),
            number(t("Processor Time"), 112),
        ]);
        calls.set_visible(false);
        calls.set_tooltip(t("With the time spent waiting. Always for the whole recording."));
        let this = Self {
            empty,
            hint,
            start,
            result,
            summary,
            views,
            again,
            everything,
            timeline,
            functions,
            calls,
            marked: Cell::new(None),
            from: Cell::new(0),
        };
        this.wait("");
        (this, panel)
    }

    /// Shows a text instead of a result. Without one, it offers a recording.
    pub fn wait(&self, text: &str) {
        self.start.set_visible(text.is_empty());
        self.hint.set_text(if text.is_empty() {
            t("See which functions of your program take the most time.")
        } else {
            text
        });
        self.empty.set_visible(true);
        self.result.set_visible(false);
    }

    pub fn select(&self, view: u32) {
        self.functions.set_visible(view == 0);
        self.calls.set_visible(view == 1);
    }

    fn position(&self, x: i32) -> u32 {
        let width = self.timeline.get_size().0.max(1);
        (x.max(0) as u32 * 1000 / width).min(1000)
    }

    pub fn mark_from(&self, x: i32) {
        self.from.set(self.position(x));
    }

    pub fn mark_to(&self, x: i32) {
        let (a, b) = (self.from.get(), self.position(x));
        // A mere click shows everything again.
        self.marked.set((a.abs_diff(b) > 5).then_some((a.min(b), a.max(b))));
    }

    pub fn unmark(&self) {
        self.marked.set(None);
    }

    /// The chosen part of a recording of this length.
    pub fn part(&self, length: u64) -> (u64, u64) {
        match self.marked.get() {
            Some((from, to)) => (length * from as u64 / 1000, length * to as u64 / 1000),
            None => (0, u64::MAX),
        }
    }

    pub fn show(&self, profile: &Profile, functions: &[Function], part: (u64, u64)) {
        let tc = ui::theme::colors();
        self.empty.set_visible(false);
        self.result.set_visible(true);
        self.everything.set_visible(self.marked.get().is_some());
        let length = part.1.min(profile.length()) - part.0;
        let ticks = profile.ticks(part);
        let mut summary = tf(
            "Duration {}  ·  Processor {}  ·  System {}",
            &[&time(length), &time(ticks * 1000), &time(profile.system_ticks(part) * 1000)],
        );
        if let Some(most) = profile.memory.iter().map(|m| m.1).max() {
            summary.push_str(&format!("  ·  {} MB", most.div_ceil(1024)));
        }
        if profile.lost > 0 {
            summary.push_str(&format!("  ·  {}", tf("{} not recorded", &[&time(profile.lost * 1000)])));
        }
        self.summary.set_text(&summary);
        self.summary.set_tooltip(&summary);
        self.draw(profile);

        let share = |value: u64| format!("{:.1}", value as f64 * 100.0 / ticks.max(1) as f64);
        let shown = &functions[..functions.len().min(MOST)];
        let rows = shown.iter().map(|f| {
            let place = match f.line {
                0 => String::new(),
                line => format!("{}:{line}", path::basename(&f.file)),
            };
            [short_name(&f.name), format!("{} ms", f.own), share(f.own), format!("{} ms", f.total), share(f.total), place]
        });
        fill(&self.functions, rows.collect());
        let colors: Vec<u32> = shown
            .iter()
            .flat_map(|f| {
                // What is worth a look stands out.
                let heavy = f.own * 10 >= ticks.max(1);
                let own = if heavy { tc.warning } else { tc.text };
                [tc.text, own, own, tc.text, tc.text, tc.text_secondary]
            })
            .collect();
        self.functions.set_cell_colors(&colors);

        // One unit in a column, so that sorting works.
        let us = |time: f64| format!("{time:.1} µs");
        let rows = profile.calls.iter().map(|c| {
            let average = c.time as f64 / c.count.max(1) as f64;
            [c.name.clone(), format!("{}", c.count), format!("{:.1} ms", c.time as f64 / 1000.0), us(average), us(c.longest as f64), format!("{} ms", c.ticks)]
        });
        fill(&self.calls, rows.collect());
    }

    /// Bars for used processors, a line for the memory.
    fn draw(&self, profile: &Profile) {
        let tc = ui::theme::colors();
        let canvas = &self.timeline;
        canvas.clear(tc.sidebar_bg);
        let column = |thousandth: u32| (thousandth * WIDTH / 1000) as i32;
        if let Some((from, to)) = self.marked.get() {
            canvas.fill_rect(column(from), 0, (column(to) - column(from)).max(1) as u32, HEIGHT, tc.selection);
        }
        const BAR: u32 = 3;
        let load = profile.load((WIDTH / BAR) as usize);
        let most = load.iter().copied().max().unwrap_or(0).max(100);
        for (i, value) in load.iter().enumerate().filter(|l| *l.1 > 0) {
            let height = (value * (HEIGHT - 6) / most).max(1);
            canvas.fill_rect((i as u32 * BAR) as i32, (HEIGHT - height) as i32, BAR, height, tc.accent);
        }
        let most = profile.memory.iter().map(|m| m.1).max().unwrap_or(0).max(1) as u64;
        let point = |m: &(u32, u32)| {
            let x = m.0 as u64 * 1000 * WIDTH as u64 / profile.length();
            let y = (HEIGHT - 3) as u64 - m.1 as u64 * (HEIGHT - 6) as u64 / most;
            (x as i32, y as i32)
        };
        for pair in profile.memory.windows(2) {
            let (a, b) = (point(&pair[0]), point(&pair[1]));
            canvas.draw_line(a.0, a.1, b.0, b.1, tc.text_secondary);
        }
    }
}

/// Microseconds in a unit that is easy to read.
fn time(us: u64) -> String {
    match us {
        0..=999_999 => format!("{} ms", us / 1000),
        _ => format!("{:.2} s", us as f64 / 1e6),
    }
}

fn fill<const N: usize>(grid: &ui::DataGrid, rows: Vec<[String; N]>) {
    let mut data = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            data.push(0x1e);
        }
        data.extend_from_slice(row.join("\u{1f}").as_bytes());
    }
    grid.set_row_count(rows.len() as u32);
    grid.set_data_raw(&data);
}
