//! The guided steps: state, appearance and what a click does
use crate::{
    job::{self, Event, Failure, Plan, Stage, Target},
    net::{self, Stop},
    paint::{area, Align, Area, Canvas, Face},
    release::{self, Kept, Release},
    stick::{self, Drive},
};
use libprep::chips::{Class, Tested, CHIPS};
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
use Align::*;
use Face::*;

pub const W: f32 = 640.0;
pub const H: f32 = 660.0;
/// Everything above the buttons
const FOOT: f32 = H - 72.0;
const HERO: f32 = 156.0;
const BODY: f32 = HERO + 104.0;
const EDGE: f32 = 40.0;

macro_rules! art {
    ($path:literal) => {
        include_str!(concat!("../../../assets/icons/", $path))
    };
}

#[path = "page_cards.rs"]
mod cards_page;

/// Calm background of the pages, after the welcome scene of anyOS
const SCENE: &str = include_str!("../scene.svg");

static GERMAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
pub fn language(german: bool) {
    let _ = GERMAN.set(german);
}
fn german() -> bool {
    *GERMAN.get().unwrap_or(&false)
}
fn t(en: &'static str, de: &'static str) -> &'static str {
    if german() { de } else { en }
}
fn size(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    let text = if gb >= 100.0 { format!("{gb:.0} GB") } else if gb >= 1.0 { format!("{gb:.1} GB") } else { format!("{:.0} MB", bytes as f64 / 1e6) };
    if german() { text.replace('.', ",") } else { text }
}
/// Whole gigabytes, as printed on sticks
fn at_least(bytes: u64) -> String {
    format!("{} GB", bytes.div_ceil(1_000_000_000))
}
fn day(date: &str) -> String {
    let mut p = date.split('-');
    let (y, m, d) = (p.next().unwrap_or(""), p.next().unwrap_or(""), p.next().unwrap_or(""));
    if german() { format!("{d}.{m}.{y}") } else { date.into() }
}

struct Colors {
    back: u32,
    text: u32,
    soft: u32,
    faint: u32,
    card: u32,
    border: u32,
    hover: u32,
    accent: u32,
    strong: u32,
    red: u32,
}
const LIGHT: Colors = Colors { back: 0xFFF5F5F7, text: 0xFF1D1D1F, soft: 0xFF6E6E73, faint: 0xFFB4B4BA, card: 0xFFFFFFFF, border: 0xFFE2E2E7, hover: 0xFFF0F4FA, accent: 0xFF007AFF, strong: 0xFF0066D6, red: 0xFFD70015 };
const DARK: Colors = Colors { back: 0xFF1E1E1E, text: 0xFFE6E6E6, soft: 0xFF9A9A9F, faint: 0xFF5A5A5E, card: 0xFF2A2A2A, border: 0xFF3A3A3A, hover: 0xFF333436, accent: 0xFF0A84FF, strong: 0xFF3D9DFF, red: 0xFFFF6961 };

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Welcome,
    Version,
    Rights,
    Classes,
    Chips(Class),
    Target,
    Erase,
    Work,
    Done,
    Failed,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Next,
    Back,
    Skip,
    Cancel,
    Quit,
    Retry,
    Release(usize),
    Forget(usize),
    /// Show or hide everything but the newest version
    Older,
    Agree,
    Class(Class),
    Open(Class),
    Chip(usize),
    /// Driver of a graphics card of this computer
    Card(usize),
    ToFile,
    Browse,
    Drive(usize),
    Erase,
    Show,
}
pub struct Hit {
    pub area: Area,
    pub action: Action,
    /// Can be used
    pub on: bool,
    /// Chosen or not, for what can be chosen
    pub chosen: Option<bool>,
    /// What stands there
    pub said: Vec<String>,
    /// Top and height within a list
    place: Option<(f32, f32)>,
}

enum List {
    Loading,
    Ready { current: bool },
    Failed,
}
/// What other threads report
enum News {
    Releases(Result<(Vec<Release>, bool), net::Error>),
    Drives(Vec<Drive>),
    /// What Microsoft offers for the card with this number
    Offers(usize, Result<Vec<libprep::graphics::Entry>, net::Error>),
    Chosen(Option<PathBuf>),
    /// From the run with this number
    Job(u32, Event),
}
pub struct Pages {
    pub page: Page,
    pub dark: bool,
    cache: PathBuf,
    seen: Vec<Page>,
    list: List,
    releases: Vec<Release>,
    release: usize,
    older: bool,
    /// Newest version of the last run
    known: String,
    kept: Vec<bool>,
    agreed: bool,
    chips: BTreeSet<usize>,
    cards: Vec<cards_page::Row>,
    looked: bool,
    drives: Vec<Drive>,
    /// Without one the target is a file
    drive: Option<Drive>,
    to_file: bool,
    file: PathBuf,
    named: bool,
    choosing: bool,
    erase: bool,
    stage: Stage,
    part: f32,
    shown: f32,
    begin: Instant,
    result: (usize, Vec<String>),
    failure: Failure,
    stop: Stop,
    run: u32,
    job: Option<std::thread::JoinHandle<()>>,
    /// Counts the pages that were shown
    pub visit: u64,
    /// What stands on the page outside of `hits`, the title first
    pub texts: Vec<String>,
    /// Height of the visible part of a list
    view: f32,
    pub scroll: f32,
    pub reach: f32,
    pub hits: Vec<Hit>,
    pub mouse: (f32, f32),
    pub focus: Option<Action>,
    news: mpsc::Receiver<News>,
    tell: mpsc::Sender<News>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

const CLASSES: [Class; 5] = [Class::Wifi, Class::Bluetooth, Class::Ethernet, Class::Input, Class::Storage];
fn of(class: Class) -> impl Iterator<Item = usize> {
    CHIPS.iter().enumerate().filter(move |(_, c)| c.class == class).map(|(i, _)| i)
}
fn name(class: Class) -> &'static str {
    match class {
        Class::Wifi => t("Wi-Fi", "WLAN"),
        Class::Bluetooth => "Bluetooth",
        Class::Ethernet => t("Wired network", "Netzwerk mit Kabel"),
        Class::Input => t("Touchpad", "Touchpad"),
        Class::Storage => t("Storage controllers", "Speichercontroller"),
    }
}
fn about(class: Class) -> &'static str {
    match class {
        Class::Wifi => "Intel, Realtek, MediaTek, Qualcomm, Broadcom",
        Class::Bluetooth => "Intel, Realtek, MediaTek, Qualcomm, Broadcom",
        Class::Ethernet => "Realtek, Intel",
        Class::Input => t("For notebooks with Intel processors", "Für Notebooks mit Intel-Prozessor"),
        Class::Storage => t("For additional disks, not for the one with anyOS", "Für weitere Laufwerke, nicht für das mit anyOS"),
    }
}
fn icon(class: Class) -> &'static str {
    match class {
        Class::Wifi => include_str!("../wifi.svg"),
        Class::Bluetooth => art!("devices/bluetooth.svg"),
        Class::Ethernet => art!("devices/network.svg"),
        Class::Input => art!("devices/mouse.svg"),
        Class::Storage => art!("devices/storage.svg"),
    }
}

impl Pages {
    pub fn new(cache: PathBuf, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (tell, news) = mpsc::channel();
        let kept: serde_json::Value = std::fs::read_to_string(cache.join("state.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let chips = match kept["drivers"].as_array() {
            Some(a) => CHIPS.iter().enumerate().filter(|(_, c)| a.iter().any(|k| k == c.key)).map(|(i, _)| i).collect(),
            None => [Class::Wifi, Class::Bluetooth, Class::Ethernet].into_iter().flat_map(of).collect(),
        };
        let mut new = Self {
            page: Page::Welcome,
            dark: false,
            cache,
            seen: Vec::new(),
            list: List::Loading,
            releases: Vec::new(),
            release: 0,
            older: false,
            known: kept["newest"].as_str().unwrap_or("").into(),
            kept: Vec::new(),
            agreed: false,
            chips,
            cards: Vec::new(),
            looked: false,
            drives: Vec::new(),
            drive: None,
            to_file: true,
            file: PathBuf::new(),
            named: false,
            choosing: false,
            erase: false,
            stage: Stage::Installer,
            part: 0.0,
            shown: 0.0,
            begin: Instant::now(),
            result: (0, Vec::new()),
            failure: Failure::Stopped,
            stop: Stop::default(),
            run: 0,
            job: None,
            visit: 0,
            texts: Vec::new(),
            view: 0.0,
            scroll: 0.0,
            reach: 0.0,
            hits: Vec::new(),
            mouse: (-1.0, -1.0),
            focus: None,
            news,
            tell,
            wake,
        };
        new.ask();
        new
    }
    fn send(&self) -> impl Fn(News) + Send + Clone + 'static {
        let (tell, wake) = (self.tell.clone(), self.wake.clone());
        move |n| {
            let _ = tell.send(n);
            wake();
        }
    }
    fn ask(&mut self) {
        self.list = List::Loading;
        let (send, cache) = (self.send(), self.cache.clone());
        std::thread::spawn(move || send(News::Releases(release::list(&cache))));
    }
    fn remember(&self) {
        let newest = self.releases.get(release::newest(&self.releases)).map_or(self.known.clone(), |r| r.tag.clone());
        let drivers: Vec<_> = self.chips.iter().map(|i| CHIPS[*i].key).collect();
        let _ = std::fs::write(self.cache.join("state.json"), serde_json::json!({ "newest": newest, "drivers": drivers }).to_string());
    }
    fn look(&mut self) {
        self.kept = self.releases.iter().map(|r| r.kept(&self.cache)).collect();
    }
    /// Take what other threads found. True if the picture changes.
    pub fn poll(&mut self) -> bool {
        let mut any = false;
        while let Ok(n) = self.news.try_recv() {
            any = true;
            match n {
                News::Releases(Ok((all, current))) => {
                    self.release = release::newest(&all);
                    self.releases = all;
                    self.list = List::Ready { current };
                    self.look();
                }
                News::Releases(Err(_)) => self.list = List::Failed,
                News::Drives(all) => {
                    if self.page == Page::Target {
                        // A stick that was pulled out is no target any more.
                        if self.drive.as_ref().is_some_and(|d| !all.contains(d)) {
                            self.drive = None;
                            self.to_file = true;
                        }
                        any = all != self.drives;
                        self.drives = all;
                    }
                }
                News::Offers(i, found) => self.offered(i, found),
                News::Chosen(path) => {
                    self.choosing = false;
                    if let Some(p) = path {
                        self.file = p;
                        self.named = true;
                        self.to_file = true;
                    }
                }
                // A cancelled run may still report.
                News::Job(run, _) if run != self.run => {}
                News::Job(_, Event::At(stage, part)) => (self.stage, self.part) = (stage, self.part.max(part)),
                News::Job(_, Event::Done(n, missing)) => {
                    self.result = (n, missing);
                    self.go(Page::Done);
                }
                News::Job(_, Event::Failed(e)) => {
                    self.failure = e;
                    self.go(Page::Failed);
                }
            }
        }
        any
    }
    /// The picture moves by itself.
    pub fn moving(&self) -> bool {
        self.page == Page::Work || self.page == Page::Version && matches!(self.list, List::Loading)
    }
    fn go(&mut self, page: Page) {
        self.page = page;
        self.visit += 1;
        self.scroll = 0.0;
        self.focus = None;
        if page == Page::Classes {
            self.look_for_cards();
        }
        if page == Page::Target {
            if !self.named {
                let folder = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_default();
                let more = if self.chips.is_empty() && self.wanted().is_empty() { "" } else { t("-with-drivers", "-mit-Treibern") };
                self.file = folder.join(format!("anyOS-{}{more}.iso", self.releases[self.release].version));
            }
            let send = self.send();
            // Look for sticks as long as the page is there.
            let left = self.tell.clone();
            std::thread::spawn(move || {
                let _ = left;
                for _ in 0..600 {
                    send(News::Drives(stick::list()));
                    std::thread::sleep(Duration::from_secs(2));
                }
            });
        }
    }
    fn forward(&mut self, page: Page) {
        self.seen.push(self.page);
        self.go(page);
    }
    fn plan(&self) -> Plan {
        Plan {
            cache: self.cache.clone(),
            release: self.releases[self.release].clone(),
            chips: self.chips.iter().map(|i| &CHIPS[*i]).collect(),
            graphics: self.wanted(),
            target: match &self.drive {
                Some(d) if !self.to_file => Target::Stick(d.clone()),
                _ => Target::File(self.file.clone()),
            },
        }
    }
    fn start(&mut self) {
        self.remember();
        (self.part, self.shown, self.begin, self.stop) = (0.0, 0.0, Instant::now(), Stop::default());
        self.stage = Stage::Installer;
        self.go(Page::Work);
        let (plan, stop, send) = (self.plan(), self.stop.clone(), self.send());
        let send = std::sync::Mutex::new(send);
        self.run += 1;
        let (run, before) = (self.run, self.job.take());
        self.job = Some(std::thread::spawn(move || {
            // A cancelled run may still wait for the network. Both use the
            // same files.
            if let Some(b) = before {
                let _ = b.join();
            }
            job::run(&plan, &stop, &|e| (send.lock().unwrap())(News::Job(run, e)));
        }));
    }
    /// Stop and let the job clear away what is not complete.
    pub fn close(&self) {
        self.stop.set();
        for _ in 0..30 {
            if self.job.as_ref().is_none_or(|j| j.is_finished()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    /// Back to the choice of the target
    fn again(&mut self) {
        self.seen.retain(|p| *p != Page::Erase && *p != Page::Target);
        self.go(Page::Target);
    }
    /// Label of the main button and whether it can be used
    fn main(&self) -> Option<(&'static str, Action, bool)> {
        let next = t("Continue", "Weiter");
        Some(match self.page {
            Page::Welcome => (t("Get started", "Los geht’s"), Action::Next, true),
            Page::Version => match self.list {
                List::Failed => (t("Try again", "Erneut versuchen"), Action::Retry, true),
                _ => (next, Action::Next, !self.releases.is_empty() && matches!(self.list, List::Ready { .. })),
            },
            Page::Rights => (next, Action::Next, self.agreed),
            Page::Classes => (next, Action::Next, true),
            Page::Chips(_) => (t("Done", "Fertig"), Action::Back, true),
            Page::Target if self.to_file => (t("Create ISO", "ISO erstellen"), Action::Next, true),
            Page::Target => (next, Action::Next, self.drive.is_some()),
            Page::Erase => (t("Erase and write", "Löschen und schreiben"), Action::Next, self.erase),
            Page::Work => return None,
            Page::Done => (t("Finish", "Fertig"), Action::Quit, true),
            Page::Failed => (t("Try again", "Erneut versuchen"), Action::Retry, true),
        })
    }
    pub fn enter(&self) -> Option<Action> {
        self.focus.or_else(|| self.main().filter(|m| m.2).map(|m| m.1))
    }
    /// True if the program ends. The page may have changed.
    pub fn act(&mut self, action: Action) -> bool {
        match action {
            Action::Next => match self.page {
                Page::Welcome => self.forward(Page::Version),
                Page::Version => self.forward(if self.agreed { Page::Classes } else { Page::Rights }),
                Page::Rights => self.forward(Page::Classes),
                Page::Classes => self.forward(Page::Target),
                Page::Target if !self.to_file => {
                    self.erase = false;
                    self.forward(Page::Erase);
                }
                Page::Target | Page::Erase => self.start(),
                _ => {}
            },
            Action::Back => {
                if let Some(p) = self.seen.pop() {
                    self.go(p);
                }
            }
            Action::Skip => {
                self.chips.clear();
                self.cards.iter_mut().for_each(|r| r.on = false);
                self.forward(Page::Target);
            }
            Action::Cancel => {
                self.stop.set();
                self.run += 1;
                self.again();
            }
            Action::Quit => return true,
            Action::Retry if self.page == Page::Version => self.ask(),
            Action::Retry => self.again(),
            Action::Release(i) => self.release = i,
            Action::Forget(i) => {
                self.releases[i].forget(&self.cache);
                self.look();
            }
            Action::Older => {
                self.older ^= true;
                self.scroll = 0.0;
                if !self.older {
                    self.release = release::newest(&self.releases);
                }
            }
            Action::Agree => self.agreed ^= true,
            Action::Class(c) => {
                if of(c).any(|i| self.chips.contains(&i)) {
                    self.chips.retain(|i| CHIPS[*i].class != c);
                } else {
                    self.chips.extend(of(c));
                }
            }
            Action::Open(c) => self.forward(Page::Chips(c)),
            Action::Chip(i) => {
                if !self.chips.remove(&i) {
                    self.chips.insert(i);
                }
            }
            Action::Card(i) => self.cards[i].on ^= true,
            Action::ToFile => self.to_file = true,
            Action::Drive(i) => {
                self.drive = self.drives.get(i).cloned();
                self.to_file = self.drive.is_none();
            }
            Action::Browse if !self.choosing => {
                self.choosing = true;
                let send = self.send();
                let dialog = rfd::FileDialog::new().add_filter("ISO", &["iso"]);
                let dialog = dialog.set_directory(self.file.parent().unwrap_or(std::path::Path::new(".")));
                let dialog = dialog.set_file_name(self.file.file_name().unwrap_or_default().to_string_lossy());
                // Only the main thread may show dialogs on macOS.
                if cfg!(target_os = "macos") {
                    send(News::Chosen(dialog.save_file()));
                } else {
                    std::thread::spawn(move || send(News::Chosen(dialog.save_file())));
                }
            }
            Action::Browse => {}
            Action::Erase => self.erase ^= true,
            Action::Show => {
                let folder = self.file.parent().unwrap_or(std::path::Path::new(".")).to_path_buf();
                let program = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
                let _ = std::process::Command::new(program).arg(folder).spawn();
            }
        }
        false
    }

    fn colors(&self) -> &'static Colors {
        if self.dark { &DARK } else { &LIGHT }
    }
    fn hot(&self, a: Area) -> bool {
        a.has(self.mouse.0, self.mouse.1)
    }
    fn hit(&mut self, area: Area, action: Action) {
        self.hits.push(Hit { area, action, on: true, chosen: None, said: Vec::new(), place: None });
    }
    /// Give what was written to the hits it stands in, from `first` on.
    fn gather(&mut self, c: &mut Canvas, first: usize) {
        for ((x, y), text) in std::mem::take(&mut c.words) {
            let text = text.replace("  ·  ", ", ");
            match self.hits[first..].iter_mut().rev().find(|h| h.area.has(x, y)) {
                Some(h) => h.said.push(text),
                None => self.texts.push(text),
            }
        }
    }
    /// Move the keyboard to something and bring it into view.
    pub fn show(&mut self, action: Action) {
        self.focus = Some(action);
        if let Some((y, h)) = self.hits.iter().find(|h| h.action == action).and_then(|h| h.place) {
            self.scroll = self.scroll.min(y - 2.0).max(y + h + 2.0 - self.view).clamp(0.0, self.reach);
        }
    }
    fn link(&mut self, c: &mut Canvas, text: &str, x: f32, y: f32, align: Align, action: Action) {
        let w = c.width(text, Regular, 14.0);
        let a = area(if align == Right { x - w } else if align == Center { x - w / 2.0 } else { x }, y - 13.0, w, 26.0);
        let col = self.colors();
        c.text(text, x, y, Regular, 14.0, align, if self.hot(a) { col.strong } else { col.accent });
        if self.focus == Some(action) {
            c.frame(a.grow(4.0), 8.0, 2.0, col.accent);
        }
        self.hit(a.grow(4.0), action);
    }
    fn heading(&self, c: &mut Canvas, symbol: &'static str, title: &str, note: &str) {
        let col = self.colors();
        c.picture(SCENE, area(0.0, 0.0, W, HERO));
        c.picture(symbol, area(W / 2.0 - 46.0, HERO / 2.0 - 46.0, 92.0, 92.0));
        c.text(title, W / 2.0, HERO + 34.0, Bold, 24.0, Center, col.text);
        c.block(note, W / 2.0, HERO + 54.0, W - 2.0 * EDGE, 14.0, Center, col.soft);
    }
    fn mark(&self, c: &mut Canvas, x: f32, y: f32, on: bool, round: bool) {
        let col = self.colors();
        let a = area(x - 10.0, y - 10.0, 20.0, 20.0);
        let r = if round { 10.0 } else { 6.0 };
        if on {
            c.fill(a, r, col.accent);
            if round {
                c.fill(area(x - 4.0, y - 4.0, 8.0, 8.0), 4.0, 0xFFFFFFFF);
            } else {
                c.line(&[(x - 4.5, y + 0.3), (x - 1.3, y + 3.6), (x + 4.7, y - 3.4)], 2.0, 0xFFFFFFFF);
            }
        } else {
            c.fill(a, r, col.card);
            c.frame(a, r, 1.5, col.faint);
        }
    }
    /// Background of a list entry
    fn row(&mut self, c: &mut Canvas, a: Area, on: bool, action: Action) {
        let col = self.colors();
        c.fill(a, 12.0, if self.hot(a) { col.hover } else { col.card });
        let focus = self.focus == Some(action);
        c.frame(a, 12.0, if on || focus { 2.0 } else { 1.0 }, if on || focus { col.accent } else { col.border });
        self.hit(a, action);
        self.hits.last_mut().unwrap().chosen = Some(on);
    }
    /// A list that scrolls. `paint` gets the row and its place.
    fn rows(&mut self, c: &mut Canvas, top: f32, bottom: f32, n: usize, height: f32, paint: &mut dyn FnMut(&mut Self, &mut Canvas, usize, Area)) {
        let step = height + 8.0;
        let view = bottom - top;
        self.view = view;
        self.reach = (n as f32 * step - 8.0 + 4.0 - view).max(0.0);
        self.scroll = self.scroll.clamp(0.0, self.reach);
        let col = self.colors();
        let mut inner = Canvas::new(c.shop, W, view, c.scale);
        let mouse = self.mouse;
        let inside = mouse.1 >= top && mouse.1 < bottom;
        self.mouse = if inside { (mouse.0, mouse.1 - top) } else { (-1.0, -1.0) };
        // The title comes before what is in the list.
        self.gather(c, 0);
        let before = self.hits.len();
        for i in 0..n {
            let y = 2.0 + i as f32 * step - self.scroll;
            // Also what is out of view, for the keyboard and screen readers
            let first = self.hits.len();
            paint(self, &mut inner, i, area(EDGE, y, W - 2.0 * EDGE, height));
            self.gather(&mut inner, first);
            // "Details" alone does not say of what.
            for i in first + 1..self.hits.len() {
                let a = self.hits[i].area;
                let (x, y) = (a.x + a.w / 2.0, a.y + a.h / 2.0);
                let row = self.hits[first..i].iter().find(|h| h.chosen.is_some() && h.area.has(x, y));
                if let Some(title) = row.and_then(|h| h.said.first().cloned()) {
                    self.hits[i].said.push(title);
                }
            }
            for h in &mut self.hits[first..] {
                h.place = Some((2.0 + i as f32 * step, height));
            }
        }
        // Only what is visible can be clicked.
        for h in &mut self.hits[before..] {
            let end = (h.area.y + h.area.h).min(view);
            h.area.y = h.area.y.max(0.0);
            h.area.h = (end - h.area.y).max(0.0);
            h.area.y += top;
        }
        self.mouse = mouse;
        c.put(&inner.map, 0.0, top, 1.0);
        if self.reach > 0.0 {
            let long = view * view / (view + self.reach);
            let at = top + (view - long) * self.scroll / self.reach;
            c.fill(area(W - 16.0, at, 5.0, long), 2.5, col.faint);
        }
    }

    pub fn draw(&mut self, c: &mut Canvas) {
        self.hits.clear();
        self.texts.clear();
        self.reach = 0.0;
        let col = self.colors();
        c.fill(area(0.0, 0.0, W, H), 0.0, col.back);
        match self.page {
            Page::Welcome => self.welcome(c),
            Page::Version => self.version(c),
            Page::Rights => self.rights(c),
            Page::Classes => self.classes(c),
            Page::Chips(class) => self.one_class(c, class),
            Page::Target => self.target(c),
            Page::Erase => self.confirm(c),
            Page::Work => self.work(c),
            Page::Done => self.done(c),
            Page::Failed => self.failed(c),
        }
        self.footer(c);
        self.gather(c, 0);
    }
    fn footer(&mut self, c: &mut Canvas) {
        let col = self.colors();
        let y = FOOT + 36.0;
        if let Some((text, action, on)) = self.main() {
            let red = self.page == Page::Erase;
            let a = area(W / 2.0 - 115.0, y - 19.0, 230.0, 38.0);
            let fill = match (on, red) {
                (false, _) => col.border,
                (_, true) => col.red,
                _ if self.hot(a) => col.strong,
                _ => col.accent,
            };
            c.fill(a, 10.0, fill);
            let ink = if !on { col.faint } else if red && self.dark { 0xFF1E1E1E } else { 0xFFFFFFFF };
            c.text(text, W / 2.0, y, Bold, 14.5, Center, ink);
            if self.focus == Some(action) && on {
                c.frame(a.grow(4.0), 13.0, 2.0, col.accent);
            }
            self.hit(a, action);
            self.hits.last_mut().unwrap().on = on;
        }
        match self.page {
            Page::Version | Page::Rights | Page::Classes | Page::Target | Page::Erase => self.link(c, t("Back", "Zurück"), EDGE, y, Left, Action::Back),
            Page::Work if self.stage != Stage::Permission => self.link(c, t("Cancel", "Abbrechen"), W / 2.0, y, Center, Action::Cancel),
            Page::Failed => self.link(c, t("Quit", "Beenden"), EDGE, y, Left, Action::Quit),
            Page::Done if self.to_file => self.link(c, t("Open folder", "Ordner öffnen"), EDGE, y, Left, Action::Show),
            _ => {}
        }
        if matches!(self.page, Page::Rights | Page::Classes) {
            self.link(c, t("Without drivers", "Ohne Treiber"), W - EDGE, y, Right, Action::Skip);
        }
    }

    fn welcome(&mut self, c: &mut Canvas) {
        let col = self.colors();
        let height = 372.0;
        c.picture(art!("scenes/welcome.svg"), area(0.0, 0.0, W, height));
        c.text(t("Hello", "Hallo"), W / 2.0, 178.0, Light, 80.0, Center, 0xFFFFFFFF);
        c.text(t("Prepare your anyOS installation", "Deine anyOS-Installation vorbereiten"), W / 2.0, height + 38.0, Bold, 24.0, Center, col.text);
        let text = t(
            "Some computers need drivers that anyOS may not include. This program fetches them directly from Microsoft, adds them to the installer and writes everything to a USB stick or into an ISO file.",
            "Manche Computer brauchen Treiber, die anyOS nicht mitliefern darf. Dieses Programm holt sie direkt von Microsoft, ergänzt damit das Installationsprogramm und schreibt alles auf einen USB-Stick oder in eine ISO-Datei.",
        );
        c.block(text, W / 2.0, height + 66.0, W - 2.0 * EDGE - 20.0, 15.0, Center, col.soft);
    }
    fn version(&mut self, c: &mut Canvas) {
        let new = !self.known.is_empty() && self.releases.get(release::newest(&self.releases)).is_some_and(|r| release::newer(&r.tag, &self.known));
        let testing = self.releases.get(self.release).is_some_and(|r| r.preview);
        let note = match self.list {
            _ if testing => t("Testing: only for a computer without important data.", "Testing: nur auf einem Rechner ohne wichtige Daten."),
            List::Ready { current: false } => t("No connection. These versions were known last time.", "Keine Verbindung. Diese Versionen waren zuletzt bekannt."),
            _ if new => t("A new version has been released since last time.", "Seit dem letzten Mal ist eine neue Version erschienen."),
            _ => t("The newest one is already selected.", "Die neueste ist bereits ausgewählt."),
        };
        self.heading(c, art!("devices/system.svg"), t("Choose a version of anyOS", "Welche Version von anyOS?"), if matches!(self.list, List::Ready { .. }) { note } else { "" });
        let col = self.colors();
        match self.list {
            List::Loading => {
                let turn = self.begin.elapsed().as_secs_f32();
                c.arc(W / 2.0, BODY + 90.0, 16.0, turn, 0.3, 3.5, col.accent);
                c.text(t("Looking for versions…", "Versionen werden gesucht …"), W / 2.0, BODY + 134.0, Regular, 14.0, Center, col.soft);
            }
            List::Failed => {
                let text = t("The versions could not be loaded. Check your internet connection.", "Die Versionen konnten nicht geladen werden. Prüfe deine Internetverbindung.");
                c.block(text, W / 2.0, BODY + 60.0, 400.0, 15.0, Center, col.soft);
            }
            List::Ready { .. } => {
                let newest = release::newest(&self.releases);
                // The newest first, the others only on request
                let mut order = vec![newest];
                if self.older {
                    order.extend((0..self.releases.len()).filter(|i| *i != newest));
                }
                let more = self.releases.len() > 1;
                let end = if !more { FOOT } else if self.older { FOOT - 34.0 } else { BODY + 56.0 };
                if more {
                    let text = if self.older { t("Only the newest version", "Nur die neueste Version") } else if self.releases.iter().any(|r| r.preview) {
                        t("Older and Testing versions", "Ältere und Testing-Versionen")
                    } else {
                        t("Older versions", "Ältere Versionen")
                    };
                    self.link(c, text, W / 2.0, end + 20.0, Center, Action::Older);
                }
                self.rows(c, BODY - 10.0, end, order.len(), 60.0, &mut |s, c, n, a| {
                    let (col, i) = (s.colors(), order[n]);
                    let (r, on) = (s.releases[i].clone(), s.release == i);
                    s.row(c, a, on, Action::Release(i));
                    let y = a.y + a.h / 2.0;
                    s.mark(c, a.x + 28.0, y, on, true);
                    let title = format!("anyOS {}", r.version);
                    c.text(&title, a.x + 54.0, y - 10.0, Bold, 15.0, Left, col.text);
                    let mut x = a.x + 54.0 + c.width(&title, Bold, 15.0) + 10.0;
                    for (show, text) in [(i == newest, t("Newest", "Neueste")), (r.preview, "Testing")] {
                        if show {
                            let w = c.width(text, Bold, 11.0) + 14.0;
                            c.fill(area(x, y - 19.0, w, 18.0), 9.0, if i == newest { col.accent } else { col.border });
                            c.text(text, x + w / 2.0, y - 10.0, Bold, 11.0, Center, if i == newest { 0xFFFFFFFF } else { col.soft });
                            x += w + 6.0;
                        }
                    }
                    let kept = s.kept.get(i) == Some(&true);
                    let begun = if kept { 0 } else { r.begun(&s.cache) * 100 / r.bytes.max(1) };
                    let more = if r.preview {
                        t("only for a computer without important data", "nur auf einem Rechner ohne wichtige Daten").into()
                    } else if kept { t("already downloaded", "bereits geladen").into() } else if begun > 0 { format!("{begun} % {}", t("downloaded", "geladen")) } else { String::new() };
                    let line = [day(&r.date), size(r.bytes), more].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  ");
                    c.text(&line, a.x + 54.0, y + 12.0, Regular, 13.0, Left, col.soft);
                    if kept || begun > 0 {
                        s.link(c, t("Remove", "Entfernen"), a.x + a.w - 18.0, y, Right, Action::Forget(i));
                    }
                });
            }
        }
    }
    fn rights(&mut self, c: &mut Canvas) {
        self.heading(c, art!("devices/security.svg"), t("Drivers from other makers", "Treiber anderer Hersteller"), t("Please read this before you choose.", "Bitte lies das, bevor du auswählst."));
        let col = self.colors();
        let text = t(
            "The drivers belong to the makers of the devices. anyOS neither contains them nor passes them on. This program loads them for you from the Microsoft Update Catalog. The terms of Microsoft and of the makers apply.",
            "Die Treiber gehören den Herstellern der Geräte. anyOS enthält sie nicht und gibt sie nicht weiter. Dieses Programm lädt sie für dich aus dem Microsoft Update Catalog. Es gelten die Bedingungen von Microsoft und der Hersteller.",
        );
        let mut y = BODY + c.block(text, EDGE + 20.0, BODY, W - 2.0 * EDGE - 40.0, 14.5, Left, col.text) + 14.0;
        let text = t(
            "Only drivers with a valid Microsoft signature are used. Even so, many of them have never been tried with anyOS on the real device.",
            "Verwendet werden nur Treiber mit gültiger Signatur von Microsoft. Trotzdem hat viele davon noch niemand mit anyOS am echten Gerät ausprobiert.",
        );
        y += c.block(text, EDGE + 20.0, y, W - 2.0 * EDGE - 40.0, 14.5, Left, col.text) + 24.0;
        let a = area(EDGE, y, W - 2.0 * EDGE, 70.0);
        self.row(c, a, self.agreed, Action::Agree);
        self.mark(c, a.x + 28.0, a.y + 35.0, self.agreed, false);
        let text = t(
            "I confirm that I have the rights and licenses needed to use these drivers and add them to my installer.",
            "Ich bestätige, dass ich die nötigen Rechte und Lizenzen habe, diese Treiber zu nutzen und meinem Installationsmedium hinzuzufügen.",
        );
        c.block(text, a.x + 54.0, a.y + 14.0, a.w - 74.0, 14.0, Left, col.text);
    }
    fn classes(&mut self, c: &mut Canvas) {
        self.heading(c, art!("files/package.svg"), t("Which drivers do you need?", "Welche Treiber brauchst du?"), t("If you are not sure, leave the selection as it is.", "Wenn du unsicher bist, lass die Auswahl einfach so."));
        self.rows(c, BODY - 14.0, FOOT + 4.0, self.cards.len() + CLASSES.len(), 58.0, &mut |s, c, i, a| {
            let col = s.colors();
            let Some(i) = i.checked_sub(s.cards.len()) else { return s.card(c, i, a) };
            let class = CLASSES[i];
            let (all, some) = (of(class).count(), of(class).filter(|i| s.chips.contains(i)).count());
            s.row(c, a, some > 0, Action::Class(class));
            let y = a.y + a.h / 2.0;
            s.mark(c, a.x + 28.0, y, some > 0, false);
            c.picture(icon(class), area(a.x + 52.0, y - 19.0, 38.0, 38.0));
            c.text(name(class), a.x + 104.0, y - 10.0, Bold, 15.0, Left, col.text);
            c.text(about(class), a.x + 104.0, y + 11.0, Regular, 13.0, Left, col.soft);
            let count = if some == all || some == 0 { t("Details", "Details").to_string() } else if german() { format!("{some} von {all}") } else { format!("{some} of {all}") };
            s.link(c, &count, a.x + a.w - 34.0, y, Right, Action::Open(class));
            let x = a.x + a.w - 22.0;
            c.line(&[(x - 2.5, y - 5.0), (x + 2.5, y), (x - 2.5, y + 5.0)], 1.8, col.accent);
        });
    }
    fn one_class(&mut self, c: &mut Canvas, class: Class) {
        self.heading(c, if class == Class::Wifi { include_str!("../wifi-white.svg") } else { icon(class) }, name(class), t("Choose the makers and models you need.", "Wähle die Hersteller und Modelle, die du brauchst."));
        let all: Vec<_> = of(class).collect();
        self.rows(c, BODY - 14.0, FOOT, all.len(), 46.0, &mut |s, c, n, a| {
            let col = s.colors();
            let i = all[n];
            let on = s.chips.contains(&i);
            s.row(c, a, on, Action::Chip(i));
            let y = a.y + a.h / 2.0;
            s.mark(c, a.x + 26.0, y, on, false);
            c.text(CHIPS[i].name, a.x + 50.0, y, Regular, 14.5, Left, col.text);
            let tested = match CHIPS[i].tested {
                Tested::Device => t("Tried on the device", "Am Gerät geprüft"),
                Tested::Emulated => t("Tried in simulation", "Nur simuliert geprüft"),
                Tested::No => t("Not tried yet", "Noch nicht geprüft"),
            };
            c.text(tested, a.x + a.w - 18.0, y, Regular, 13.0, Right, col.soft);
        });
    }
    fn target(&mut self, c: &mut Canvas) {
        self.heading(c, art!("devices/usb.svg"), t("Where should it go?", "Wohin damit?"), t("Write a stick now, or keep an ISO file for later.", "Gleich einen Stick schreiben oder eine ISO-Datei für später behalten."));
        let need = self.releases[self.release].bytes + self.wanted().iter().map(|w| w.grows()).sum::<u64>();
        let n = self.drives.len().max(1) + 1;
        self.rows(c, BODY - 14.0, FOOT, n, 66.0, &mut |s, c, i, a| {
            let col = s.colors();
            let y = a.y + a.h / 2.0;
            if i == n - 1 {
                s.row(c, a, s.to_file, Action::ToFile);
                s.mark(c, a.x + 28.0, y, s.to_file, true);
                c.picture(art!("devices/disc.svg"), area(a.x + 52.0, y - 21.0, 42.0, 42.0));
                c.text(t("ISO file", "ISO-Datei"), a.x + 108.0, y - 11.0, Bold, 15.0, Left, col.text);
                let change = t("Change…", "Ändern …");
                let wide = a.w - 108.0 - 36.0 - c.width(change, Regular, 14.0);
                let path = c.short_path(&s.file.to_string_lossy(), 13.0, wide);
                c.text(&path, a.x + 108.0, y + 12.0, Regular, 13.0, Left, col.soft);
                c.whole(&s.file.to_string_lossy());
                s.link(c, change, a.x + a.w - 18.0, y, Right, Action::Browse);
                return;
            }
            let picture = area(a.x + 52.0, y - 21.0, 42.0, 42.0);
            let Some(d) = s.drives.get(i).cloned() else {
                c.fill(a, 12.0, col.card);
                c.frame(a, 12.0, 1.0, col.border);
                c.picture(art!("devices/stick.svg"), picture);
                c.text(t("No USB stick found", "Kein USB-Stick gefunden"), a.x + 108.0, y - 11.0, Bold, 15.0, Left, col.soft);
                c.text(t("Plug one in. It appears here by itself.", "Stecke einen ein. Er erscheint hier von selbst."), a.x + 108.0, y + 12.0, Regular, 13.0, Left, col.soft);
                return;
            };
            let on = !s.to_file && s.drive.as_ref() == Some(&d);
            let fits = d.bytes >= need;
            if fits {
                s.row(c, a, on, Action::Drive(i));
            } else {
                c.fill(a, 12.0, col.card);
                c.frame(a, 12.0, 1.0, col.border);
            }
            s.mark(c, a.x + 28.0, y, on, true);
            c.picture(art!("devices/stick.svg"), picture);
            let name = c.short(&d.name, Bold, 15.0, a.w - 130.0);
            c.text(&name, a.x + 108.0, y - 11.0, Bold, 15.0, Left, if fits { col.text } else { col.soft });
            c.whole(&d.name);
            let more = if fits { t("everything on it will be erased", "alles darauf wird gelöscht").into() } else { format!("{} {}", t("too small, needs at least", "zu klein, nötig sind mindestens"), at_least(need)) };
            c.text(&format!("{}  ·  {more}", size(d.bytes)), a.x + 108.0, y + 12.0, Regular, 13.0, Left, col.soft);
        });
    }
    fn confirm(&mut self, c: &mut Canvas) {
        let Some(d) = self.drive.clone() else { return };
        self.heading(c, art!("system/warning.svg"), t("Erase this USB stick?", "Diesen USB-Stick löschen?"), t("Everything on it will be lost for good.", "Alles, was darauf ist, geht endgültig verloren."));
        let col = self.colors();
        let a = area(EDGE, BODY, W - 2.0 * EDGE, 96.0);
        c.fill(a, 14.0, col.card);
        c.frame(a, 14.0, 1.0, col.border);
        c.picture(art!("devices/stick.svg"), area(a.x + 20.0, a.y + 16.0, 64.0, 64.0));
        let name = c.short(&d.name, Bold, 18.0, a.w - 130.0);
        c.text(&name, a.x + 104.0, a.y + 36.0, Bold, 18.0, Left, col.text);
        c.whole(&d.name);
        c.text(&size(d.bytes), a.x + 104.0, a.y + 62.0, Regular, 14.0, Left, col.soft);
        let b = area(EDGE, BODY + 116.0, a.w, 52.0);
        self.row(c, b, self.erase, Action::Erase);
        self.mark(c, b.x + 28.0, b.y + 26.0, self.erase, false);
        c.text(t("Yes, erase everything on this stick.", "Ja, alles auf diesem Stick löschen."), b.x + 54.0, b.y + 26.0, Regular, 14.5, Left, col.text);
        let text = t("Your system will then ask for administrator rights.", "Dein System fragt danach nach Administratorrechten.");
        c.text(text, W / 2.0, b.y + 80.0, Regular, 13.0, Center, col.soft);
        let new = t("Early version: writing was not yet tested with real sticks.", "Frühe Version: Das Schreiben ist mit echten Sticks noch nicht getestet.");
        c.text(new, W / 2.0, b.y + 102.0, Regular, 13.0, Center, col.soft);
    }
    fn work(&mut self, c: &mut Canvas) {
        // Follow slowly, so that the ring never jumps.
        self.shown += (self.part - self.shown) * 0.12;
        let col = self.colors();
        let height = 372.0;
        c.picture(art!("scenes/welcome.svg"), area(0.0, 0.0, W, height));
        let (x, y, r) = (W / 2.0, height / 2.0, 92.0);
        c.arc(x, y, r, 0.0, 1.0, 12.0, 0x40FFFFFF);
        if self.stage == Stage::Permission {
            c.arc(x, y, r, self.begin.elapsed().as_secs_f32() * 0.5, 0.18, 12.0, 0xFFFFFFFF);
        } else {
            c.arc(x, y, r, 0.0, self.shown.max(0.004), 12.0, 0xFFFFFFFF);
            let gap = if german() { " " } else { "" };
            c.quiet = true;
            c.text(&format!("{:.0}{gap}%", (self.shown * 100.0).floor()), x, y, Light, 46.0, Center, 0xFFFFFFFF);
            c.quiet = false;
        }
        let (title, note) = match self.stage {
            Stage::Installer => (t("anyOS is being loaded", "anyOS wird geladen"), t("It is kept, so next time is quicker.", "Es bleibt gespeichert. Beim nächsten Mal geht es schneller.")),
            Stage::Drivers => (t("Drivers are being loaded", "Treiber werden geladen"), t("Directly from Microsoft, with a check of every signature.", "Direkt von Microsoft, mit Prüfung jeder Signatur.")),
            Stage::Building => (t("Everything is being put together", "Alles wird zusammengefügt"), t("Only a moment.", "Nur einen Moment.")),
            Stage::Permission => (t("Your permission is needed", "Deine Erlaubnis ist nötig"), t("Please confirm the question of your system.", "Bitte bestätige die Nachfrage deines Systems.")),
            Stage::Writing => (t("The stick is being written", "Der Stick wird geschrieben"), t("Please do not unplug it.", "Bitte nicht abziehen.")),
            Stage::Checking => (t("The stick is being checked", "Der Stick wird geprüft"), t("Please do not unplug it.", "Bitte nicht abziehen.")),
        };
        c.text(title, W / 2.0, height + 50.0, Bold, 24.0, Center, col.text);
        c.block(note, W / 2.0, height + 78.0, W - 2.0 * EDGE, 15.0, Center, col.soft);
    }
    /// The scene with a symbol in a circle
    fn end(&self, c: &mut Canvas, good: bool, title: &str) -> f32 {
        let height = 300.0;
        c.picture(art!("scenes/welcome.svg"), area(0.0, 0.0, W, height));
        let (x, y) = (W / 2.0, height / 2.0);
        c.fill(area(x - 58.0, y - 58.0, 116.0, 116.0), 58.0, 0xFFFFFFFF);
        if good {
            c.line(&[(x - 24.0, y + 2.0), (x - 7.0, y + 19.0), (x + 25.0, y - 17.0)], 9.0, 0xFF3F6FD0);
        } else {
            c.line(&[(x, y - 26.0), (x, y + 6.0)], 9.0, 0xFFC0394B);
            c.line(&[(x, y + 25.0), (x, y + 25.1)], 10.0, 0xFFC0394B);
        }
        c.text(title, W / 2.0, height + 44.0, Bold, 24.0, Center, self.colors().text);
        height + 72.0
    }
    fn done(&mut self, c: &mut Canvas) {
        let stick = !self.to_file;
        let title = if stick { t("Your stick is ready", "Dein Stick ist bereit") } else { t("Your ISO file is ready", "Deine ISO-Datei ist bereit") };
        let mut y = self.end(c, true, title);
        let col = self.colors();
        let text = if stick {
            t("Plug it into the computer for anyOS and start that computer from the stick.", "Stecke ihn in den Computer, auf den anyOS soll, und starte diesen vom Stick.").to_string()
        } else {
            c.short_path(&self.file.to_string_lossy(), 15.0, W - 2.0 * EDGE)
        };
        y += c.block(&text, W / 2.0, y, W - 2.0 * EDGE - 20.0, 15.0, Center, col.soft) + 14.0;
        if !stick {
            c.whole(&self.file.to_string_lossy());
        }
        let n = self.result.0;
        let text = match (n, german()) {
            (0, false) => "It contains anyOS without additional drivers.".into(),
            (0, true) => "Enthalten ist anyOS ohne zusätzliche Treiber.".into(),
            (1, false) => "One driver package was added.".into(),
            (1, true) => "Ein Treiberpaket wurde hinzugefügt.".into(),
            (n, false) => format!("{n} driver packages were added."),
            (n, true) => format!("{n} Treiberpakete wurden hinzugefügt."),
        };
        y += c.block(&text, W / 2.0, y, W - 2.0 * EDGE - 20.0, 15.0, Center, col.soft) + 14.0;
        if !self.result.1.is_empty() {
            let text = format!("{} {}", t("No suitable driver was found for:", "Kein passender Treiber gefunden für:"), self.result.1.join(", "));
            c.block(&text, W / 2.0, y, W - 2.0 * EDGE - 20.0, 13.5, Center, col.soft);
        }
    }
    fn failed(&mut self, c: &mut Canvas) {
        let y = self.end(c, false, t("That did not work", "Das hat nicht geklappt"));
        let text = match &self.failure {
            Failure::Network => t("The connection was interrupted. What was loaded so far is kept.", "Die Verbindung wurde unterbrochen. Was schon geladen ist, bleibt erhalten.").into(),
            Failure::Download => t("A download was damaged and has been discarded. Please try again.", "Ein Download war beschädigt und wurde verworfen. Bitte versuche es erneut.").into(),
            Failure::Space(n, at) => {
                let n = size((*n).max(1_000_000));
                let first = if german() { format!("Es fehlen {n} freier Speicherplatz in") } else { format!("{n} more free space is needed in") };
                // The folder for downloads is not a choice.
                let own = !self.to_file || self.file.parent() != Some(at);
                let hint = if own { t("Delete something you no longer need.", "Lösche etwas, das du nicht mehr brauchst.") } else { t("Delete something there or choose another place.", "Lösche dort etwas oder wähle einen anderen Ort.") };
                format!("{first}\n{}\n{hint}", at.display())
            }
            Failure::Full => t("The disk is full. Free some space and try again. What was loaded so far is kept.", "Der Datenträger ist voll. Schaffe etwas Platz und versuche es erneut. Was schon geladen ist, bleibt erhalten.").into(),
            Failure::Denied => t("Without administrator rights the stick cannot be written.", "Ohne Administratorrechte lässt sich der Stick nicht beschreiben.").into(),
            Failure::Gone => t("The stick is no longer there. Its content may be incomplete.", "Der Stick ist nicht mehr da. Sein Inhalt ist möglicherweise unvollständig.").into(),
            Failure::Busy => t("Another program is using the stick. Close its files and windows.", "Ein anderes Programm benutzt den Stick. Schließe seine Dateien und Fenster.").into(),
            Failure::Small(n) => format!("{} {}.\n{}", t("The stick is too small. It needs at least", "Der Stick ist zu klein. Nötig sind mindestens"), at_least(*n), t("Take a larger one or choose fewer drivers.", "Nimm einen größeren oder wähle weniger Treiber.")),
            Failure::Stick => t("The stick did not return what was written. It is probably defective.", "Der Stick lieferte nicht zurück, was geschrieben wurde. Wahrscheinlich ist er defekt.").into(),
            Failure::Disk(e) => format!("{}\n{e}", t("Reading or writing failed.", "Lesen oder Schreiben ist fehlgeschlagen.")),
            Failure::Stopped => String::new(),
        };
        c.block(&text, W / 2.0, y, W - 2.0 * EDGE - 40.0, 15.0, Center, self.colors().soft);
    }

    /// Done so far in percent, while the job runs and can be measured
    pub fn percent(&self) -> Option<f64> {
        (self.page == Page::Work && self.stage != Stage::Permission).then(|| (self.shown as f64 * 100.0).floor())
    }
    /// The page changes by itself.
    pub fn live(&self) -> bool {
        matches!(self.page, Page::Work | Page::Version)
    }
    pub fn tongue() -> &'static str {
        t("en", "de")
    }

    /// Example contents, for pictures of every page
    pub fn sample(&mut self, page: Page, stick: bool) {
        self.older = page == Page::Version && stick;
        let gb = 1_000_000_000;
        self.drives = vec![Drive { id: "x".into(), name: "SanDisk Ultra USB 3.0".into(), bytes: 62 * gb }, Drive { id: "y".into(), name: "Generic Flash Disk".into(), bytes: gb }];
        if stick {
            self.drive = self.drives.first().cloned();
        }
        self.to_file = !stick;
        self.file = PathBuf::from("/home/anna/Downloads/anyOS-0.4.2991-mit-Treibern.iso");
        self.named = true;
        (self.stage, self.part, self.shown) = (if stick { Stage::Writing } else { Stage::Drivers }, 0.64, 0.64);
        self.result = (31, Vec::new());
        self.failure = if stick { Failure::Small(1_834_000_000) } else { Failure::Space(1_400_000_000, "/home/anna/Downloads".into()) };
        self.page = page;
        self.sample_cards();
    }
    pub fn wait(&mut self) {
        while matches!(self.list, List::Loading) {
            self.poll();
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
