//! Creates a machine: first the system, then the few things that matter.
use crate::{app, io, look::*, model::*, App, Page};
use anyos_std::{fs, format, i18n::t, String};
use libanyui_client::{self as ui, form, theme::colors, Widget};
use libavm::systems::{System, SYSTEMS};

/// Entries of the list of disk sizes that are not a size.
const NO_DISK: u32 = 0;
const EXISTING: u32 = u32::MAX;

pub struct Assistant {
    pub choose: ui::View,
    /// First system of the list, for the keyboard.
    pub first: ui::PlainButton,
    pub root: ui::View,
    scroll: ui::ScrollView,
    picture: ui::ImageView,
    title: ui::Label,
    note: ui::Label,
    system: &'static System,
    pub name: ui::TextField,
    medium_card: (ui::Label, ui::Card),
    pub medium: ui::TextField,
    download: (ui::View, ui::Label),
    memory: Choice,
    cpus: Choice,
    disk: Choice,
    existing: (ui::View, ui::TextField),
    folder: (ui::View, ui::TextField),
    pub status: ui::Label,
}

impl Assistant {
    pub fn new(parent: &ui::Container) -> Self {
        let choose = page(parent);
        let first = Self::systems(&choose);

        let tc = colors();
        let root = page(parent);
        let head = ui::View::new();
        head.set_dock(ui::DOCK_TOP);
        head.set_size(600, 84);
        head.set_color(tc.window_bg);
        let picture = ui::ImageView::new(48, 48);
        attach(&head, &picture, 26, 18, 48, 48);
        let title = label(&head, 90, 18, 500, "", 20, tc.text);
        let note = label(&head, 90, 47, 500, "", 13, tc.text_secondary);
        root.add(&head);

        let bar = form::footer(&root);
        let create = form::action(&bar, t("Create"), 112, ui::DOCK_RIGHT);
        form::primary(&create);
        create.on_click(|_| app().create());
        let back = form::action(&bar, t("Back"), 100, ui::DOCK_RIGHT);
        back.on_click(|_| app().show(Page::Choose));
        let status = form::status(&bar);

        let (scroll, body) = form::scroll_page(&root);
        let (_, card) = form::section(&body, t("General"));
        let name = form::field(&card, t("Name"), "", true);
        name.set_max_length(64);

        let medium_card = form::section(&body, t("Installation medium"));
        let (_, medium) = path_line(
            &medium_card.1,
            t("File"),
            t("Choose an .iso file"),
            false,
            |row, field| {
                line_button(row, t("Choose…"), 104, choose_file(field, || {}));
            },
        );
        let row = form::line(&medium_card.1, t("From the manufacturer"), true);
        line_button(&row, t("Download…"), 128, || app().download_page());
        let size = ui::Label::new("");
        size.set_dock(ui::DOCK_FILL);
        size.set_margin(170, 14, 0, 8);
        size.set_font_size(13);
        size.set_text_color(tc.text_secondary);
        row.add(&size);

        let (_, card) = form::section(&body, t("Performance"));
        let memory = Choice::new(&card, t("Memory"), false);
        let cpus = Choice::new(&card, t("Processors"), true);

        let (_, card) = form::section(&body, t("Disk"));
        let disk = Choice::new(&card, t("Size"), false);
        disk.control.on_selection_changed(|_| app().assistant.show_disk());
        let existing = path_line(&card, t("File"), t("Choose a disk image"), true, |row, field| {
            line_button(row, t("Choose…"), 104, choose_file(field, || {}));
        });
        let folder = path_line(&card, t("Save in"), "", true, |row, field| {
            line_button(row, t("Choose…"), 104, choose_folder(field, || {}));
        });
        form::note(&body, t("The file grows only as the machine stores data."));
        Self {
            choose,
            first,
            root,
            scroll,
            picture,
            title,
            note,
            system: &SYSTEMS[0],
            name,
            medium_card,
            medium,
            download: (row, size),
            memory,
            cpus,
            disk,
            existing,
            folder,
            status,
        }
    }

    fn systems(root: &ui::View) -> ui::PlainButton {
        let tc = colors();
        heading(
            root,
            t("New machine"),
            t("Which system do you want to use in it?"),
        );
        let bar = form::footer(root);
        let cancel = form::action(&bar, t("Cancel"), 112, ui::DOCK_RIGHT);
        cancel.on_click(|_| app().library());
        let body = form::page(root);
        let card = ui::Card::new();
        card.set_dock(ui::DOCK_TOP);
        card.set_size(400, 0);
        card.set_margin(24, 6, 24, 16);
        card.set_auto_size(true);
        let mut first = None;
        for (i, system) in SYSTEMS.iter().enumerate() {
            let row = ui::View::new();
            row.set_dock(ui::DOCK_TOP);
            row.set_size(400, 60);
            if i + 1 < SYSTEMS.len() {
                let rule = ui::Divider::new();
                rule.set_dock(ui::DOCK_BOTTOM);
                rule.set_size(400, 1);
                rule.set_margin(68, 0, 0, 0);
                row.add(&rule);
            }
            let picture = ui::ImageView::new(36, 36);
            attach(&row, &picture, 16, 11, 36, 36);
            system_picture(picture, system, 36);
            label(&row, 68, 10, 420, t(system.name), 14, tc.text);
            label(&row, 68, 31, 420, t(system.note), 12, tc.text_secondary);
            let arrow = ui::ImageView::new(16, 16);
            arrow.set_dock(ui::DOCK_RIGHT);
            arrow.set_size(16, 16);
            arrow.set_margin(0, 21, 16, 21);
            symbol(arrow, "chevron-right", tc.text_secondary, 16);
            row.add(&arrow);
            // One target for mouse and keyboard over the whole line.
            let hit = ui::PlainButton::new("");
            hit.set_position(0, 0);
            hit.set_size(400, 59);
            hit.set_anchor(ui::ANCHOR_LEFT | ui::ANCHOR_TOP | ui::ANCHOR_RIGHT);
            hit.set_tooltip(t(system.name));
            hit.on_click(move |_| app().choose_system(&SYSTEMS[i]));
            row.add(&hit);
            first.get_or_insert(hit);
            card.add(&row);
        }
        body.add(&card);
        first.unwrap()
    }

    fn direct(&self) -> bool {
        self.system.id == "linux-kernel"
    }

    fn fill(&mut self, system: &'static System, existing: &[Machine], computer: u32) {
        self.system = system;
        self.scroll.set_scroll_offsets(0, 0);
        system_picture(self.picture, system, 48);
        self.title.set_text(t(system.name));
        self.note.set_text(t(system.note));
        self.name.set_text(&Machine::free_name(t(system.name), existing));
        self.medium.set_text("");
        let direct = self.direct();
        self.medium_card.0.set_text(t(if direct {
            "Linux kernel"
        } else {
            "Installation medium"
        }));
        self.medium.set_placeholder(if direct {
            "vmlinuz"
        } else {
            t("Choose an .iso file")
        });
        self.download.0.set_visible(system.medium.is_some());
        if let Some(medium) = system.medium {
            self.download
                .1
                .set_text(&format!("{}  ·  {}", file_name(medium.path), size_text(medium.size)));
        }
        self.memory.fill(ram_choices(computer), system.memory, memory_text);
        self.cpus.fill(&CPUS, system.cpus, cpu_text);
        let mut sizes = anyos_std::Vec::from(DISKS);
        if direct {
            sizes.insert(0, NO_DISK);
        }
        sizes.push(EXISTING);
        self.disk.fill(&sizes, system.disk, |v| match v {
            NO_DISK => String::from(t("No disk")),
            EXISTING => String::from(t("Existing file…")),
            gib => format!("{} GB", gib),
        });
        self.existing.1.set_text("");
        self.folder.1.set_text(&io::machine_folder());
        self.status.set_text("");
        self.show_disk();
    }

    fn show_disk(&self) {
        let size = self.disk.get();
        self.existing.0.set_visible(size == EXISTING);
        self.folder.0.set_visible(size != EXISTING && size != NO_DISK);
    }

    fn machine(&self) -> Machine {
        let source = match self.system.id {
            "linux-kernel" => Source::Kernel,
            _ => Source::CustomIso,
        };
        let medium = value(self.medium);
        Machine {
            source,
            system: String::from(self.system.id),
            name: value(self.name),
            iso_first: source != Source::Kernel && !medium.is_empty(),
            uefi: self.system.uefi,
            // A system on an existing disk may not have the driver at its start.
            fast_devices: source != Source::Kernel
                && self.disk.get() != EXISTING
                && self.system.family.fast_devices(),
            clipboard: source != Source::Kernel && self.system.family.virtio_graphics(),
            acceleration: false,
            microphone: false,
            volume: 100,
            medium,
            ram: self.memory.get(),
            cpus: self.cpus.get(),
            disk: if self.disk.get() == EXISTING {
                value(self.existing.1)
            } else {
                String::new()
            },
            ..Machine::new()
        }
    }
}

impl App {
    pub fn new_machine(&mut self) {
        if !self.available {
            return;
        }
        if self.vms.len() >= MAX_MACHINES {
            return self.error("You have reached the limit of 32 machines.");
        }
        self.show(Page::Choose);
    }

    fn choose_system(&mut self, system: &'static System) {
        self.assistant.fill(system, &self.vms, self.computer);
        self.show(Page::Create);
    }

    pub fn chosen_system(&self) -> &'static System {
        self.assistant.system
    }

    /// Checks everything before a file for the disk is created.
    fn create(&mut self) {
        let mut vm = self.assistant.machine();
        let size = self.assistant.disk.get();
        let new_disk = size != NO_DISK && size != EXISTING;
        if self.vms.iter().any(|m| m.name.eq_ignore_ascii_case(&vm.name)) {
            return self.error("A machine already has this name.");
        }
        if vm.medium.is_empty() && (new_disk || vm.source == Source::Kernel) {
            return self.error(if vm.source == Source::Kernel {
                "Choose a Linux kernel."
            } else {
                "Choose the installation medium first."
            });
        }
        let folder = value(self.assistant.folder.1);
        if new_disk {
            // Stands for the file until the rest of the profile is correct.
            vm.disk = String::from("/new/Disk.avmdisk");
        }
        if let Err(e) = vm.validate() {
            return self.error(e);
        }
        if !vm.medium.is_empty() && fs::stat(&vm.medium, &mut [0; 7]) != 0 {
            return self.error("The installation medium does not exist.");
        }
        if new_disk {
            if folder == io::machine_folder() {
                // Fails if the folder exists. The new disk reports real errors.
                fs::mkdir(&folder);
            }
            match io::create_disk(&folder, &vm.name, size) {
                Ok(path) => vm.disk = path,
                Err(e) => return self.error(e),
            }
        }
        let index = self.vms.len();
        let mut changed = self.vms.clone();
        changed.push(vm);
        if self.persist(changed) {
            self.selected = Some(index);
            self.library();
        }
    }
}
