//! What a recorded program has spent its time on.
use alloc::{collections::BTreeSet, format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use core::cell::{Cell, RefCell};
use libanyui_client as ui;
use ui::{ColumnDef, IconType, Widget};

use crate::logic::memory_use::{narrow, MemoryUse, Site};
use crate::logic::profile::{short_name, EventKind, Function, Node, Places, Profile};
use crate::logic::trace_rows::{duration, Kind, Row, Rows};
use crate::util::path;

/// The chart has a fixed number of columns and is stretched to its place.
const WIDTH: u32 = 900;
const HEIGHT: u32 = 36;
/// So many functions are listed.
const MOST: usize = 500;
const MOST_EVENTS: usize = 5000;

/// What the third view shows.
#[derive(Clone, Copy, PartialEq)]
enum Third {
    /// A kernel makes no system calls.
    None,
    /// Who has asked for memory, if that was recorded.
    Memory,
    Calls,
    /// What a driver did with the device.
    Events,
}

pub struct PerformancePanel {
    empty: ui::View,
    hint: ui::Label,
    pub start: ui::Button,
    pub start_memory: ui::Button,
    pub open_other: ui::Button,
    result: ui::View,
    summary: ui::Label,
    pub views: ui::SegmentedControl,
    pub again: ui::PlainButton,
    pub save: ui::PlainButton,
    pub load: ui::PlainButton,
    pub everything: ui::PlainButton,
    pub chart: ui::Canvas,
    pub timeline: ui::Timeline,
    /// What the pointer or a click means.
    detail: ui::Label,
    trace: ui::View,
    rows_shown: RefCell<Rows>,
    /// The recording is on the time axis.
    drawn: Cell<bool>,
    /// The other views show a different part.
    stale: Cell<bool>,
    length: Cell<u64>,
    pub functions: ui::DataGrid,
    pub tree: ui::DataGrid,
    nodes: RefCell<Vec<Node>>,
    /// Nodes in the order of the rows, and those whose callees are shown.
    rows: RefCell<Vec<usize>>,
    open: RefCell<BTreeSet<usize>>,
    /// Time of all nodes, for the shares.
    whole: Cell<u64>,
    calls: ui::DataGrid,
    pub sites: ui::DataGrid,
    site_places: RefCell<Vec<(String, u32)>>,
    pub events: ui::DataGrid,
    /// Where the events of the rows happened.
    places: RefCell<Vec<(String, u32)>>,
    /// Shows only what the driver has caused.
    pub only: ui::PlainButton,
    only_driver: Cell<bool>,
    driver_seen: Cell<bool>,
    third: Cell<Third>,
    /// Chosen part, in microseconds.
    marked: Cell<Option<(u64, u64)>>,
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
        let start_memory = ui::Button::new(t("Record Memory"));
        start_memory.set_position(214, 44);
        start_memory.set_size(190, 30);
        empty.add(&start_memory);
        let open_other = ui::Button::new(t("Open Recording..."));
        open_other.set_position(414, 44);
        open_other.set_size(190, 30);
        empty.add(&open_other);

        let result = view(&panel);
        result.set_visible(false);
        let header = ui::View::new();
        header.set_dock(ui::DOCK_TOP);
        header.set_size(600, 36);
        header.set_color(tc.editor_bg);
        result.add(&header);
        // The buttons have a row of their own, narrow windows have no place
        // next to the views.
        let tools = ui::View::new();
        tools.set_dock(ui::DOCK_TOP);
        tools.set_size(600, 28);
        tools.set_color(tc.editor_bg);
        result.add(&tools);
        let icon = |name: &str, tooltip: &str| {
            let button = ui::PlainButton::new("");
            button.set_dock(ui::DOCK_RIGHT);
            button.set_size(26, 26);
            button.set_margin(0, 0, 6, 2);
            button.set_system_icon(name, IconType::Outline, tc.text, 17);
            button.set_tooltip(tooltip);
            tools.add(&button);
            button
        };
        let again = icon("player-record", t("Record Again"));
        let load = icon("folder-open", t("Open Recording..."));
        let save = icon("device-floppy", t("Save Recording..."));
        let views = ui::SegmentedControl::new(&labels(Third::Calls));
        views.set_dock(ui::DOCK_LEFT);
        views.set_size(430, 26);
        views.set_margin(14, 5, 10, 5);
        header.add(&views);
        let everything = icon("zoom-reset", t("Show the Whole Recording"));
        everything.set_visible(false);
        let only = icon("cpu", t("Only the Driver and What It Calls"));
        only.set_visible(false);
        let summary = ui::Label::new("");
        summary.set_dock(ui::DOCK_FILL);
        summary.set_margin(14, 4, 10, 0);
        summary.set_text_color(tc.text);
        tools.add(&summary);

        let chart = ui::Canvas::new(600, HEIGHT);
        chart.set_dock(ui::DOCK_TOP);
        chart.set_margin(14, 0, 14, 6);
        chart.set_pixel_size(WIDTH, HEIGHT);
        chart.set_tooltip(t("Used processors and memory. Drag to look at a part."));
        result.add(&chart);

        let trace = ui::View::new();
        trace.set_dock(ui::DOCK_FILL);
        trace.set_color(tc.editor_bg);
        trace.set_visible(false);
        result.add(&trace);
        let detail = ui::Label::new("");
        detail.set_dock(ui::DOCK_BOTTOM);
        detail.set_size(600, 22);
        detail.set_margin(14, 2, 14, 2);
        detail.set_text_color(tc.text_secondary);
        trace.add(&detail);
        let timeline = ui::Timeline::new();
        timeline.set_dock(ui::DOCK_FILL);
        timeline.set_head_width(150);
        trace.add(&timeline);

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
        let tree = grid(&[
            ColumnDef::new(t("Function")).width(300),
            number(t("With Calls"), 96),
            number("%", 54),
            number(t("Own Time"), 92),
            ColumnDef::new(t("Place")).width(150),
        ]);
        // Sorted rows would tear the tree apart.
        tree.set_manual_sort(true);
        tree.set_visible(false);
        let events = grid(&[
            number(t("Time"), 84),
            ColumnDef::new(t("Event")).width(130),
            ColumnDef::new(t("Details")).width(140),
            number(t("Count"), 64),
            ColumnDef::new(t("Function")).width(200),
            ColumnDef::new(t("Place")).width(130),
        ]);
        events.set_visible(false);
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
        let sites = grid(&[
            ColumnDef::new(t("Function")).width(126),
            number(t("Not Freed"), 118),
            number(t("Blocks"), 54),
            number(t("Requested"), 88),
            number(t("Count"), 54),
            ColumnDef::new(t("Called From")).width(104),
            ColumnDef::new(t("Place")).width(102),
        ]);
        sites.set_visible(false);
        sites.set_tooltip(t("Places that ask for memory. Always for the whole recording."));
        let this = Self {
            empty,
            hint,
            start,
            start_memory,
            open_other,
            result,
            summary,
            views,
            again,
            save,
            load,
            everything,
            chart,
            timeline,
            detail,
            trace,
            rows_shown: RefCell::default(),
            drawn: Cell::new(false),
            stale: Cell::new(false),
            length: Cell::new(1),
            functions,
            tree,
            nodes: RefCell::default(),
            rows: RefCell::default(),
            open: RefCell::default(),
            whole: Cell::new(0),
            calls,
            sites,
            site_places: RefCell::default(),
            events,
            places: RefCell::default(),
            only,
            only_driver: Cell::new(false),
            driver_seen: Cell::new(false),
            third: Cell::new(Third::Calls),
            marked: Cell::new(None),
            from: Cell::new(0),
        };
        this.wait("");
        (this, panel)
    }

    /// Shows a text instead of a result. Without one, it offers a recording.
    pub fn wait(&self, text: &str) {
        self.start.set_visible(text.is_empty());
        self.start_memory.set_visible(text.is_empty());
        self.open_other.set_visible(text.is_empty());
        self.hint.set_text(if text.is_empty() {
            t("See which functions of your program take the most time or memory.")
        } else {
            text
        });
        self.empty.set_visible(true);
        self.result.set_visible(false);
    }

    pub fn select(&self, view: u32) {
        self.functions.set_visible(view == 0);
        self.tree.set_visible(view == 1);
        let trace = view == self.trace_view();
        self.calls.set_visible(view == 2 && self.third.get() == Third::Calls);
        self.events.set_visible(view == 2 && self.third.get() == Third::Events);
        self.sites.set_visible(view == 2 && self.third.get() == Third::Memory);
        self.trace.set_visible(trace);
        // The time axis has its own names, and shows the load itself.
        self.chart.set_visible(!trace);
        self.only.set_visible(self.driver_seen.get() && !trace);
    }

    /// Number of the view with the time axis, always the last.
    fn trace_view(&self) -> u32 {
        if self.third.get() == Third::None { 2 } else { 3 }
    }

    /// True if the part has changed on the time axis since the last `show`.
    pub fn is_stale(&self) -> bool {
        self.stale.get()
    }

    /// The time axis shows another part. The other views follow later.
    pub fn moved(&self, (from, to): (u64, u64)) {
        let all = from == 0 && to >= self.length.get();
        self.marked.set((!all).then_some((from, to)));
        self.everything.set_visible(!all);
        self.stale.set(true);
        self.explain();
    }

    /// Describes what is under the pointer, else what was chosen.
    pub fn explain(&self) {
        let shown = self.rows_shown.borrow();
        let bar = self.timeline.hovered().or_else(|| self.timeline.selected()).and_then(|i| shown.bars.get(i));
        let Some(bar) = bar else {
            let (from, to) = self.timeline.shown();
            return self.detail.set_text(&tf("Shows {}. Ctrl and the wheel zoom, dragging shows a part, a double click everything.", &[&duration(to.saturating_sub(from))]));
        };
        let mut text = String::from(match bar.kind {
            Kind::Program => t("Program"),
            Kind::System => t("System"),
            Kind::Driver => t("Driver"),
            Kind::Call => t("System Call"),
            Kind::Several => t("Many short calls"),
            Kind::Open => t("Did not return"),
            Kind::Event(kind) => event_name(kind),
            Kind::Memory => t("Memory"),
        });
        let mut add = |part: &str| {
            text.push_str("  ·  ");
            text.push_str(part);
        };
        if let Some(name) = bar.name.and_then(|n| shown.names.get(n)) {
            add(name);
        }
        add(&tf("at {}", &[&duration(bar.start)]));
        if bar.end > bar.start {
            add(&duration(bar.end - bar.start));
        }
        if bar.count > 1 {
            add(&tf("{} times", &[&bar.count]));
        }
        self.detail.set_text(&text);
    }

    fn show_trace(&self, profile: &Profile, places: &Places, machine: bool) {
        let tc = ui::theme::colors();
        let shown = Rows::new(profile, places);
        let color = |kind| match kind {
            Kind::Program | Kind::Driver => tc.accent,
            Kind::System => tc.warning,
            Kind::Call | Kind::Several => tc.control_hover,
            Kind::Open | Kind::Event(EventKind::Mistake) => tc.destructive,
            Kind::Event(EventKind::Interrupt) => tc.success,
            Kind::Event(_) => tc.text_secondary,
            Kind::Memory => tc.success,
        };
        // Without a driver there is nothing to tell apart.
        let plain = machine && !self.driver_seen.get();
        let items: Vec<_> = shown.bars.iter().map(|b| ui::TimelineItem {
            start: b.start,
            end: b.end,
            row: b.row as u32,
            color: if plain && b.kind == Kind::System { tc.accent } else { color(b.kind) },
            height: b.height,
            name: b.name.map_or(ui::Timeline::NONE, |n| n as u32),
        }).collect();
        let rows: Vec<String> = shown.rows.iter().map(|row| match row {
            Row::Thread(cpu) if machine => tf("Processor {}", &[cpu]),
            Row::Thread(id) => match profile.names.get(id) {
                Some(name) if !name.is_empty() => format!("{name}  {id}"),
                _ => tf("Thread {}", &[id]),
            },
            Row::Calls(_) => format!("    {}", t("System Calls")),
            Row::Memory => String::from(t("Memory")),
            Row::Registers => String::from(t("Registers")),
            Row::Interrupts => String::from(t("Interrupts")),
            Row::Messages => String::from(t("Messages")),
            Row::Mistakes => String::from(t("Mistakes")),
        }).collect();
        // Rows and names are lines.
        let clean = |list: &[String]| list.iter().map(|n| n.replace('\n', " ")).collect::<Vec<_>>();
        let (rows, names) = (clean(&rows), clean(&shown.names));
        self.timeline.set_data(
            &items,
            &rows.iter().map(String::as_str).collect::<Vec<_>>(),
            &names.iter().map(String::as_str).collect::<Vec<_>>(),
            profile.length(),
        );
        *self.rows_shown.borrow_mut() = shown;
    }

    /// `ran` tells whether the driver was seen at all. Then it comes first.
    pub fn offer_driver(&self, ran: bool) {
        self.driver_seen.set(ran);
        self.only.set_visible(ran);
        self.drawn.set(false);
        self.set_only_driver(ran);
    }

    pub fn only_driver(&self) -> bool {
        self.only_driver.get()
    }

    pub fn set_only_driver(&self, on: bool) {
        let tc = ui::theme::colors();
        self.only_driver.set(on);
        self.only.set_system_icon("cpu", IconType::Outline, if on { tc.accent } else { tc.text_secondary }, 17);
    }

    fn position(&self, x: i32) -> u32 {
        let width = self.chart.get_size().0.max(1);
        (x.max(0) as u32 * 1000 / width).min(1000)
    }

    pub fn mark_from(&self, x: i32) {
        self.from.set(self.position(x));
    }

    pub fn mark_to(&self, x: i32) {
        let (a, b) = (self.from.get(), self.position(x));
        // A mere click shows everything again.
        let time = |thousandth: u32| self.length.get() * thousandth as u64 / 1000;
        self.marked.set((a.abs_diff(b) > 5).then_some((time(a.min(b)), time(a.max(b)))));
    }

    pub fn unmark(&self) {
        self.marked.set(None);
    }

    /// The chosen part of a recording of this length.
    pub fn part(&self, length: u64) -> (u64, u64) {
        match self.marked.get() {
            Some((from, to)) => (from.min(length), to.min(length)),
            None => (0, u64::MAX),
        }
    }

    pub fn show(&self, profile: &Profile, functions: &[Function], tree: Vec<Node>, places: &Places, part: (u64, u64), machine: bool) {
        let tc = ui::theme::colors();
        self.length.set(profile.length());
        self.stale.set(false);
        self.empty.set_visible(false);
        self.result.set_visible(true);
        self.everything.set_visible(self.marked.get().is_some());
        let length = part.1.min(profile.length()) - part.0;
        let ticks = profile.ticks(part);
        let third = match (profile.drivers.is_empty(), profile.calls.is_empty() && profile.system_ticks((0, u64::MAX)) == profile.ticks((0, u64::MAX))) {
            _ if profile.uses.is_some() => Third::Memory,
            (false, _) => Third::Events,
            (_, true) => Third::None,
            _ => Third::Calls,
        };
        if self.third.replace(third) != third {
            self.views.set_text(&labels(third));
            self.views.set_size(if third == Third::None { 320 } else { 430 }, 26);
            self.views.set_state(0);
        }
        if !self.drawn.replace(true) {
            // A new recording begins with what was asked for.
            if third == Third::Memory {
                self.views.set_state(2);
            }
            self.show_trace(profile, places, machine);
        }
        self.timeline.show(part.0, part.1.min(profile.length()));
        self.select(self.views.get_state());
        self.explain();
        let system = profile.system_ticks(part);
        let mut summary = if let Some(uses) = &profile.uses {
            self.show_sites(uses, places);
            tf("Not freed {}  ·  Most at once {}  ·  Requested {}", &[&size(uses.left), &size(uses.most), &size(uses.bytes())])
        } else if third == Third::None {
            tf("Duration {}  ·  Processor {}", &[&time(length), &time(ticks * 1000)])
        } else if third == Third::Events {
            tf("Duration {}  ·  Processor {}  ·  Driver {}", &[&time(length), &time(ticks * 1000), &time(profile.driver_ticks(part) * 1000)])
        } else {
            tf("Duration {}  ·  Processor {}  ·  System {}", &[&time(length), &time(ticks * 1000), &time(system * 1000)])
        };
        if let Some(most) = profile.memory.iter().map(|m| m.1).max().filter(|_| third != Third::Memory) {
            summary.push_str(&format!("  ·  {} MB", most.div_ceil(1024)));
        }
        if profile.lost > 0 {
            summary.push_str(&format!("  ·  {}", tf("{} not recorded", &[&time(profile.lost * 1000)])));
        }
        self.summary.set_text(&summary);
        self.summary.set_tooltip(&summary);
        self.draw(profile);

        // Shares of what is shown.
        let ticks = if self.only_driver.get() { profile.driver_ticks(part) } else { ticks };
        let share = |value: u64| format!("{:.1}", value as f64 * 100.0 / ticks.max(1) as f64);
        let shown = &functions[..functions.len().min(MOST)];
        let rows = shown.iter().map(|f| {
            [short_name(&f.name), format!("{} ms", f.own), share(f.own), format!("{} ms", f.total), share(f.total), place(&f.file, f.line)]
        });
        fill(&self.functions, rows.collect());
        let colors: Vec<u32> = shown.iter().flat_map(|_| [tc.text, tc.text, tc.text, tc.text, tc.text, tc.text_secondary]).collect();
        self.functions.set_cell_colors(&colors);
        let marks: Vec<ui::Mark> = shown.iter().flat_map(|f| first(heavy(f.own, ticks), 6)).collect();
        self.functions.set_cell_marks(&marks);

        self.whole.set(ticks);
        *self.open.borrow_mut() = hot(&tree);
        *self.nodes.borrow_mut() = tree;
        self.show_tree();
        self.show_events(profile, places, part);

        // One unit in a column, so that sorting works.
        let us = |time: f64| format!("{time:.1} µs");
        let rows = profile.calls.iter().map(|c| {
            let average = c.time as f64 / c.count.max(1) as f64;
            [c.name.clone(), format!("{}", c.count), format!("{:.1} ms", c.time as f64 / 1000.0), us(average), us(c.longest as f64), format!("{} ms", c.ticks)]
        });
        fill(&self.calls, rows.collect());
    }

    fn show_sites(&self, uses: &MemoryUse, places: &Places) {
        let tc = ui::theme::colors();
        let mut sites = uses.sites(places);
        sites.truncate(MOST);
        // One unit in a column, so that sorting works. Nothing small looks like zero.
        let kb = |bytes: u64| match bytes {
            0 => String::from("0 KB"),
            _ => format!("{:.1} KB", (bytes as f64 / 1024.0).max(0.1)),
        };
        let rows = sites.iter().map(|s| {
            [
                narrow(&short_name(&s.function)).into(),
                kb(s.left_bytes),
                format!("{}", s.left_blocks),
                kb(s.bytes),
                format!("{}", s.blocks),
                narrow(&short_name(&s.caller)).into(),
                if s.own { place(&s.file, s.line) } else { String::new() },
            ]
        });
        fill(&self.sites, rows.collect());
        // The libraries keep some memory on purpose.
        let color = |own| if own { tc.text } else { tc.text_secondary };
        let colors: Vec<u32> = sites.iter().flat_map(|s| [color(s.own); 5].into_iter().chain([tc.text_secondary; 2])).collect();
        self.sites.set_cell_colors(&colors);
        let mark = |s: &Site| if s.own { heavy(s.left_bytes, uses.left) } else { ui::Mark::None };
        let marks: Vec<ui::Mark> = sites.iter().flat_map(|s| first(mark(s), 7)).collect();
        self.sites.set_cell_marks(&marks);
        *self.site_places.borrow_mut() = sites.into_iter().map(|s| (s.file, s.line)).collect();
    }

    /// File and line of a place that asks for memory.
    pub fn site_place(&self, row: usize) -> Option<(String, u32)> {
        self.site_places.borrow().get(row).cloned()
    }

    /// The rows of the call tree that are not hidden in a closed one.
    fn show_tree(&self) {
        let tc = ui::theme::colors();
        let (nodes, open) = (self.nodes.borrow(), self.open.borrow());
        let mut rows = Vec::new();
        let mut waiting = sorted(&nodes, (0..nodes.len()).filter(|&i| nodes[i].parent.is_none()).collect());
        while let Some(i) = waiting.pop().filter(|_| rows.len() < MOST) {
            rows.push(i);
            if open.contains(&i) {
                waiting.extend(nodes[i].children.iter().rev());
            }
        }
        let share = |value: u64| format!("{:.1}", value as f64 * 100.0 / self.whole.get().max(1) as f64);
        let texts = rows.iter().map(|&i| {
            let f = &nodes[i].function;
            [short_name(&f.name), format!("{} ms", f.total), share(f.total), format!("{} ms", f.own), place(&f.file, f.line)]
        });
        fill(&self.tree, texts.collect());
        let indents: Vec<u16> = rows.iter().map(|&i| (nodes[i].depth.min(40) * 14) as u16).collect();
        let marks: Vec<u8> = rows
            .iter()
            .map(|&i| if nodes[i].children.is_empty() { 0 } else { 1 + open.contains(&i) as u8 })
            .collect();
        let colors: Vec<u32> = rows
            .iter()
            .flat_map(|_| [tc.text, tc.text, tc.text, tc.text, tc.text_secondary])
            .collect();
        let heavy_ones: Vec<ui::Mark> = rows.iter().flat_map(|&i| first(heavy(nodes[i].function.own, self.whole.get()), 5)).collect();
        self.tree.set_cell_marks(&heavy_ones);
        self.tree.set_row_indents(&indents);
        self.tree.set_disclosure(&marks);
        self.tree.set_cell_colors(&colors);
        drop(open);
        *self.rows.borrow_mut() = rows;
    }

    /// Opens or closes the row whose triangle was used.
    pub fn toggle(&self) {
        let Some(node) = self.tree.take_toggled().and_then(|row| self.rows.borrow().get(row as usize).copied()) else { return };
        if !self.open.borrow_mut().remove(&node) {
            self.open.borrow_mut().insert(node);
        }
        self.show_tree();
    }

    /// File and line of a row in the call tree.
    pub fn tree_place(&self, row: usize) -> Option<(String, u32)> {
        let node = *self.rows.borrow().get(row)?;
        self.nodes.borrow().get(node).map(|n| (n.function.file.clone(), n.function.line))
    }

    /// The same for an event.
    pub fn event_place(&self, row: usize) -> Option<(String, u32)> {
        self.places.borrow().get(row).cloned()
    }

    fn show_events(&self, profile: &Profile, places: &Places, part: (u64, u64)) {
        let tc = ui::theme::colors();
        let mut marks = Vec::new();
        let (mut rows, mut colors, mut found) = (Vec::new(), Vec::new(), Vec::new());
        for event in profile.events.iter().filter(|e| (part.0..part.1).contains(&e.time)).take(MOST_EVENTS) {
            let mut stack = event.stack.iter().filter_map(|a| places.get(a)).flatten();
            let (inner, caller) = (stack.next(), stack.next());
            // Small functions for registers say little without their caller.
            let function = match (inner, caller) {
                (Some(inner), Some(caller)) => format!("{} ← {}", short_name(&inner.function), short_name(&caller.function)),
                (Some(inner), None) => short_name(&inner.function),
                _ => String::new(),
            };
            let name = event_name(event.kind);
            let color = match event.kind {
                EventKind::Read | EventKind::Write => tc.text,
                EventKind::Interrupt => tc.accent,
                EventKind::Message => tc.text_secondary,
                EventKind::Mistake => tc.text,
            };
            let mark = if event.kind == EventKind::Mistake { ui::Mark::Warning } else { ui::Mark::None };
            marks.extend([ui::Mark::None, mark, ui::Mark::None, ui::Mark::None, ui::Mark::None, ui::Mark::None]);
            let details = match event.kind {
                EventKind::Interrupt if event.text == "off" => t("Lost, because the driver has not switched interrupts on"),
                _ => &event.text,
            };
            let (file, line) = inner.map_or((String::new(), 0), |p| (p.file.clone(), p.line));
            rows.push([
                format!("{} ms", event.time / 1000),
                String::from(name),
                // The grid uses control characters to separate cells.
                details.chars().filter(|c| !c.is_control()).collect(),
                format!("{}", event.count),
                function,
                place(&file, line),
            ]);
            colors.extend([tc.text_secondary, color, tc.text, tc.text_secondary, tc.text, tc.text_secondary]);
            found.push((file, line));
        }
        fill(&self.events, rows);
        self.events.set_cell_colors(&colors);
        self.events.set_cell_marks(&marks);
        *self.places.borrow_mut() = found;
    }

    /// Bars for used processors, a line for the memory.
    fn draw(&self, profile: &Profile) {
        let tc = ui::theme::colors();
        let canvas = &self.chart;
        canvas.clear(tc.sidebar_bg);
        let column = |time: u64| (time * WIDTH as u64 / profile.length()) as i32;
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

fn labels(third: Third) -> String {
    let mut names = alloc::vec![t("Functions"), t("Call Tree")];
    match third {
        Third::None => {}
        Third::Memory => names.push(t("Memory Use")),
        Third::Calls => names.push(t("System Calls")),
        Third::Events => names.push(t("Events")),
    }
    names.push(t("Timeline"));
    names.join("|")
}

fn event_name(kind: EventKind) -> &'static str {
    match kind {
        EventKind::Read => t("Register read"),
        EventKind::Write => t("Register written"),
        EventKind::Interrupt => t("Interrupt"),
        EventKind::Message => t("Message"),
        EventKind::Mistake => t("Mistake"),
    }
}

fn place(file: &str, line: u32) -> String {
    match line {
        0 => String::new(),
        line => format!("{}:{line}", path::basename(file)),
    }
}

/// The cheapest first, so that the most expensive is taken first.
fn sorted(nodes: &[Node], mut list: Vec<usize>) -> Vec<usize> {
    list.sort_by_key(|&i| nodes[i].function.total);
    list
}

/// Opens the way to where most of the time went.
fn hot(nodes: &[Node]) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    let mut at = sorted(nodes, (0..nodes.len()).filter(|&i| nodes[i].parent.is_none()).collect()).last().copied();
    while let Some(i) = at.filter(|&i| !nodes[i].children.is_empty()) {
        out.insert(i);
        // The children are sorted already.
        at = nodes[i].children.first().copied().filter(|&c| nodes[c].function.total * 2 >= nodes[i].function.total);
    }
    out
}

/// Bytes in a unit that is easy to read.
fn size(bytes: u64) -> String {
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1048575 => format!("{:.1} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1048576.0),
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

/// What is worth a look stands out: a tenth of the whole time or more.
fn heavy(own: u64, whole: u64) -> ui::Mark {
    if own * 10 >= whole.max(1) { ui::Mark::Warning } else { ui::Mark::None }
}

/// The marks of a row with this one before the first text.
fn first(mark: ui::Mark, columns: usize) -> impl Iterator<Item = ui::Mark> {
    core::iter::once(mark).chain(core::iter::repeat(ui::Mark::None).take(columns - 1))
}
