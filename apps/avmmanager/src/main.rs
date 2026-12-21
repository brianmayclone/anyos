#![no_std]
#![no_main]

//! Native AVM Control Center. All guest execution lives in the avm worker.
anyos_std::entry!(main);

mod disc;
mod display;
mod download;
mod header;
mod import;
mod input;
mod io;
mod model;
mod shortcuts;
#[path = "../../../bin/avm/src/transfer.rs"]
mod transfer;
mod viewport;
mod views;

use anyos_std::{format, i18n::t, Vec};
use io::{Session, Task};
use libanyui_client::{self as ui, theme::colors, Widget};
use model::{Machine, Source};
use views::*;

const CHOICES: [Source; 4] = [
    Source::Linux,
    Source::Windows,
    Source::Kernel,
    Source::CustomIso,
];
const PAGE_SIZE: usize = 3;

struct App {
    win: ui::Window,
    geometry: core::cell::Cell<Geometry>,
    lib: Library,
    media: SourcePage,
    hw: Hardware,
    disk: Disk,
    console: Console,
    fetch: download::Download,
    confirm: ui::View,
    confirm_name: ui::Label,
    error_label: ui::Label,
    vms: Vec<Machine>,
    choosing: bool,
    kind: Source,
    index: Option<usize>,
    offset: usize,
    drive: usize,
    online: bool,
    active: core::cell::Cell<u32>,
    menu_fallback: core::cell::Cell<Option<u32>>,
    backend: &'static str,
    available: bool,
    timer: u32,
    session: Option<Session>,
}

// GUI handles only live on anyUI's event thread.
static mut STATE: Option<App> = None;
fn app() -> &'static mut App {
    unsafe { STATE.as_mut().unwrap() }
}

fn main() {
    if !ui::init() {
        return;
    }
    anyos_std::i18n::init();
    let list = io::load();
    let height = list_height(list.as_ref().map_or(0, Vec::len));
    let win = ui::Window::new_with_flags(
        "Anywhere Virtual Machine",
        -1,
        -1,
        LIST_W,
        height,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    let (confirm, confirm_name) = removal(&win);
    let state = App {
        win,
        geometry: core::cell::Cell::new(Geometry::new(win)),
        lib: Library::new(&win),
        media: SourcePage::new(&win),
        hw: Hardware::new(&win),
        disk: Disk::new(&win),
        console: Console::new(&win),
        fetch: download::Download::new(&win),
        confirm,
        confirm_name,
        error_label: label(&win, 20, 356, W - 40, "", 13, colors().destructive),
        available: list.is_some(),
        vms: list.unwrap_or_default(),
        choosing: false,
        kind: Source::Kernel,
        index: None,
        offset: 0,
        drive: 0,
        online: false,
        active: core::cell::Cell::new(0),
        menu_fallback: core::cell::Cell::new(None),
        backend: "Checking hardware…",
        timer: 0,
        session: None,
    };
    unsafe {
        STATE = Some(state);
    }
    bind_theme(&win);
    win.on_title_action(|id| app().command(id));
    win.on_close_request(|_| app().request_stop(true));
    app().library(false);
    if anyos_std::process::get_capabilities() & (1 << 15) != 0 {
        app().launch(Task::Probe, None);
    } else {
        app().backend = "Virtualization permission denied";
        app().library(false);
    }
    anyos_std::println!("avmmanager: ui ready, {} saved", app().vms.len());
    ui::run();
}

impl App {
    fn fit_window(&self, target: ui::View, w: u32, h: u32) {
        let mut geometry = self.geometry.get();
        geometry.resize(self.win, w, h);
        self.geometry.set(geometry);
        target.set_size(w, h);
    }

    fn library_height(&self) -> u32 {
        list_height(if self.choosing { 0 } else { self.vms.len() })
    }

    fn show(&self, target: ui::View) {
        self.active.set(target.id());
        let (w, h) = if target.id() == self.lib.root.id() {
            (LIST_W, self.library_height())
        } else if target.id() == self.hw.root.id() {
            (W, H + 106)
        } else if target.id() == self.console.root.id() {
            (CONSOLE_W, CONSOLE_H)
        } else if target.id() == self.confirm.id() {
            (CONFIRM_W, CONFIRM_H)
        } else {
            (W, H)
        };
        if target.id() == self.lib.root.id() {
            self.library_bar();
        } else if target.id() != self.console.root.id() {
            self.set_commands(&[]);
            let title = if target.id() == self.media.root.id() || target.id() == self.hw.root.id() {
                let name = t(if self.index.is_some() {
                    "Machine settings"
                } else {
                    "New machine"
                });
                let step = t(if target.id() == self.media.root.id() {
                    "1 of 2  ·  Boot media"
                } else {
                    "2 of 2  ·  Resources"
                });
                format!("{}   ·   {}", name, step)
            } else if target.id() == self.disk.root.id() {
                t("New virtual disk").into()
            } else if target.id() == self.fetch.root.id() {
                t("Download installation media").into()
            } else {
                t("Remove…").into()
            };
            self.win.set_title(&title);
        }
        self.fit_window(target, w, h);
        for p in [
            self.lib.root,
            self.media.root,
            self.hw.root,
            self.disk.root,
            self.console.root,
            self.confirm,
            self.fetch.root,
        ] {
            p.set_visible(p.id() == target.id());
        }
        // The panel is a neutral focus target. Hidden actions must not
        // receive another Enter after a successful save or removal.
        target.focus();
        self.error_label.set_position(20, h as i32 - 90);
        self.error_label.set_size(w - 40, 25);
        self.error_label.set_text("");
        self.error_label.set_visible(false);
    }

    fn error(&self, msg: &'static str) {
        if self.active.get() == self.console.root.id() {
            self.console.status.set_text(t(msg));
            return;
        }
        if self.win.get_size().0 == LIST_W {
            let h = self.library_height() + 32;
            self.fit_window(self.lib.root, LIST_W, h);
            self.error_label.set_position(20, h as i32 - 30);
        }
        self.error_label.set_text(t(msg));
        self.error_label.set_visible(true);
    }

    fn library(&mut self, choose: bool) {
        self.index = None;
        self.console.ejectable = None;
        self.choose_page(choose);
        self.show(self.lib.root);
        if !self.available {
            self.error("Could not load your library. Reopen AVM to try again.");
        } else if !self.online && self.backend != "Checking hardware…" {
            self.error(self.backend);
        }
    }

    fn choose_page(&mut self, choose: bool) {
        self.choosing = choose || self.vms.is_empty();
        let last = self.vms.len().saturating_sub(1) / PAGE_SIZE * PAGE_SIZE;
        self.offset = self.offset.min(last);
        self.lib.update(
            &self.vms,
            self.choosing,
            self.offset,
            self.available,
            self.online && self.session.is_none(),
        );
    }

    fn page(&mut self, next: bool) {
        self.offset = if next {
            self.offset + PAGE_SIZE
        } else {
            self.offset.saturating_sub(PAGE_SIZE)
        };
        self.library(false);
    }

    fn select(&mut self, i: usize) {
        if self.choosing {
            let kind = CHOICES[i];
            let title = if kind == Source::CustomIso {
                "Custom ISO"
            } else {
                "Linux kernel"
            };
            let vm = Machine::preset(kind, t(title), &self.vms);
            self.edit_form(None, &vm);
        } else {
            self.launch(Task::Guest, Some(self.offset + i));
        }
    }

    fn edit(&mut self, i: usize) {
        let index = self.offset + i;
        if let Some(vm) = self.vms.get(index).cloned() {
            self.edit_form(Some(index), &vm);
        }
    }

    fn edit_form(&mut self, index: Option<usize>, vm: &Machine) {
        self.index = index;
        self.kind = vm.source;
        let direct = self.kind == Source::Kernel;
        let media = &self.media;
        artwork(&media.art, self.kind);
        media.platform.set_text(t(vm.source.label()));
        media.note.set_text(t(if direct {
            "Direct boot · x86-64"
        } else {
            "Experimental boot"
        }));
        media.name.set_text(&vm.name);
        media.media_label.set_text(t(if direct {
            "Linux kernel"
        } else {
            "Installation ISO"
        }));
        media.medium.set_placeholder(if direct {
            "vmlinuz"
        } else if self.kind == Source::CustomIso {
            t("Choose a local ISO")
        } else {
            t("Choose a local ISO or download one")
        });
        self.set_medium(&vm.medium);
        media.initrd.set_text(&vm.initrd);
        media.initrd.set_visible(direct);
        media.initrd_label.set_visible(direct);
        media.initrd_button.set_visible(direct);
        media.append.set_text(&vm.append);
        media.append.set_visible(direct);
        media.append_label.set_visible(direct);
        media
            .download
            .set_visible(matches!(self.kind, Source::Linux | Source::Windows));
        media.download.set_text(t(if self.kind == Source::Windows {
            "Download Windows…"
        } else {
            "Download Ubuntu Desktop…"
        }));
        media.hint.set_visible(!direct);
        media.remove.set_visible(index.is_some());
        let h = &self.hw;
        artwork(&h.art, self.kind);
        h.ram
            .set_state(model::RAM.iter().position(|v| *v == vm.ram).unwrap_or(1) as u32);
        h.cpus.set_text(&format!("{}", vm.cpus));
        h.disks[0].set_text(&vm.disk);
        h.disks[1].set_text(&vm.disk2);
        h.disks[2].set_text(&vm.disk3);
        for i in 0..2 {
            h.nics[i].set_state(vm.nics[i] as u32);
            h.nics[i].set_visible(!direct);
            h.nic_labels[i].set_visible(!direct);
        }
        h.order.set_visible(!direct);
        h.order_label.set_visible(!direct);
        h.order.set_state(if vm.iso_first { 0 } else { 1 });
        h.direct.set_visible(direct);
        h.save
            .set_text(t(if index.is_some() { "Save" } else { "Create" }));
        self.source_page();
    }

    // Setting a text field from code does not emit a text-change event.
    fn set_medium(&self, path: &str) {
        self.media.medium.set_text(path);
        self.media
            .eject
            .set_visible(self.kind != Source::Kernel && !path.is_empty());
    }

    fn source_page(&self) {
        self.show(self.media.root);
        self.media.name.focus();
    }

    fn hardware(&mut self) {
        let name = value(self.media.name);
        if name.is_empty() || name.len() > 64 {
            return self.error("Enter a name for your machine.");
        }
        if self
            .vms
            .iter()
            .enumerate()
            .any(|(i, m)| Some(i) != self.index && name.eq_ignore_ascii_case(&m.name))
        {
            return self.error("A machine already has this name.");
        }
        let attached = !value(self.media.medium).is_empty();
        if self.kind == Source::CustomIso
            && attached
            && !value(self.media.medium)
                .to_ascii_lowercase()
                .ends_with(".iso")
        {
            return self.error("Choose an installation ISO.");
        }
        if !attached && self.kind == Source::Kernel {
            return self.error("Choose a Linux kernel.");
        }
        self.hw.order.set_enabled(attached);
        if !attached {
            self.hw.order.set_state(1);
        } else if self.kind != Source::Kernel && value(self.hw.disks[0]).is_empty() {
            // Going back to attach an ISO to a diskless machine restores
            // live boot. With both drives present keep the user's choice.
            self.hw.order.set_state(0);
        }
        self.show(self.hw.root);
        title_text(self.hw.platform, &name, 16);
        self.hw.note.set_text(t("Guests can write to disk images."));
    }

    fn disk(&mut self, index: usize) {
        self.drive = index;
        self.show(self.disk.root);
        self.disk.folder.set_text(&io::home());
        self.disk
            .name
            .set_text(&format!("{}-{}", value(self.media.name), index + 1));
        self.disk
            .size
            .set_state(if self.kind == Source::Windows { 4 } else { 3 });
    }

    fn new_disk(&mut self) {
        let capacity = 4u32.checked_shl(self.disk.size.get_state()).unwrap_or(0);
        match io::create_disk(&value(self.disk.folder), &value(self.disk.name), capacity) {
            Ok(path) => {
                self.hw.disks[self.drive].set_text(&path);
                self.hardware();
            }
            Err(e) => self.error(e),
        }
    }

    fn save(&mut self) {
        let vm = Machine {
            source: self.kind,
            name: value(self.media.name),
            medium: value(self.media.medium),
            initrd: value(self.media.initrd),
            append: value(self.media.append),
            disk: value(self.hw.disks[0]),
            disk2: value(self.hw.disks[1]),
            disk3: value(self.hw.disks[2]),
            nics: core::array::from_fn(|i| self.hw.nics[i].get_state() as u8),
            cpus: value(self.hw.cpus).parse().unwrap_or(0),
            ram: model::RAM
                .get(self.hw.ram.get_state() as usize)
                .copied()
                .unwrap_or(0),
            iso_first: self.kind != Source::Kernel && self.hw.order.get_state() == 0,
        };
        // Open the existing disk assistant instead of creating a file silently.
        if vm.source == Source::CustomIso && vm.disk.is_empty() && !vm.medium.is_empty() {
            return self.disk(0);
        }
        if let Err(e) = vm.validate() {
            return self.error(e);
        }
        let mut changed = self.vms.clone();
        let idx = self.index.unwrap_or(changed.len());
        if idx == changed.len() {
            changed.push(vm);
        } else {
            changed[idx] = vm;
        }
        self.store(changed, idx);
    }

    fn store(&mut self, changed: Vec<Machine>, idx: usize) {
        if self.persist(changed, idx) {
            self.library(false);
        }
    }

    fn persist(&mut self, changed: Vec<Machine>, idx: usize) -> bool {
        if !self.available || changed.len() > model::MAX_MACHINES || !io::save(&self.vms, &changed)
        {
            self.error("Library changed or unavailable. Reopen AVM to retry.");
            return false;
        }
        self.vms = changed;
        self.offset = idx / PAGE_SIZE * PAGE_SIZE;
        anyos_std::println!("avmmanager: library saved, {} machines", self.vms.len());
        true
    }

    // Guest serial output shares a pipe with worker messages. Only a
    // confirmed user action may change the saved boot medium.
    fn eject_and_start(&mut self) {
        if self.session.is_some() || self.active.get() != self.console.root.id() {
            return;
        }
        let Some(idx) = self.console.ejectable else {
            return;
        };
        let mut changed = self.vms.clone();
        if !changed.get_mut(idx).is_some_and(Machine::eject_and_boot) {
            return;
        }
        if let Err(e) = io::check_media(&changed[idx]) {
            return self.error(e);
        }
        if self.persist(changed, idx) {
            self.console.ejectable = None;
            self.console_bar();
            self.launch(Task::Guest, Some(idx));
        }
    }

    fn confirm_remove(&self) {
        if let Some(i) = self.index {
            title_text(self.confirm_name, &self.vms[i].name, 18);
            self.show(self.confirm);
        }
    }

    fn remove(&mut self) {
        if let Some(i) = self.index {
            let mut changed = self.vms.clone();
            changed.remove(i);
            self.store(changed, i);
        }
    }

    fn launch(&mut self, task: Task, index: Option<usize>) {
        if self.session.is_some() {
            return;
        }
        let vm = index.and_then(|i| self.vms.get(i));
        match Session::spawn(task, vm) {
            Ok(session) => {
                if task != Task::Probe {
                    self.console.pad_choices.clear();
                    self.console.ejectable = if vm.is_some_and(Machine::can_eject_and_boot) {
                        index
                    } else {
                        None
                    };
                    self.show(self.console.root);
                    let title = vm.map_or(t("Hardware test"), |v| &v.name);
                    self.win.set_title(title);
                    self.console.status.set_text(t(if vm.is_some() {
                        "Starting virtual machine…"
                    } else {
                        "Testing the processor…"
                    }));
                    self.console.output.set_text("");
                    self.console.input.set_text("");
                    self.console.import.enabled =
                        vm.is_some_and(|v| v.source != Source::Kernel && v.medium.is_empty());
                    self.console.prefer_screen = vm.is_some_and(|v| v.source != Source::Kernel);
                    self.console.view(false, vm.is_some());
                }
                self.watch(session);
                if task != Task::Probe {
                    self.console_bar();
                }
            }
            Err(e) => {
                if task == Task::Probe {
                    self.backend = e;
                    self.library(false);
                } else {
                    self.error(e);
                }
            }
        }
    }

    fn watch(&mut self, s: Session) {
        let interval = if s.task == Task::Guest { 33 } else { 96 };
        self.session = Some(s);
        self.timer = ui::set_timer(interval, || app().poll());
    }

    fn size_console(&mut self, expanded: bool) {
        let area = if expanded {
            let (_, _, w, h) = self.geometry.get().area(self.win);
            (
                w.clamp(CONSOLE_W, viewport::MAX_WIDTH),
                h.saturating_sub(28).clamp(CONSOLE_H, viewport::MAX_HEIGHT),
            )
        } else {
            (CONSOLE_W, CONSOLE_H)
        };
        if area == self.console.area {
            return;
        }
        self.release_input();
        self.console.area = area;
        let (w, h) = area;
        self.fit_window(self.console.root, w, h);
        self.console.backdrop.set_size(w, h);
        self.console.key_menu.set_position(w as i32 - 200, 0);
        self.console.pad_anchor.set_position(w as i32 - 320, 0);
        self.console.power_menu.set_position(w as i32 - 222, 0);
        self.console.screen.focus();
    }

    fn console_tab(&mut self, screen: bool) {
        if !screen {
            self.size_console(false);
        }
        self.release_input();
        self.console.view(screen, self.session.is_some());
        self.console_bar();
    }

    fn poll(&mut self) {
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let (changed, exit) = s.poll();
        let mut refresh_bar = false;
        if let Some(display) = s.display.as_mut() {
            self.console.import.poll(&display.tray);
            let first = !display.ready();
            if first || self.console.viewing {
                display.refresh(self.console.screen, self.console.area);
            }
            if first && display.ready() {
                anyos_std::println!("avmmanager: guest display ready");
                refresh_bar = true;
                if self.console.prefer_screen {
                    self.console.view(true, true);
                }
            }
        }
        if s.task == Task::Fetch {
            if changed {
                self.fetch.progress(&s.log);
            }
        } else if s.task != Task::Probe && changed {
            self.console.output.set_text(&s.log);
            self.console.output.set_cursor(s.log.len() as u32);
            if s.task == Task::Guest && s.log.contains("AVM START") && !s.stopping {
                self.console.status.set_text(t("Serial console"));
            }
        }
        let Some(code) = exit else {
            if refresh_bar {
                self.console_bar();
            }
            return;
        };
        self.console.import.hide();
        ui::kill_timer(self.timer);
        let s = self.session.take().unwrap();
        // The worker writes to a private pipe. Mirror the fixed self-test
        // result for diagnostics without exposing arbitrary guest output.
        let test_passed = s.task == Task::Test && code == 0 && s.log.contains("AVM TEST PASS");
        if test_passed {
            anyos_std::println!("avmmanager: AVM TEST PASS");
        }
        anyos_std::println!("avmmanager: {:?} exited {}", s.task, code);
        if s.close_after {
            drop(s);
            ui::quit();
            return;
        }
        if s.task == Task::Fetch {
            return self.download_done(&s, code);
        }
        if s.task == Task::Probe {
            let backend = if s.log.contains("AMD-V") {
                Some("AMD-V")
            } else if s.log.contains("Intel VT-x") {
                Some("Intel VT-x")
            } else {
                None
            };
            self.online = code == 0 && backend.is_some();
            self.backend = if self.online {
                backend.unwrap()
            } else {
                "Hardware unavailable"
            };
            if self.active.get() == self.lib.root.id() {
                self.library(self.choosing);
            }
            return;
        }
        if code != 0 {
            self.console.ejectable = None;
        }
        self.size_console(false);
        self.console.view(false, false);
        self.console_bar();
        self.console.status.set_text(t(if code != 0 {
            "The machine stopped with an error."
        } else if test_passed {
            "Hardware test passed."
        } else if self.console.ejectable.is_some() {
            "Stopped. Eject the ISO to start from disk. The ISO file is kept."
        } else {
            "Stopped"
        }));
    }

    fn send(&self) {
        let text = value(self.console.input);
        if let Some(s) = self.session.as_ref() {
            if s.send(format!("{}\r", text).as_bytes()) {
                self.console.input.set_text("");
            }
        }
    }

    fn end(&mut self, close: bool) {
        if self.session.as_ref().is_some_and(|s| s.task == Task::Fetch) {
            return self.cancel_download(close);
        }
        if let Some(s) = self.session.as_mut() {
            s.close_after = close;
            if s.task == Task::Guest && s.stop() {
                self.console_bar();
                self.console.status.set_text(t("Stopping…"));
            }
        } else if close {
            ui::quit();
        } else {
            self.library(false);
        }
    }
}
