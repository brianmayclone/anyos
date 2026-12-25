//! The list of machines on the left, as in the Finder.
use crate::{app, look::*, model::Machine};
use anyos_std::{i18n::t, String, Vec};
use libanyui_client::{self as ui, theme::colors, Widget};

pub const WIDTH: u32 = 232;
const ROW_H: u32 = 48;

struct Row {
    item: ui::View,
    state: ui::Label,
}

pub struct Sidebar {
    pub root: ui::View,
    list: ui::View,
    empty: ui::Label,
    rows: Vec<Row>,
    shown: Vec<(String, String)>,
    pub add: ui::Button,
}

/// The accent as a quiet tint, as in Settings.
fn selection() -> u32 {
    let tc = colors();
    let mix = |s: u32| (((tc.sidebar_bg >> s & 255) * 3 + (tc.accent >> s & 255)) / 4) << s;
    0xFF000000 | mix(16) | mix(8) | mix(0)
}

impl Sidebar {
    pub fn new(win: &ui::Container) -> Self {
        let tc = colors();
        let root = ui::View::new();
        root.set_dock(ui::DOCK_LEFT);
        root.set_size(WIDTH, 560);
        root.set_color(tc.sidebar_bg);

        let head = ui::View::new();
        head.set_dock(ui::DOCK_TOP);
        head.set_size(WIDTH, 52);
        head.set_color(tc.sidebar_bg);
        label(&head, 16, 14, WIDTH - 32, t("Machines"), 18, tc.text);
        root.add(&head);

        let foot = ui::View::new();
        foot.set_dock(ui::DOCK_BOTTOM);
        foot.set_size(WIDTH, 56);
        foot.set_color(tc.sidebar_bg);
        let add = ui::Button::new(t("New machine…"));
        attach(&foot, &add, 12, 13, WIDTH - 24, 30);
        add.on_click(|_| app().new_machine());
        root.add(&foot);

        let scroll = ui::ScrollView::new();
        scroll.set_dock(ui::DOCK_FILL);
        scroll.set_color(tc.sidebar_bg);
        let list = ui::View::new();
        list.set_dock(ui::DOCK_TOP);
        list.set_auto_size(true);
        list.set_color(tc.sidebar_bg);
        let empty = ui::Label::new(t("No machines yet"));
        empty.set_dock(ui::DOCK_TOP);
        empty.set_size(WIDTH, 24);
        empty.set_margin(16, 4, 8, 0);
        empty.set_font_size(13);
        empty.set_text_color(tc.text_secondary);
        list.add(&empty);
        scroll.add(&list);
        root.add(&scroll);
        win.add(&root);
        Self {
            root,
            list,
            empty,
            rows: Vec::new(),
            shown: Vec::new(),
            add,
        }
    }

    fn row(&self, index: usize, vm: &Machine) -> Row {
        let tc = colors();
        let item = ui::View::new();
        item.set_dock(ui::DOCK_TOP);
        item.set_size(WIDTH, ROW_H);
        // The scroll bar takes the rest of the right margin.
        item.set_margin(8, 1, 0, 1);
        item.set_style(ui::STYLE_RADIUS, 8);
        let picture = ui::ImageView::new(30, 30);
        attach(&item, &picture, 8, 9, 30, 30);
        system_picture(picture, system_of(vm), 30);
        let width = WIDTH - 72;
        let name = label(&item, 48, 7, width, "", 13, tc.text);
        fit_text(name, &vm.name, 0, 13);
        let state = label(&item, 48, 25, width, "", 11, tc.text_secondary);
        let hit = ui::Label::new("");
        attach(&item, &hit, 0, 0, WIDTH - 16, ROW_H);
        hit.on_click(move |_| app().select(index));
        self.list.add(&item);
        Row { item, state }
    }

    /// Rows stay in place while only their state changes, so nothing flickers.
    pub fn update(&mut self, vms: &[Machine], selected: Option<usize>, running: Option<&str>) {
        let current = |(a, b): (&(String, String), &Machine)| a.0 == b.name && a.1 == b.system;
        if self.shown.len() != vms.len() || !self.shown.iter().zip(vms).all(current) {
            for row in self.rows.drain(..) {
                row.item.remove();
            }
            self.rows = vms.iter().enumerate().map(|(i, vm)| self.row(i, vm)).collect();
            self.shown = vms.iter().map(|vm| (vm.name.clone(), vm.system.clone())).collect();
        }
        for (i, (row, vm)) in self.rows.iter().zip(vms).enumerate() {
            row.state.set_text(t(if running == Some(vm.name.as_str()) {
                "Running"
            } else {
                "Off"
            }));
            row.item.set_color(if selected == Some(i) { selection() } else { 0 });
        }
        self.empty.set_visible(vms.is_empty());
    }
}
