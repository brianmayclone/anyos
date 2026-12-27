//! *anyOS Install-Preparation* on anyOS: puts drivers into the installer of
//! anyOS and saves it as an ISO file. The work is in `libs/libprep`, shared
//! with the program for other systems. See docs/install-preparation.md.
#![no_std]
#![no_main]

mod pages;
mod worker;

use anyos_std::{format, fs, i18n, println, shell, String, Vec};
use libanyui_client::{self as ui, Widget};
use libprep::{
    chips::{Class, CHIPS},
    release::{self, Release},
    system::{
        self,
        stick::{self, Drive},
        Error, Outcome, Plan, Target,
    },
};
use worker::{News, Order};

anyos_std::entry!(main);

pub const WIDTH: u32 = 640;
pub const HEIGHT: u32 = 620;

pub enum List {
    Loading,
    Ready { current: bool },
    Failed,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Start,
    Models(Class),
    Work,
    End,
}
pub struct App {
    pub win: ui::Window,
    pub body: ui::View,
    pub page: Page,
    pub list: List,
    pub releases: Vec<Release>,
    pub release: usize,
    /// Show all versions instead of the newest
    pub older: bool,
    /// For each entry of `CHIPS`
    pub chips: Vec<bool>,
    pub agreed: bool,
    pub target: String,
    /// Sticks that the system offers for writing, none until it can ask
    pub sticks: Vec<Drive>,
    /// Write this one instead of a file.
    pub stick: Option<Drive>,
    /// The user chose the place.
    named: bool,
    cache: String,
    /// Progress bar and text of the page that shows the work
    pub shown: Option<(ui::ProgressBar, ui::Label, ui::Label)>,
}
static mut APP: Option<App> = None;
pub fn app() -> &'static mut App {
    unsafe { (*core::ptr::addr_of_mut!(APP)).as_mut().unwrap() }
}

pub fn of(class: Class) -> impl Iterator<Item = usize> {
    (0..CHIPS.len()).filter(move |i| CHIPS[*i].class == class)
}

impl App {
    fn choice(&self) -> String {
        format!("{}/choice", self.cache)
    }
    /// The models chosen last time, or those that most computers need
    fn restore(&mut self) {
        self.chips = match fs::read_to_string(&self.choice()) {
            Ok(text) => CHIPS.iter().map(|c| text.lines().any(|l| l == c.key)).collect(),
            Err(_) => CHIPS.iter().map(|c| matches!(c.class, Class::Wifi | Class::Bluetooth | Class::Ethernet)).collect(),
        };
    }
    pub fn any_driver(&self) -> bool {
        self.chips.contains(&true)
    }
    /// Suggest a name until the user chooses one.
    pub fn suggest(&mut self) {
        if let Some(r) = self.releases.get(self.release).filter(|_| !self.named) {
            let more = if self.any_driver() { i18n::t("-with-drivers") } else { "" };
            let start = format!("{}/Downloads/anyOS-{}{more}", shell::home_folder().trim_end_matches('/'), r.version);
            // Never replace a file that the user did not choose.
            self.target = (1..100)
                .map(|n| if n == 1 { format!("{start}.iso") } else { format!("{start}-{n}.iso") })
                .find(|path| fs::stat(path, &mut [0; 7]) != 0)
                .unwrap_or_default();
        }
    }
    pub fn browse(&mut self) {
        let (folder, name) = self.target.rsplit_once('/').unwrap_or(("", &self.target));
        let wishes = ui::FilePanel { owner: self.win.id(), files: true, save: true, folder, name, title: i18n::t("Save ISO File"), kinds: "iso", ..Default::default() };
        if let Some(mut path) = wishes.run().pop() {
            if !path.to_ascii_lowercase().ends_with(".iso") {
                path.push_str(".iso");
            }
            self.target = path;
            self.named = true;
        }
    }
    pub fn loaded(&self) -> u64 {
        self.releases.get(self.release).map_or(0, |r| system::loaded(&self.cache, r))
    }
    pub fn forget(&self) {
        if let Some(r) = self.releases.get(self.release) {
            system::forget(&self.cache, r);
        }
    }
    /// Notice sticks that come and go. A chosen one that is gone is no longer
    /// the target.
    fn look(&mut self) {
        let now = stick::KERNEL.list();
        if now != self.sticks {
            if self.stick.as_ref().is_some_and(|s| !now.contains(s)) {
                self.stick = None;
            }
            self.sticks = now;
            pages::start(self);
        }
    }
    pub fn ask(&mut self) {
        self.list = List::Loading;
        if !worker::start(Order::List(self.cache.clone())) {
            self.list = List::Failed;
        }
    }
    pub fn make(&mut self) {
        let Some(release) = self.releases.get(self.release).cloned() else { return };
        let mut kept = String::new();
        for (_, c) in self.chips.iter().zip(CHIPS).filter(|(on, _)| **on) {
            kept.push_str(c.key);
            kept.push('\n');
        }
        let _ = fs::write_bytes(&self.choice(), kept.as_bytes());
        // The usual folder may be missing.
        if let Some((folder, _)) = self.target.rsplit_once('/').filter(|_| !self.named && self.stick.is_none()) {
            fs::mkdir(folder);
        }
        let chips = CHIPS.iter().zip(&self.chips).filter(|(_, on)| **on).map(|(c, _)| c).collect();
        let target = match &self.stick {
            Some(drive) => Target::Stick(drive.clone()),
            None => Target::File(self.target.clone()),
        };
        let plan = Plan { cache: self.cache.clone(), release, chips, target, sticks: stick::KERNEL };
        if worker::start(Order::Make(plan)) {
            pages::work(self);
        } else {
            pages::failed(self, Error::Full);
        }
    }
    fn hear(&mut self, news: News) {
        match news {
            News::Releases(Ok((all, current))) => {
                println!("PREP_RELEASES {}", all.len());
                self.release = release::newest(&all);
                self.releases = all;
                self.list = List::Ready { current };
                self.suggest();
                if self.page == Page::Start {
                    pages::start(self);
                }
            }
            News::Releases(Err(_)) => {
                println!("PREP_OFFLINE");
                self.list = List::Failed;
                if self.page == Page::Start {
                    pages::start(self);
                }
            }
            News::Made(Ok(Outcome { added, missing })) => {
                println!("PREP_DONE {} {}", added, self.stick.as_ref().map_or(&self.target, |s| &s.id));
                pages::done(self, added, &missing);
            }
            News::Made(Err(Error::Stopped)) => pages::start(self),
            News::Made(Err(e)) => {
                println!("PREP_FAILED {:?}", e);
                pages::failed(self, e);
            }
        }
    }
}

fn main() {
    if !ui::init() {
        return;
    }
    i18n::init();
    let win = ui::Window::new_with_flags("Install-Preparation", -1, -1, WIDTH, HEIGHT, ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE);
    let body = ui::View::new();
    body.set_dock(ui::DOCK_FILL);
    body.set_color(ui::theme::colors().window_bg);
    win.add(&body);
    let mut new = App {
        win,
        body,
        page: Page::Start,
        list: List::Loading,
        releases: Vec::new(),
        release: 0,
        older: false,
        chips: Vec::new(),
        agreed: false,
        target: String::new(),
        sticks: Vec::new(),
        stick: None,
        named: false,
        cache: format!("{}/.cache/install-preparation", shell::home_folder().trim_end_matches('/')),
        shown: None,
    };
    new.restore();
    let online = libhttp_client::init();
    unsafe { *core::ptr::addr_of_mut!(APP) = Some(new) };
    if online {
        app().ask();
    } else {
        app().list = List::Failed;
    }
    pages::start(app());
    ui::set_timer(100, || {
        let app = app();
        if let Some(news) = worker::news() {
            app.hear(news);
        }
        if app.page == Page::Work {
            pages::progress(app);
        }
    });
    ui::set_timer(1500, || {
        let app = app();
        if app.page == Page::Start {
            app.look();
        }
    });
    win.on_close(|_| ui::quit());
    ui::run();
    worker::finish();
}
