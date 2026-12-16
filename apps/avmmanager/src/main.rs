#![no_std]
#![no_main]

//! Native AVM Control Center. All guest execution lives in the avm worker.
anyos_std::entry!(main);

mod display;
mod download;
mod input;
mod io;
mod model;
mod viewport;
mod views;

use anyos_std::{format, i18n::t, String, Vec};
use io::{Session, Task};
use libanyui_client::{self as ui, theme::colors};
use model::{Machine, Source};
use views::*;

const CHOICES: [Source; 3] = [Source::Linux, Source::Windows, Source::Kernel];

struct App {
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
    let win = ui::Window::new_with_flags(
        "Anywhere Virtual Machine",
        -1,
        -1,
        W,
        H,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    let list = io::load();
    let (confirm, confirm_name) = removal(&win);
    let state = App {
        lib: Library::new(&win),
        media: SourcePage::new(&win),
        hw: Hardware::new(&win),
        disk: Disk::new(&win),
        console: Console::new(&win),
        fetch: download::Download::new(&win),
        confirm,
        confirm_name,
        error_label: label(&win, 28, 410, 790, "", 13, colors().destructive),
        available: list.is_some(),
        vms: list.unwrap_or_default(),
        choosing: false,
        kind: Source::Kernel,
        index: None,
        offset: 0,
        drive: 0,
        online: false,
        timer: 0,
        session: None,
    };
    unsafe {
        STATE = Some(state);
    }
    bind_theme(&win);
    win.on_close_request(|_| app().end(true));
    app().library(false);
    if anyos_std::process::get_capabilities() & (1 << 15) != 0 {
        app().launch(Task::Probe, None);
    } else {
        app()
            .lib
            .backend
            .set_text(t("Virtualization permission denied"));
    }
    anyos_std::println!("avmmanager: ui ready, {} saved", app().vms.len());
    ui::run();
}

impl App {
    fn show(&self, target: ui::View) {
        use ui::Widget;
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
        self.error_label.set_text("");
        self.error_label.set_visible(false);
    }

    fn error(&self, msg: &'static str) {
        self.error_label.set_text(t(msg));
        self.error_label.set_visible(true);
    }

    fn library(&mut self, choose: bool) {
        self.choose_page(choose);
        self.show(self.lib.root);
        if !self.available {
            self.error("Could not load your library. Reopen AVM to try again.");
        }
    }

    fn choose_page(&mut self, choose: bool) {
        self.choosing = choose || self.vms.is_empty();
        // The soft card shadows extend past the controls themselves. Damage
        // the page when changing the number or placement of visible cards.
        self.lib
            .root
            .set_state((self.offset as u32) << 1 | u32::from(self.choosing));
        let pages = self.vms.len().div_ceil(3);
        self.offset = self.offset.min(pages.saturating_sub(1) * 3);
        self.lib.title.set_text(t(if self.choosing {
            "Create a virtual machine"
        } else {
            "Virtual machines"
        }));
        self.lib.subtitle.set_text(t(if self.choosing {
            "Download an installer or choose your own files."
        } else {
            "Choose a machine to start or change its settings."
        }));
        self.lib.add.set_visible(!self.choosing);
        self.lib
            .add
            .set_enabled(self.available && self.vms.len() < model::MAX_MACHINES);
        self.lib
            .back
            .set_visible(self.choosing && !self.vms.is_empty());
        for (i, tile) in self.lib.tiles.iter().enumerate() {
            if self.choosing {
                tile.draw(CHOICES[i], None, "");
                tile.action.set_enabled(self.available);
            } else if let Some(vm) = self.vms.get(self.offset + i) {
                let status = if !self.online {
                    "Hardware unavailable"
                } else if vm.source == Source::Kernel {
                    "Stopped"
                } else {
                    "Experimental boot"
                };
                tile.draw(vm.source, Some(vm), t(status));
                tile.action
                    .set_enabled(self.online && self.session.is_none());
            } else {
                tile.card.set_visible(false);
            }
        }
        let pager = !self.choosing && pages > 1;
        self.lib.prev.set_visible(pager);
        self.lib.next.set_visible(pager);
        self.lib.prev.set_enabled(self.offset > 0);
        self.lib.next.set_enabled(self.offset + 3 < self.vms.len());
        self.lib.page.set_visible(pager);
        self.lib
            .page
            .set_text(&format!("{} / {}", self.offset / 3 + 1, pages));
        self.lib
            .test
            .set_enabled(self.online && self.session.is_none());
    }

    fn page(&mut self, next: bool) {
        self.offset = if next {
            self.offset + 3
        } else {
            self.offset.saturating_sub(3)
        };
        self.library(false);
    }

    fn select(&mut self, i: usize) {
        if self.choosing {
            let mut vm = Machine::new();
            vm.source = CHOICES[i];
            vm.name = String::from(match vm.source {
                Source::Windows => "Windows",
                Source::Linux => "Linux",
                Source::Kernel => t("Linux kernel"),
            });
            let base = vm.name.clone();
            let mut n = 2;
            while self.vms.iter().any(|m| m.name == vm.name) {
                vm.name = format!("{} {}", base, n);
                n += 1;
            }
            vm.iso_first = vm.source != Source::Kernel;
            if vm.iso_first {
                vm.ram = 2048;
            }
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
        media.title.set_text(t(if index.is_some() {
            "Machine settings"
        } else {
            "Choose boot media"
        }));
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
        } else {
            t("Choose a local ISO or download one")
        });
        media.medium.set_text(&vm.medium);
        media.initrd.set_text(&vm.initrd);
        media.initrd.set_visible(direct);
        media.initrd_label.set_visible(direct);
        media.initrd_button.set_visible(direct);
        media.append.set_text(&vm.append);
        media.append.set_visible(direct);
        media.append_label.set_visible(direct);
        media.download.set_visible(!direct);
        media.download.set_text(t(if self.kind == Source::Windows {
            "Download Windows…"
        } else {
            "Download Ubuntu Desktop…"
        }));
        media.eject.set_visible(!direct);
        media.hint.set_visible(!direct);
        media.remove.set_visible(index.is_some());
        let h = &self.hw;
        artwork(&h.art, self.kind);
        h.ram
            .set_state(model::RAM.iter().position(|v| *v == vm.ram).unwrap_or(1) as u32);
        h.cpus.set_text(&format!("{}", vm.cpus));
        h.disks[0].set_text(&vm.disk);
        h.disks[1].set_text(&vm.disk2);
        h.order.set_visible(!direct);
        h.order_label.set_visible(!direct);
        h.order.set_state(if vm.iso_first { 0 } else { 1 });
        h.direct.set_visible(direct);
        h.save
            .set_text(t(if index.is_some() { "Save" } else { "Create" }));
        self.source_page();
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
        if value(self.media.medium).is_empty() {
            if self.kind == Source::Kernel {
                return self.error("Choose a Linux kernel.");
            }
            self.hw.order.set_state(1);
        }
        self.show(self.hw.root);
        title_text(self.hw.platform, &name, 18);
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
            cpus: value(self.hw.cpus).parse().unwrap_or(0),
            ram: model::RAM
                .get(self.hw.ram.get_state() as usize)
                .copied()
                .unwrap_or(0),
            iso_first: self.kind != Source::Kernel && self.hw.order.get_state() == 0,
        };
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
        if !self.available || changed.len() > model::MAX_MACHINES || !io::save(&self.vms, &changed)
        {
            return self.error("Library changed or unavailable. Reopen AVM to retry.");
        }
        self.vms = changed;
        self.offset = idx / 3 * 3;
        self.library(false);
        anyos_std::println!("avmmanager: library saved, {} machines", self.vms.len());
    }

    fn confirm_remove(&self) {
        if let Some(i) = self.index {
            title_text(self.confirm_name, &self.vms[i].name, 23);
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
                    self.show(self.console.root);
                    let title = vm.map_or(t("Hardware test"), |v| &v.name);
                    title_text(self.console.title, title, 20);
                    self.console.status.set_text(t(if vm.is_some() {
                        "Starting virtual machine…"
                    } else {
                        "Testing the processor…"
                    }));
                    self.console.output.set_text("");
                    self.console.input.set_text("");
                    self.console.switch.set_visible(false);
                    self.console.prefer_screen = vm.is_some_and(|v| v.source != Source::Kernel);
                    self.console.view(false, vm.is_some());
                    self.console.action.set_text(t("Stop"));
                    self.console.action.set_enabled(vm.is_some());
                }
                self.watch(session);
            }
            Err(e) => {
                if task == Task::Probe {
                    self.lib.backend.set_text(t(e));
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

    fn console_tab(&mut self, screen: bool) {
        self.release_input();
        self.console.view(screen, self.session.is_some());
    }

    fn poll(&mut self) {
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let (changed, exit) = s.poll();
        if let Some(display) = s.display.as_mut() {
            let first = !display.ready();
            if first || self.console.viewing {
                display.refresh(self.console.screen);
            }
            if first && display.ready() {
                anyos_std::println!("avmmanager: guest display ready");
                self.console.switch.set_visible(true);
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
            return;
        };
        ui::kill_timer(self.timer);
        let s = self.session.take().unwrap();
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
            self.lib.backend.set_text(if self.online {
                backend.unwrap()
            } else {
                t("Hardware unavailable")
            });
            self.choose_page(self.choosing);
            return;
        }
        self.console.view(false, false);
        self.console.action.set_enabled(true);
        self.console.action.set_text(t("Done"));
        self.console.status.set_text(t(if code != 0 {
            "The machine stopped with an error."
        } else if s.task == Task::Test && s.log.contains("AVM TEST PASS") {
            "Hardware test passed."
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
                self.console.action.set_enabled(false);
                self.console.status.set_text(t("Stopping…"));
            }
        } else if close {
            ui::quit();
        } else {
            self.library(false);
        }
    }
}
