#![no_std]
#![no_main]

//! Native AVM Control Center. All guest execution lives in the avm worker.
anyos_std::entry!(main);

mod assistant;
#[path = "../../../bin/avm/src/clipboard.rs"]
mod clipboard;
mod console;
mod devices;
mod disc;
mod display;
mod download;
mod header;
mod import;
mod input;
mod io;
mod look;
mod model;
mod overview;
mod plain;
mod settings;
mod shortcuts;
mod sidebar;
#[path = "../../../bin/avm/src/transfer.rs"]
mod transfer;
mod viewport;
mod welcome;

use anyos_std::{format, i18n::{t, tf}, String, Vec};
use console::Mode;
use io::{Session, Task};
use libavm::systems;
use libanyui_client::{self as ui, Mark, Widget};
use model::{Machine, Source};

const WIDTH: u32 = 940;
const HEIGHT: u32 = 600;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Welcome,
    Machine,
    Choose,
    Create,
    Settings,
    NewDisk,
    Download,
    Console,
}

struct App {
    win: ui::Window,
    sidebar: sidebar::Sidebar,
    welcome: welcome::Welcome,
    overview: overview::Overview,
    assistant: assistant::Assistant,
    settings: settings::Settings,
    new_disk: settings::NewDisk,
    fetch: download::Download,
    console: console::Console,
    page: core::cell::Cell<Page>,
    vms: Vec<Machine>,
    selected: Option<usize>,
    /// Name of the machine that is running. Names are unique.
    running: Option<String>,
    /// Machine whose text output is kept, or none after the hardware test.
    log_of: Option<String>,
    /// Result of the last start and the machine it belongs to.
    notice: Option<(String, Mark, &'static str)>,
    /// The saved list could be read and may be changed.
    available: bool,
    /// The processor can run machines.
    online: bool,
    /// Memory of this computer in MiB
    computer: u32,
    problem: Option<&'static str>,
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
    let (_, _, sw, sh) = ui::work_area();
    let win = ui::Window::new(
        "Anywhere Virtual Machine",
        -1,
        -1,
        WIDTH.min(sw.saturating_sub(24)).max(640),
        HEIGHT.min(sh.saturating_sub(48)).max(420),
    );
    win.set_min_size(760, 460);
    let sidebar = sidebar::Sidebar::new(&win);
    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    win.add(&content);
    let state = App {
        win,
        sidebar,
        welcome: welcome::Welcome::new(&content),
        overview: overview::Overview::new(&content),
        assistant: assistant::Assistant::new(&content),
        settings: settings::Settings::new(&content),
        new_disk: settings::NewDisk::new(&content),
        fetch: download::Download::new(&content),
        console: console::Console::new(&win, &content),
        page: core::cell::Cell::new(Page::Welcome),
        problem: if list.is_none() {
            Some("The list of machines could not be read. Open AVM again.")
        } else {
            None
        },
        available: list.is_some(),
        vms: list.unwrap_or_default(),
        selected: None,
        running: None,
        log_of: None,
        notice: None,
        online: false,
        computer: 4096,
        timer: 0,
        session: None,
    };
    unsafe {
        STATE = Some(state);
    }
    header::menu(&win);
    win.on_title_action(|id| app().command(id));
    win.on_close_request(|_| app().request_stop(true));
    win.on_resize(|_| app().resized());
    win.on_fullscreen_enter(|_| {
        app().console.set_fullscreen(true);
        app().resized();
    });
    win.on_fullscreen_exit(|_| {
        app().console.set_fullscreen(false);
        app().resized();
    });
    app().library();
    app().resized();
    if anyos_std::process::get_capabilities() & (1 << 15) != 0 {
        app().launch(Task::Probe, None);
    } else {
        app().problem = Some("Allow AVM to use virtualization in Settings.");
        app().library();
    }
    anyos_std::println!("avmmanager: ui ready, {} saved", app().vms.len());
    ui::run();
}

impl App {
    fn resized(&self) {
        let (w, h) = self.win.get_size();
        self.console.resize((w, h));
        self.welcome.center((w.saturating_sub(sidebar::WIDTH), h));
    }

    fn show(&self, page: Page) {
        self.page.set(page);
        // A running machine gets the whole window.
        self.sidebar.root.set_visible(page != Page::Console);
        for (p, root) in [
            (Page::Welcome, self.welcome.root),
            (Page::Machine, self.overview.root),
            (Page::Choose, self.assistant.choose),
            (Page::Create, self.assistant.root),
            (Page::Settings, self.settings.root),
            (Page::NewDisk, self.new_disk.root),
            (Page::Download, self.fetch.root),
            (Page::Console, self.console.root),
        ] {
            root.set_visible(p == page);
        }
        // Hidden buttons must not get another Enter.
        match page {
            Page::Welcome => self.welcome.start.focus(),
            Page::Machine => self.overview.start.focus(),
            Page::Choose => self.assistant.first.focus(),
            Page::Create => self.assistant.name.focus(),
            Page::Settings => self.settings.name.focus(),
            Page::NewDisk => self.new_disk.name.focus(),
            Page::Download => self.fetch.name.focus(),
            Page::Console => {}
        }
        for status in [
            self.assistant.status,
            self.settings.status,
            self.new_disk.status,
        ] {
            status.set_mark(Mark::None);
            status.set_text("");
        }
        self.title();
    }

    /// Shows a problem where the person is working.
    fn error(&mut self, msg: &'static str) {
        let status = match self.page.get() {
            Page::Create => self.assistant.status,
            Page::Settings => self.settings.status,
            Page::NewDisk => self.new_disk.status,
            Page::Download => self.fetch.status,
            _ => {
                return ui::MessageBox::show(ui::MessageBoxType::Warning, t(msg), None);
            }
        };
        status.set_mark(Mark::Error);
        status.set_text(t(msg));
    }

    /// The selected machine, or the introduction if there is none.
    fn library(&mut self) {
        self.release_input();
        self.console.viewing = false;
        self.selected = match self.vms.len() {
            0 => None,
            n => Some(self.selected.unwrap_or(0).min(n - 1)),
        };
        self.refresh();
        self.show(if self.selected.is_some() {
            Page::Machine
        } else {
            Page::Welcome
        });
    }

    /// Brings list and overview up to date without changing the page.
    fn refresh(&mut self) {
        let running = self.running.as_deref();
        self.sidebar.update(&self.vms, self.selected, running);
        self.sidebar.add.set_enabled(self.available);
        self.welcome.update(self.available, self.problem);
        let Some(vm) = self.selected.and_then(|i| self.vms.get(i)) else {
            return;
        };
        let notice = self
            .notice
            .as_ref()
            .filter(|(name, _, _)| *name == vm.name)
            .map(|(_, mark, text)| (*mark, *text))
            .or(self.problem.map(|text| (Mark::Warning, text)));
        let session = self.session.as_ref().filter(|s| s.task != Task::Probe);
        let mine = running == Some(vm.name.as_str());
        self.overview.update(
            vm,
            &overview::State {
                running: mine,
                stopping: mine && session.is_some_and(|s| s.stopping),
                busy: !mine && session.is_some(),
                usable: self.online,
                notice,
                has_log: self.log_of.as_deref() == Some(vm.name.as_str()),
            },
        );
    }

    fn select(&mut self, index: usize) {
        if self.fetching() {
            return self.error("Cancel the download first.");
        }
        self.selected = Some(index);
        self.library();
    }

    fn start_or_open(&mut self) {
        let Some(vm) = self.selected.and_then(|i| self.vms.get(i)) else {
            return;
        };
        if self.running.as_deref() == Some(vm.name.as_str()) {
            let ready = self.display_ready();
            self.show(Page::Console);
            return self.console_mode(match (ready, self.console.prefer_screen) {
                (true, true) => Mode::Screen,
                (false, true) => Mode::Waiting,
                _ => Mode::Text,
            });
        }
        if !self.online {
            return;
        }
        if vm.source != Source::Kernel && vm.medium.is_empty() && io::disk_is_empty(&vm.disk) {
            self.notice = Some((
                vm.name.clone(),
                Mark::Info,
                "No system installed. Choose an installation medium in Settings.",
            ));
            return self.refresh();
        }
        self.launch(Task::Guest, self.selected);
    }

    fn persist(&mut self, changed: Vec<Machine>) -> bool {
        if !self.available || changed.len() > model::MAX_MACHINES || !io::save(&self.vms, &changed)
        {
            self.error("The list of machines could not be saved. Open AVM again.");
            return false;
        }
        self.vms = changed;
        anyos_std::println!("avmmanager: library saved, {} machines", self.vms.len());
        true
    }

    /// After an installation the machine starts from its disk. The medium
    /// stays inserted until the user ejects it.
    fn prefer_disk(&mut self, name: &str) {
        let mut changed = self.vms.clone();
        let Some(vm) = changed.iter_mut().find(|vm| vm.name == name) else {
            return;
        };
        if vm.iso_first && !vm.disk.is_empty() && !io::disk_is_empty(&vm.disk) {
            vm.iso_first = false;
            self.persist(changed);
        }
    }

    // Guest output shares a pipe with messages of the worker. Only a click
    // of the user or the exit code may change how a machine starts.
    fn eject(&mut self) {
        let Some(index) = self.selected else { return };
        if self.running.as_deref() == self.vms.get(index).map(|vm| vm.name.as_str()) {
            return;
        }
        let mut changed = self.vms.clone();
        if changed.get_mut(index).is_some_and(Machine::eject_and_boot) && self.persist(changed) {
            self.notice = None;
            self.library();
        }
    }

    fn confirm_remove(&mut self) {
        let Some(vm) = self.selected.and_then(|i| self.vms.get(i)) else {
            return;
        };
        if self.running.as_deref() == Some(vm.name.as_str()) {
            return;
        }
        let name = vm.name.clone();
        ui::MessageBox::confirm(
            &tf("Remove \"{}\"?", &[&name]),
            t("Disks and installation files are kept."),
            t("Remove"),
            move || app().remove(&name),
        );
    }

    fn remove(&mut self, name: &str) {
        if self.running.as_deref() == Some(name) {
            return;
        }
        let mut changed = self.vms.clone();
        changed.retain(|vm| vm.name != name);
        if changed.len() != self.vms.len() && self.persist(changed) {
            self.library();
        }
    }

    fn fetching(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.task == Task::Fetch)
    }

    fn display_ready(&self) -> bool {
        let display = self.session.as_ref().and_then(|s| s.display.as_ref());
        display.is_some_and(|d| d.ready())
    }

    fn launch(&mut self, task: Task, index: Option<usize>) {
        if self.session.is_some() {
            return;
        }
        let vm = index.and_then(|i| self.vms.get(i));
        let session = match Session::spawn(task, vm) {
            Ok(session) => session,
            Err(e) => {
                if let Some(vm) = vm {
                    self.notice = Some((vm.name.clone(), Mark::Error, e));
                } else {
                    self.problem = Some(e);
                }
                return self.refresh();
            }
        };
        if task != Task::Probe {
            self.console.usb_choices.clear();
            self.console.lent.clear();
            self.console.output.set_text("");
            self.console.input.set_text("");
            self.log_of = vm.map(|v| v.name.clone());
        }
        if let Some(vm) = vm {
            self.notice = None;
            self.running = Some(vm.name.clone());
            self.console.import.enabled = vm.source != Source::Kernel && vm.medium.is_empty();
            self.console.prefer_screen = vm.source != Source::Kernel;
            self.console.shares_text = vm.clipboard;
            self.console.shared.clear();
            let starting = format!("{}  ·  {}", vm.name, t("Starting…"));
            self.console.wait_for(&starting);
        }
        self.watch(session);
        self.refresh();
        if task == Task::Guest {
            self.show(Page::Console);
            self.console_mode(if self.console.prefer_screen {
                Mode::Waiting
            } else {
                Mode::Text
            });
        }
    }

    fn watch(&mut self, s: Session) {
        let interval = if s.task == Task::Guest { 16 } else { 96 };
        self.session = Some(s);
        self.timer = ui::set_timer(interval, || app().poll());
    }

    fn console_mode(&mut self, mode: Mode) {
        self.release_input();
        if mode != Mode::Screen && self.console.fullscreen {
            self.win.exit_fullscreen();
        }
        self.console.show(mode, self.running.is_some());
        self.choose_pointer();
        self.title();
    }

    /// Text output of a machine that is off.
    fn show_log(&mut self) {
        self.show(Page::Console);
        self.console_mode(Mode::Text);
    }

    fn poll(&mut self) {
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let (changed, exit) = s.poll();
        let mut appeared = false;
        if let Some(mut display) = s.display.take() {
            self.console.import.poll(&display.tray);
            self.console.share_text(&display.clipboard);
            let first = !display.ready();
            if first || self.console.viewing {
                let area = self.console.backdrop.get_size();
                display.follow(area, |packet| s.send(packet));
                display.refresh(self.console.screen, area);
            }
            appeared = first && display.ready();
            s.display = Some(display);
        }
        if s.task == Task::Fetch {
            if changed {
                self.fetch.progress(&s.log);
            }
        } else if s.task != Task::Probe && changed {
            self.console.output.set_text(&s.log);
            self.console.output.set_cursor(s.log.len() as u32);
        }
        if let Some(code) = exit {
            return self.finished(code);
        }
        self.choose_pointer();
        if appeared {
            anyos_std::println!("avmmanager: guest display ready");
            if self.page.get() == Page::Console && self.console.mode == Mode::Waiting {
                self.console_mode(Mode::Screen);
            } else {
                self.title();
            }
        }
    }

    fn finished(&mut self, code: u32) {
        self.console.import.hide();
        ui::kill_timer(self.timer);
        let s = self.session.take().unwrap();
        self.choose_pointer();
        // The worker writes to a private pipe. Repeat the fixed result of the
        // self-test for diagnostics without exposing arbitrary guest output.
        let test_passed = s.task == Task::Test && code == 0 && s.log.contains("AVM TEST PASS");
        if test_passed {
            anyos_std::println!("avmmanager: AVM TEST PASS");
        }
        if code == 1 {
            for reason in s.log.lines().filter(|l| l.starts_with("AVM CAUSE ")) {
                anyos_std::println!("avmmanager: {}", reason);
            }
        }
        anyos_std::println!("avmmanager: {:?} exited {}", s.task, code);
        if s.close_after {
            drop(s);
            ui::quit();
            return;
        }
        match s.task {
            Task::Fetch => return self.download_done(&s, code),
            Task::Probe => {
                self.online =
                    code == 0 && (s.log.contains("AMD-V") || s.log.contains("Intel VT-x"));
                let memory = s.log.split_whitespace().find_map(|word| word.strip_prefix("memory="));
                if let Some(mib) = memory.and_then(|mib| mib.parse().ok()) {
                    self.computer = mib;
                }
                if !self.online && self.problem.is_none() {
                    self.problem = Some("This processor cannot run virtual machines.");
                }
                return self.refresh();
            }
            Task::Test => {
                self.refresh();
                if test_passed {
                    let text = t("Hardware test passed.");
                    return ui::MessageBox::show(ui::MessageBoxType::Info, text, None);
                }
                return self.show_log();
            }
            Task::Guest => {}
        }
        if self.console.fullscreen {
            self.win.exit_fullscreen();
        }
        let name = self.running.take().unwrap_or_default();
        if code == libavm::EXIT_DISK_NEXT {
            self.prefer_disk(&name);
        } else if code != 0 {
            self.notice = Some((name, Mark::Error, "The machine stopped with an error."));
        }
        if self.page.get() == Page::Console {
            self.library();
        } else {
            self.refresh();
        }
    }

    fn send(&self) {
        let text = look::value(self.console.input);
        if let Some(s) = self.session.as_ref() {
            if s.send(format!("{}\r", text).as_bytes()) {
                self.console.input.set_text("");
            }
        }
    }

    fn end(&mut self, close: bool) {
        if self.fetching() {
            return self.cancel_download(close);
        }
        if let Some(s) = self.session.as_mut() {
            s.close_after = close;
            if s.task == Task::Guest && s.stop() {
                self.console.wait_for(t("Turning off…"));
                if self.page.get() == Page::Console {
                    self.console_mode(Mode::Waiting);
                }
                self.refresh();
            }
        } else if close {
            ui::quit();
        }
    }
}
