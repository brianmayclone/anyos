//! One machine: its state, what it consists of and what can be done with it.
use crate::{app, look::*, model::*};
use anyos_std::{format, i18n::t, String};
use libanyui_client::{self as ui, form, theme::colors, Widget};

pub struct Overview {
    pub root: ui::View,
    picture: ui::ImageView,
    drawn: core::cell::Cell<&'static str>,
    title: ui::Label,
    state: ui::StatusIndicator,
    pub start: ui::Button,
    settings: ui::Button,
    remove: ui::Button,
    details: ui::Button,
    install: (ui::Label, ui::Card),
    install_text: ui::Label,
    system: ui::Label,
    memory: ui::Label,
    cpus: ui::Label,
    disks: [(ui::View, ui::Label); 3],
    medium: (ui::View, ui::Label),
    network: (ui::View, ui::Label),
}

/// Everything around a machine that is not part of its profile.
pub struct State<'a> {
    pub running: bool,
    pub stopping: bool,
    /// Another machine or the hardware test occupies AVM.
    pub busy: bool,
    pub usable: bool,
    pub notice: Option<(ui::Mark, &'a str)>,
    pub has_log: bool,
}

impl Overview {
    pub fn new(parent: &ui::Container) -> Self {
        let tc = colors();
        let root = page(parent);

        let head = ui::View::new();
        head.set_dock(ui::DOCK_TOP);
        head.set_size(600, 104);
        head.set_color(tc.window_bg);
        let picture = ui::ImageView::new(64, 64);
        attach(&head, &picture, 26, 20, 64, 64);
        let buttons = ui::View::new();
        buttons.set_dock(ui::DOCK_RIGHT);
        buttons.set_size(256, 104);
        buttons.set_margin(0, 0, 20, 0);
        let start = form::action(&buttons, t("Start"), 112, ui::DOCK_RIGHT);
        let settings = form::action(&buttons, t("Settings…"), 128, ui::DOCK_RIGHT);
        for button in [&start, &settings] {
            button.set_margin(4, 23, 4, 51);
        }
        start.on_click(|_| app().start_or_open());
        settings.on_click(|_| app().edit());
        head.add(&buttons);
        let names = ui::View::new();
        names.set_dock(ui::DOCK_FILL);
        names.set_margin(104, 0, 0, 0);
        let title = label(&names, 0, 25, 300, "", 21, tc.text);
        let state = ui::StatusIndicator::new("");
        state.set_text_color(tc.text);
        head.add(&names);
        // Below the buttons, a message needs the whole width.
        attach(&head, &state, 105, 59, 560, 20);
        root.add(&head);

        let bar = form::footer(&root);
        let remove = form::action(&bar, t("Remove…"), 142, ui::DOCK_LEFT);
        remove.set_mark(ui::Mark::Delete);
        remove.on_click(|_| app().confirm_remove());
        let details = form::action(&bar, t("Show details"), 140, ui::DOCK_RIGHT);
        details.on_click(|_| app().show_log());

        let body = form::page(&root);
        let install = form::section(&body, t("Installation"));
        let row = ui::View::new();
        row.set_dock(ui::DOCK_TOP);
        row.set_size(400, 66);
        row.set_margin(16, 0, 16, 0);
        let eject = line_button(&row, t("Eject"), 112, || app().eject());
        eject.set_margin(8, 19, 0, 19);
        let install_text = ui::Label::new("");
        install_text.set_dock(ui::DOCK_FILL);
        install_text.set_margin(0, 14, 8, 8);
        install_text.set_font_size(13);
        install_text.set_text_color(tc.text);
        row.add(&install_text);
        install.1.add(&row);

        let (_, card) = form::section(&body, t("Machine"));
        let (_, system) = value_line(&card, t("System"), false);
        let (_, memory) = value_line(&card, t("Memory"), false);
        let (_, cpus) = value_line(&card, t("Processors"), true);
        let (_, card) = form::section(&body, t("Drives and network"));
        let disks = core::array::from_fn(|i| value_line(&card, t(DISK_NAMES[i]), false));
        let medium = value_line(&card, t("Installation medium"), false);
        let network = value_line(&card, t("Network"), true);
        Self {
            root,
            picture,
            drawn: core::cell::Cell::new(""),
            title,
            state,
            start,
            settings,
            remove,
            details,
            install,
            install_text,
            system,
            memory,
            cpus,
            disks,
            medium,
            network,
        }
    }

    pub fn update(&self, vm: &Machine, s: &State) {
        let system = system_of(vm);
        if self.drawn.replace(system.id) != system.id {
            system_picture(self.picture, system, 64);
        }
        fit_text(self.title, &vm.name, 1, 21);
        match s.notice {
            _ if s.stopping => self.state.set(ui::Mark::None, t("Turning off…")),
            _ if s.running => self.state.set(ui::Mark::Success, t("Running")),
            Some((mark, text)) => self.state.set(mark, t(text)),
            None if s.busy => self.state.set(ui::Mark::Info, t("Another machine is running")),
            None => self.state.set(ui::Mark::None, t("Off")),
        }
        self.start.set_text(t(if s.running { "Open" } else { "Start" }));
        let ready = s.running || s.usable && !s.busy;
        self.start.set_enabled(ready);
        if ready {
            form::primary(&self.start);
        } else {
            self.start.set_color(colors().control_bg);
            self.start.set_text_color(colors().text_disabled);
        }
        self.settings.set_enabled(!s.running);
        self.remove.set_enabled(!s.running);
        self.details.set_visible(s.has_log && !s.running);

        let installing = vm.can_eject_and_boot() && !s.running;
        self.install.0.set_visible(installing);
        self.install.1.set_visible(installing);
        self.install_text.set_text(t(if vm.iso_first {
            "The machine starts from the installation medium.\nWhen the system is installed, eject it."
        } else {
            "The installation medium is still inserted.\nEject it if the system is installed."
        }));
        self.system.set_text(t(system.name));
        self.memory.set_text(&memory_text(vm.ram));
        self.cpus.set_text(&cpu_text(vm.cpus));
        for ((row, text), path) in self.disks.iter().zip([&vm.disk, &vm.disk2, &vm.disk3]) {
            row.set_visible(!path.is_empty());
            text.set_text(&disk_text(path));
            text.set_tooltip(path);
        }
        self.medium.0.set_visible(!vm.medium.is_empty());
        self.medium.1.set_text(file_name(&vm.medium));
        self.medium.1.set_tooltip(&vm.medium);
        self.network.0.set_visible(vm.source != Source::Kernel);
        self.network.1.set_text(t(match vm.nics {
            [0, 0] => "Not connected",
            [1, _] | [_, 1] => "Internet through this computer",
            _ => "Only other machines",
        }));
    }
}

pub const DISK_NAMES: [&str; 3] = ["Disk", "Second disk", "Third disk"];

/// Name, capacity and used space, as far as the file tells them.
fn disk_text(path: &str) -> String {
    let name = path
        .strip_suffix("/Disk.avmdisk")
        .map_or(file_name(path), file_name)
        .trim_end_matches(".avm");
    match crate::io::disk_size(path) {
        // A plain image does not tell what is in it.
        Some((capacity, used)) if used >= capacity => {
            format!("{}  ·  {}", name, size_text(capacity))
        }
        Some((capacity, used)) if used <= 512 => {
            format!("{}  ·  {}  ·  {}", name, size_text(capacity), t("Empty"))
        }
        Some((capacity, used)) => format!(
            "{}  ·  {}  ·  {} {}",
            name,
            size_text(capacity),
            size_text(used),
            t("used")
        ),
        None if path.is_empty() => String::new(),
        None => format!("{}  ·  {}", name, t("File not found")),
    }
}
