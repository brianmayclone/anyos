//! Settings of an existing machine in the groups people look for.
use crate::{app, io, look::*, model::*, overview::DISK_NAMES, App, Page};
use anyos_std::{format, i18n::{t, t_items}, String};
use libanyui_client::{self as ui, form, theme::colors, Widget};

pub struct Settings {
    pub root: ui::View,
    scroll: ui::ScrollView,
    title: ui::Label,
    pub name: ui::TextField,
    memory: Choice,
    cpus: Choice,
    disks: [ui::TextField; 3],
    /// Disconnect, New… and Choose… of each disk.
    disk_buttons: [[ui::Button; 3]; 3],
    medium: ui::TextField,
    eject: ui::Button,
    medium_caption: ui::Label,
    order: (ui::View, ui::Toggle),
    uefi: (ui::View, ui::Toggle, ui::Label),
    secure: (ui::View, ui::Toggle),
    virtio: (ui::View, ui::Toggle),
    graphics: (ui::Label, ui::Card, ui::Label),
    acceleration: ui::Toggle,
    clipboard: (ui::View, ui::Toggle),
    sound: (ui::Label, ui::Card, ui::Label),
    volume: (ui::Slider, ui::Label),
    microphone: ui::Toggle,
    network: (ui::Label, ui::Card),
    nics: [ui::DropDown; 2],
    kernel: (ui::Label, ui::Card),
    initrd: ui::TextField,
    append: ui::TextField,
    pub status: ui::Label,
}

/// Creates a further disk for a machine.
pub struct NewDisk {
    pub root: ui::View,
    pub name: ui::TextField,
    folder: ui::TextField,
    size: Choice,
    pub status: ui::Label,
    slot: usize,
}

impl Settings {
    pub fn new(parent: &ui::Container) -> Self {
        let root = page(parent);
        let (title, _) = heading(&root, "", t("Changes apply the next time the machine starts."));
        let bar = form::footer(&root);
        let save = form::action(&bar, t("Save"), 112, ui::DOCK_RIGHT);
        form::primary(&save);
        save.on_click(|_| app().save());
        let cancel = form::action(&bar, t("Cancel"), 112, ui::DOCK_RIGHT);
        cancel.on_click(|_| app().library());
        let status = form::status(&bar);
        let (scroll, body) = form::scroll_page(&root);

        let switch = |card: &ui::Card, text: &str, last: bool| {
            let row = form::line(card, "", last);
            let toggle = ui::Toggle::new(false);
            toggle.set_dock(ui::DOCK_RIGHT);
            toggle.set_size(40, 24);
            toggle.set_margin(8, 10, 0, 11);
            label(&row, 0, 14, 340, text, 13, colors().text).set_size(340, 20);
            row.add(&toggle);
            (row, toggle)
        };
        let (_, card) = form::section(&body, t("General"));
        let name = form::field(&card, t("Name"), "", false);
        name.set_max_length(64);
        let clipboard = switch(&card, t("Share the clipboard"), true);
        form::note(&body, t("Copied text goes both ways. Linux needs spice-vdagent for this, Windows the SPICE guest tools."));

        let (_, card) = form::section(&body, t("Performance"));
        let memory = Choice::new(&card, t("Memory"), false);
        let cpus = Choice::new(&card, t("Processors"), false);

        let virtio = switch(&card, t("Fast disks and network for Linux"), true);
        form::note(&body, t("Windows has no drivers for them and does not start."));

        let (caption, card) = form::section(&body, t("Graphics"));
        let (_, acceleration) = switch(&card, t("3D acceleration for Linux"), true);
        let note = form::note(&body, t("Programs in the machine can draw with Vulkan."));
        let graphics = (caption, card, note);

        let (_, card) = form::section(&body, t("Disks"));
        let mut disk_buttons = anyos_std::Vec::new();
        let disks = core::array::from_fn(|i| {
            path_line(&card, t(DISK_NAMES[i]), t("None"), i == 2, |row, field| {
                disk_buttons.push([
                    line_button(row, t("Disconnect"), 104, move || {
                        field.set_text("");
                        app().settings.show_buttons();
                    }),
                    line_button(row, t("New…"), 80, move || app().new_disk_page(i)),
                    line_button(
                        row,
                        t("Choose…"),
                        96,
                        choose_file(field, || app().settings.show_buttons()),
                    ),
                ]);
            })
            .1
        });
        form::note(&body, t("Disconnecting a disk keeps its file."));

        let (medium_caption, card) = form::section(&body, t("Installation medium"));
        let mut eject = None;
        let (_, medium) = path_line(&card, t("File"), t("None"), false, |row, field| {
            eject = Some(line_button(row, t("Eject"), 104, move || {
                field.set_text("");
                app().settings.show_buttons();
            }));
            line_button(
                row,
                t("Choose…"),
                96,
                choose_file(field, || app().settings.show_buttons()),
            );
        });
        medium.on_text_changed(|_| app().settings.show_buttons());
        let order = switch(&card, t("Start from the installation medium"), false);
        let (row, toggle) = switch(&card, t("Start with UEFI"), false);
        toggle.on_checked_changed(|_| app().settings.show_buttons());
        let secure = switch(&card, t("Secure Boot and security chip (TPM 2.0)"), true);
        let note = form::note(&body, t("Windows 11 needs both. Choose them before the installation, an installed system does not start after a change."));
        let uefi = (row, toggle, note);

        let network = form::section(&body, t("Network"));
        let nics = core::array::from_fn(|i| {
            let list = ui::DropDown::new(&t_items(
                "Not connected|Internet through this computer|Machine network 1|Machine network 2",
            ));
            list.set_dock(ui::DOCK_RIGHT);
            list.set_size(260, 28);
            list.set_margin(8, 8, 0, 8);
            let title = if i == 0 { "First adapter" } else { "Second adapter" };
            form::line(&network.1, t(title), i == 1).add(&list);
            list
        });

        let (caption, card) = form::section(&body, t("Sound"));
        let row = form::line(&card, t("Volume"), false);
        let percent = ui::Label::new("");
        percent.set_dock(ui::DOCK_RIGHT);
        percent.set_size(52, 20);
        percent.set_margin(12, 14, 0, 11);
        percent.set_text_color(colors().text_secondary);
        row.add(&percent);
        let slider = ui::Slider::new(100);
        slider.set_dock(ui::DOCK_RIGHT);
        slider.set_size(196, 24);
        slider.set_margin(8, 10, 0, 11);
        slider.on_value_changed(move |e| percent.set_text(&format!("{} %", e.value.min(100))));
        row.add(&slider);
        let volume = (slider, percent);
        let (_, microphone) = switch(&card, t("Microphone"), true);
        let note = form::note(&body, t("anyOS asks you when the machine records."));
        let sound = (caption, card, note);

        let kernel = form::section(&body, t("Linux kernel"));
        let (_, initrd) = path_line(
            &kernel.1,
            t("Initial RAM disk"),
            t("None"),
            false,
            |row, field| {
                line_button(row, t("Choose…"), 96, choose_file(field, || {}));
            },
        );
        let append = form::field(&kernel.1, t("Arguments"), t("None"), true);
        append.set_max_length(192);
        Self {
            root,
            scroll,
            title,
            name,
            memory,
            cpus,
            disks,
            disk_buttons: core::array::from_fn(|i| disk_buttons[i]),
            medium,
            eject: eject.unwrap(),
            medium_caption,
            order,
            uefi,
            secure,
            virtio,
            graphics,
            acceleration,
            clipboard,
            sound,
            volume,
            microphone,
            network,
            nics,
            kernel,
            initrd,
            append,
            status,
        }
    }

    /// Only buttons that do something, so that the paths have room.
    fn show_buttons(&self) {
        for (field, [disconnect, new, choose]) in self.disks.iter().zip(&self.disk_buttons) {
            let attached = !value(*field).is_empty();
            disconnect.set_visible(attached);
            new.set_visible(!attached);
            choose.set_visible(!attached);
        }
        let attached = !value(self.medium).is_empty();
        self.eject.set_visible(attached);
        self.order.1.set_enabled(attached);
        if !attached {
            self.order.1.set_state(0);
        }
        let uefi = self.uefi.1.get_state() != 0;
        self.secure.1.set_enabled(uefi);
        if !uefi {
            self.secure.1.set_state(0);
        }
    }

    fn fill(&mut self, vm: &Machine, computer: u32) {
        self.scroll.set_scroll_offsets(0, 0);
        fit_text(self.title, &format!("{}  ·  {}", vm.name, t("Settings")), 1, 20);
        self.name.set_text(&vm.name);
        self.memory.fill(ram_choices(computer), vm.ram, memory_text);
        self.cpus.fill(&CPUS, vm.cpus, cpu_text);
        for (field, path) in self.disks.iter().zip([&vm.disk, &vm.disk2, &vm.disk3]) {
            field.set_text(path);
        }
        let direct = vm.source == Source::Kernel;
        self.medium.set_text(&vm.medium);
        self.medium_caption
            .set_text(t(if direct { "Linux kernel" } else { "Installation medium" }));
        self.order.0.set_visible(!direct);
        self.order.1.set_state(vm.iso_first as u32);
        self.uefi.0.set_visible(!direct);
        self.uefi.2.set_visible(!direct);
        self.uefi.1.set_state(vm.uefi as u32);
        self.secure.0.set_visible(!direct);
        self.secure.1.set_state(vm.secure as u32);
        self.virtio.0.set_visible(!direct);
        let virtio_graphics = !direct && crate::systems::by_id(&vm.system).family.virtio_graphics();
        self.graphics.0.set_visible(virtio_graphics);
        self.graphics.1.set_visible(virtio_graphics);
        self.graphics.2.set_visible(virtio_graphics);
        self.acceleration.set_state(vm.acceleration as u32);
        self.clipboard.0.set_visible(!direct);
        self.virtio.1.set_state(vm.fast_devices as u32);
        self.clipboard.1.set_state(vm.clipboard as u32);
        self.sound.0.set_visible(!direct);
        self.sound.1.set_visible(!direct);
        self.sound.2.set_visible(!direct);
        self.volume.0.set_state(vm.volume.into());
        self.volume.1.set_text(&format!("{} %", vm.volume));
        self.microphone.set_state(vm.microphone as u32);
        self.show_buttons();
        self.network.0.set_visible(!direct);
        self.network.1.set_visible(!direct);
        for (list, mode) in self.nics.iter().zip(vm.nics) {
            list.set_selected_index(mode as u32);
        }
        self.kernel.0.set_visible(direct);
        self.kernel.1.set_visible(direct);
        self.initrd.set_text(&vm.initrd);
        self.append.set_text(&vm.append);
        self.status.set_text("");
    }

    fn read(&self, old: &Machine) -> Machine {
        Machine {
            source: old.source,
            system: old.system.clone(),
            name: value(self.name),
            medium: value(self.medium),
            initrd: value(self.initrd),
            append: value(self.append),
            disk: value(self.disks[0]),
            disk2: value(self.disks[1]),
            disk3: value(self.disks[2]),
            nics: core::array::from_fn(|i| self.nics[i].selected_index() as u8),
            ram: self.memory.get(),
            cpus: self.cpus.get(),
            iso_first: old.source != Source::Kernel && self.order.1.get_state() != 0,
            uefi: old.source != Source::Kernel && self.uefi.1.get_state() != 0,
            secure: old.source != Source::Kernel && self.uefi.1.get_state() != 0 && self.secure.1.get_state() != 0,
            fast_devices: old.source != Source::Kernel && self.virtio.1.get_state() != 0,
            acceleration: old.source != Source::Kernel && self.acceleration.get_state() != 0,
            clipboard: old.source != Source::Kernel && self.clipboard.1.get_state() != 0,
            microphone: old.source != Source::Kernel && self.microphone.get_state() != 0,
            volume: self.volume.0.get_state().min(100) as u8,
        }
    }
}

impl NewDisk {
    pub fn new(parent: &ui::Container) -> Self {
        let root = page(parent);
        heading(
            &root,
            t("New disk"),
            t("The file grows only as the machine stores data."),
        );
        let bar = form::footer(&root);
        let create = form::action(&bar, t("Create"), 112, ui::DOCK_RIGHT);
        form::primary(&create);
        create.on_click(|_| app().new_disk());
        let cancel = form::action(&bar, t("Cancel"), 112, ui::DOCK_RIGHT);
        cancel.on_click(|_| app().show(Page::Settings));
        let status = form::status(&bar);
        let body = form::page(&root);
        let (_, card) = form::section(&body, t("Disk"));
        let name = form::field(&card, t("Name"), "", false);
        name.set_max_length(64);
        let size = Choice::new(&card, t("Size"), false);
        let (_, folder) = path_line(&card, t("Save in"), "", true, |row, field| {
            line_button(row, t("Choose…"), 104, choose_folder(field, || {}));
        });
        Self {
            root,
            name,
            folder,
            size,
            status,
            slot: 0,
        }
    }
}

impl App {
    pub fn edit(&mut self) {
        let Some(vm) = self.selected.and_then(|i| self.vms.get(i)) else {
            return;
        };
        if self.running.as_deref() == Some(vm.name.as_str()) {
            return;
        }
        self.settings.fill(vm, self.computer);
        self.show(Page::Settings);
    }

    fn save(&mut self) {
        let Some((index, old)) = self.selected.and_then(|i| Some((i, self.vms.get(i)?))) else {
            return;
        };
        let vm = self.settings.read(old);
        if let Err(e) = vm.validate() {
            return self.error(e);
        }
        let taken = |(i, m): (usize, &Machine)| i != index && m.name.eq_ignore_ascii_case(&vm.name);
        if self.vms.iter().enumerate().any(taken) {
            return self.error("A machine already has this name.");
        }
        let mut changed = self.vms.clone();
        changed[index] = vm;
        if self.persist(changed) {
            self.notice = None;
            self.library();
        }
    }

    fn new_disk_page(&mut self, slot: usize) {
        let disk = &mut self.new_disk;
        disk.slot = slot;
        let machine = value(self.settings.name);
        disk.name
            .set_text(&if slot == 0 { machine } else { format!("{} {}", machine, slot + 1) });
        disk.folder.set_text(&io::machine_folder());
        disk.size.fill(&DISKS, 32, |gib| format!("{} GB", gib));
        disk.status.set_text("");
        self.show(Page::NewDisk);
    }

    fn new_disk(&mut self) {
        let disk = &self.new_disk;
        let folder: String = value(disk.folder);
        if folder == io::machine_folder() {
            anyos_std::fs::mkdir(&folder);
        }
        match io::create_disk(&folder, &value(disk.name), disk.size.get()) {
            Ok(path) => {
                self.settings.disks[disk.slot].set_text(&path);
                self.settings.show_buttons();
                self.show(Page::Settings);
            }
            Err(e) => self.error(e),
        }
    }
}
