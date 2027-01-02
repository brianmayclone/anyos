//! What the buttons do: windows, commands to the world, and the way in and
//! out of saved games.

use alloc::string::String;

use super::act::{Act, Closed, Leave, Sure, Tool, Window, WORKSHOP};
use super::session::Session;
use super::settings::Setting;
use crate::view::reader_drive::{DROP, UP};
use crate::rules::bench::MACHINES;
use crate::rules::research::TOPICS;
use crate::rules::{Command, Refused, World};
use crate::view::plates::{GREEN, INK, RED};

impl Session {
    pub fn act(&mut self, act: Act) {
        self.heard(act);
        match act {
            Act::Nothing => {}
            Act::Slide => self.slides = true,
            Act::ResearchAt(topic) => {
                self.open_window(Window::Research);
                self.plan_at = super::panels::research::around(topic, self.cam.size, self.scale);
            }
            Act::Crop(building, action) => { self.run(Command::Crop { building, action }); }
            Act::Repair(building, action) => { self.run(Command::Repair { building, action }); }
            Act::Group(n) => self.group = if self.group == Some(n) { None } else { Some(n) },
            Act::Part(slot, by) => {
                let d = &mut self.draft;
                let part = match slot {
                    1 => &mut d.boiler,
                    2 => &mut d.gears,
                    3 => &mut d.tubes,
                    4 => &mut d.board,
                    0 => {
                        let at = MACHINES.iter().position(|k| *k == d.kind).unwrap_or(0);
                        let next = (at as isize + isize::from(by)).rem_euclid(MACHINES.len() as isize);
                        d.kind = MACHINES[next as usize];
                        return;
                    }
                    _ => return,
                };
                *part = part.saturating_add_signed(by).min(2);
            }
            Act::Revise(i) => {
                if !self.world.can_replace_plan(i) {
                    return self.refuse(Refused::PlanUsed);
                }
                self.open_window(Window::Bench);
                let plan = &self.world.plans[usize::from(i)];
                (self.draft, self.field, self.revising) = (plan.design, plan.name.clone(), Some(i));
            }
            Act::Design => {
                if self.window != Some(Window::Bench) {
                    return;
                }
                let written = match self.revising {
                    Some(i) => self.world.replace_plan(i, &self.field, self.draft),
                    None => self.world.design(&self.field, self.draft),
                };
                match written {
                    Ok(plan) => {
                        self.group = Some(WORKSHOP);
                        self.act(Act::Pick(Tool::Plan(plan, self.draft.kind)));
                    }
                    Err(why) => self.refuse(why),
                }
            }
            Act::Pick(tool) => {
                match tool.closed(&self.world) {
                    Some(Closed::Electricians(v)) => return self.refuse(crate::rules::Refused::Electricians(v)),
                    Some(Closed::Unknown(t)) => return self.toast(say!("Erst erforschen: {}", TOPICS[t as usize].name), RED),
                    Some(Closed::Only(site)) => return self.toast(say!("Das geht nur auf der Insel: {}", site.place().name), RED),
                    Some(Closed::NoAir) => return self.toast(String::from("Hier oben gibt es keine Luft"), RED),
                    None => {}
                }
                if matches!(tool, Tool::Plan(..)) {
                    self.chosen = None;
                }
                self.tool = if self.tool == Some(tool) { None } else { Some(tool) };
                self.window = None;
            }
            Act::Draft(card) => self.card = card,
            Act::PickCard(n) => self.pick_card(n),
            Act::Stamp => self.stamp(),
            Act::DropCard(n) | Act::RaiseCard(n) => {
                let Some(Window::Cards(deck)) = self.window else { return };
                self.picked = None;
                self.run(if matches!(act, Act::DropCard(_)) { Command::DropCard { deck, n } } else { Command::RaiseCard { deck, n } });
            }
            Act::Stack(n) => self.take_stack(n),
            Act::SwapOld(n) => if n > 0 && n < self.order.len() {
                self.order.swap(n, n - 1);
            },
            Act::Open(w) => self.open_window(w),
            Act::Close => self.close_window(),
            Act::Speed(n) => self.speed = n,
            Act::View => self.signal = !self.signal,
            Act::HideGreen => self.hide_green = !self.hide_green,
            Act::Do(command) => {
                if let Command::SellShip { ship } = command {
                    self.ship = self.ship.filter(|n| *n != ship);
                }
                self.run(command);
            }
            Act::Switch | Act::Upgrade | Act::Train(_) | Act::SellTrain | Act::Remove => self.at_chosen(act),
            Act::Filter(n) => self.show_filter(n),
            Act::Rows(by) => self.scroll(by),
            Act::GoTo(n) => self.go_to(n),
            Act::Seek(lack) => self.seek(lack),
            Act::SwitchListed(on) => self.switch_listed(on),
            Act::PaperCrank => self.press.grip = Some(self.mouse[1]),
            Act::PaperLens(n) => {
                self.press.lens = (self.press.lens != Some(n)).then_some(n);
                if let Some(r) = self.press.projection {
                    let [x,y] = r.local(self.mouse);
                    self.press.focus = [(x-r.bed.x)/r.bed.w,(y-r.bed.y)/r.bed.h];
                }
                self.press.swing = self.clock;
            }
            Act::Page(d) if self.window == Some(Window::Paper) => {
                let count = self.world.paper.issues().count();
                self.turn_plate(d);
                if count > 1 {
                    self.page = (self.page as isize + d as isize).rem_euclid(count as isize) as usize;
                } else {
                    let col = &mut self.world.paper.column;
                    *col = (*col as i16 + d as i16).rem_euclid(3) as u8;
                }
            }
            Act::StockPage(page) => self.stock_page = page,
            Act::Project(what) => self.project = (what, 0),
            Act::Aim(at) => self.project.1 = at,
            Act::Page(d) => self.page = self.page.saturating_add_signed(d.into()),
            Act::PaperPress => self.world.paper.press_on = !self.world.paper.press_on,
            Act::BoxIssue(n) => {
                if let Some(number) = self.world.box_issue(n) {
                    let page = self.world.paper.issues().position(|issue| issue.number == number);
                    if let Some(page) = page {
                        self.open_window(Window::Paper);
                        self.page = page;
                    }
                }
            }
            Act::PaperTitle => {
                self.field = self.world.paper.name.clone();
                self.fresh = true;
                self.naming_paper = true;
                self.window = Some(Window::Name);
            }
            Act::PaperColumn(n) => {
                if n % 3 != self.world.paper.column {
                    self.turn_plate(if n % 3 > self.world.paper.column { 1 } else { -1 });
                    self.world.paper.column = n % 3;
                }
            }
            Act::PaperHouse(ad) => {
                if self.world.paper_plea(ad.site) == Some(ad.plea) {
                    if let Some(k) = self.world.isle_at(ad.site) {
                        self.sail(k);
                        self.land();
                        self.go_to(ad.plea.house);
                    }
                }
            }
            Act::PaperScene(site, kind) => {
                if let Some(k) = self.world.isle_at(site) {
                    self.sail(k);
                    self.land();
                    let at = self.world.all().find(|(_, b)| b.kind == kind).map(|(n, _)| n);
                    if let Some(n) = at {
                        self.go_to(n);
                    }
                } else {
                    self.open_window(Window::Isles);
                    self.place = site;
                }
            }
            Act::Place(site) => self.place = site,
            Act::Ship(n) => self.ship = Some(n),
            Act::Christen(n) => {
                let Some(s) = self.world.ship(n) else { return };
                (self.field, self.fresh) = (if s.name.is_empty() { say!("{} {}", s.class.design().name, n + 1) } else { s.name.clone() }, true);
                (self.christens, self.window) = (Some(n), Some(Window::Name));
            }
            Act::Entry(n) => self.entry = n,
            Act::Visit(k) => self.sail(k),
            Act::Continue => {
                if let Some(id) = self.shelf.cards.iter().find(|c| !c.broken).map(|c| c.id) {
                    self.leave(Leave::Load(id));
                }
            }
            Act::Begin => self.leave(Leave::New),
            Act::OtherSky => self.other_sky(),
            Act::Row(id) => self.row = Some(id),
            Act::Load => {
                if let Some(id) = self.row {
                    self.leave(Leave::Load(id));
                }
            }
            Act::Delete => {
                match self.row {
                    Some(id) if self.game == Some(id) && !self.title => self.toast(String::from("Dieses Spiel läuft gerade"), RED),
                    Some(id) => self.window = Some(Window::Sure(Sure::Delete(id))),
                    None => {}
                }
            }
            Act::Rename => {
                if let Some(c) = self.shelf.cards.iter().find(|c| Some(c.id) == self.row && !c.broken) {
                    (self.field, self.fresh) = (c.name.clone(), true);
                    (self.christens, self.window) = (None, Some(Window::Name));
                }
            }
            Act::Named => self.named(),
            Act::Keep => {
                if self.keep() {
                    self.toast(String::from("Gesichert"), GREEN);
                }
                self.row = self.game;
            }
            Act::Copy => {
                let name = self.shelf.name();
                if self.shelf.save(None, &name, &mut self.world).is_none() {
                    self.toast(String::from("Das Spiel kann nicht gesichert werden"), RED);
                } else {
                    self.toast(say!("Kopie angelegt: {}", name), GREEN);
                }
            }
            Act::Export => self.export(),
            Act::Import => self.import(),
            Act::Leave(l) => self.leave(l),
            Act::Sure(Sure::Delete(id)) => {
                self.shelf.remove(id);
                self.row = None;
                self.window = Some(Window::Saves);
            }
            Act::Sure(Sure::Leave(l)) => self.go(l),
            Act::Set(s, by) => {
                self.settings.turn(s, by);
                if s == Setting::Stock {
                    self.stock_page = 0;
                }
                if s == Setting::Rate && self.window != Some(Window::Settings) {
                    // Only a look, not worth a file.
                    return;
                }
                let settings = self.settings.clone();
                if !self.shelf.keep_settings(&settings) {
                    self.toast(String::from("Die Einstellungen können nicht gesichert werden"), RED);
                }
            }
        }
    }

    fn at_chosen(&mut self, act: Act) {
        let Some(building) = self.chosen else { return };
        match act {
            Act::Switch => self.run(Command::Switch { building }),
            Act::Upgrade => self.run(Command::Upgrade { building }),
            Act::Train(large) => self.run(Command::Train { station: building, large }),
            Act::SellTrain => self.run(Command::SellTrain { station: building }),
            _ => {
                let Some([x, y]) = self.world.building(building).map(|b| [b.x, b.y]) else { return };
                if self.run(Command::Clear { x, y }) {
                    self.chosen = None;
                }
                true
            }
        };
    }

    fn turn_plate(&mut self, d: i8) {
        self.press.lens = None;
        // Whoever goes on turning finds the plate up, it does not start anew.
        let (start, page, column) = match self.press.turn {
            Some((start, _, page, column)) if self.clock - start < UP => (start, page, column),
            Some((start, ..)) if self.clock - start < DROP => (self.clock - UP, self.page, self.world.paper.column),
            _ => (self.clock, self.page, self.world.paper.column),
        };
        self.press.turn = Some((start, d.signum(), page, column));
        self.sound.play(crate::sound::Effect::Plate);
    }

    fn open_window(&mut self, w: Window) {
        self.press = Default::default();
        if self.window == Some(w) {
            return self.close_window();
        }
        (self.window, self.tool, self.page, self.christens) = (Some(w), None, 0, None);
        self.naming_paper = false;
        match w {
            Window::Bench => {
                self.revising = None;
                self.draft = Default::default();
                let mut n = self.world.plans.len() + 1;
                loop {
                    self.field = say!("Prototyp {}", n);
                    if self.world.plans.iter().all(|plan| plan.name != self.field) {
                        break;
                    }
                    n += 1;
                }
                self.fresh = true;
            }
            Window::New => {
                (self.field, self.fresh) = (self.shelf.name(), true);
                self.other_sky();
            }
            Window::Saves => {
                self.shelf.look();
                self.row = self.game.filter(|_| !self.title).or(self.shelf.cards.first().map(|c| c.id));
            }
            Window::Cards(deck) => {
                self.picked = None;
                if deck == 0 {
                    self.card.and = None;
                }
            }
            Window::Memories => {
                let new = (0..crate::rules::memory::COUNT).find(|n| self.world.stack_found(*n) && !self.world.remembers(*n));
                self.take_stack(new.unwrap_or(self.stack));
            }
            Window::Research => self.show_research(),
            Window::Isles => self.place = self.world.site,
            Window::Ships if self.ship.is_none_or(|n| self.world.ship(n).is_none()) => {
                self.ship = (0..self.world.ships.len() as u16).find(|n| self.world.ship(*n).is_some());
            }
            Window::Log => self.entry = crate::rules::story::PAGES.iter().rposition(|p| (p.open)(&self.world)).unwrap_or(0),
            _ => {}
        }
    }

    /// Take a card out of the stack to change it, or put it back.
    fn pick_card(&mut self, n: u8) {
        let Some(Window::Cards(deck)) = self.window else { return };
        self.picked = if self.picked == Some(n) { None } else { Some(n) };
        if let Some(card) = self.picked.and_then(|n| self.world.decks.get(usize::from(deck))?.cards.get(usize::from(n))) {
            self.card = *card;
        }
    }
    fn stamp(&mut self) {
        let Some(Window::Cards(deck)) = self.window else { return };
        let n = self.picked.take().unwrap_or(u8::MAX);
        self.run(Command::Punch { deck, n, card: self.card });
    }
    fn take_stack(&mut self, n: usize) {
        (self.stack, self.order) = (n, crate::rules::memory::found(self.world.seed, n));
    }

    /// To where one came from.
    fn close_window(&mut self) {
        self.window = match self.window {
            Some(Window::Name) if core::mem::take(&mut self.naming_paper) => Some(Window::Paper),
            Some(Window::Name) if self.christens.take().is_some() => Some(Window::Ships),
            Some(Window::Name | Window::Sure(Sure::Delete(_))) => Some(Window::Saves),
            Some(Window::Settings | Window::Saves | Window::New | Window::Sure(_)) if !self.title => Some(Window::Menu),
            _ => None,
        };
    }

    fn other_sky(&mut self) {
        // The time alone would give neighbours.
        let more = (self.clock * 1000.0) as u32 ^ self.shelf.now() as u32;
        self.sky = crate::math::hash(self.sky ^ more) % 1_000_000;
    }

    fn named(&mut self) {
        let name = super::shelf::clean(self.field.trim());
        if name.is_empty() {
            return self.toast(String::from("Der Name darf nicht leer sein"), RED);
        }
        if core::mem::take(&mut self.naming_paper) {
            self.world.paper.name = crate::rules::ships::clean_name(&name);
            self.window = Some(Window::Paper);
            return;
        }
        if let Some(n) = self.christens.take() {
            self.world.christen(n, &name);
            self.window = Some(Window::Ships);
            return;
        }
        let done = if !self.title && self.row == self.game {
            self.name = name;
            self.keep()
        } else {
            self.row.is_some_and(|id| self.shelf.rename(id, &name))
        };
        if !done {
            self.toast(String::from("Der Name kann nicht gesichert werden"), RED);
        }
        self.window = Some(Window::Saves);
    }

    /// Save the game that is played.
    pub fn keep(&mut self) -> bool {
        if self.title {
            return true;
        }
        self.unsaved = 0.0;
        match self.shelf.save(self.game, &self.name, &mut self.world) {
            Some(id) => {
                self.game = Some(id);
                true
            }
            None => {
                self.toast(String::from("Das Spiel kann nicht gesichert werden"), RED);
                false
            }
        }
    }

    /// Save first, and ask when that is not possible.
    fn leave(&mut self, l: Leave) {
        if self.keep() {
            self.go(l);
        } else {
            self.window = Some(Window::Sure(Sure::Leave(l)));
        }
    }

    fn go(&mut self, l: Leave) {
        match l {
            Leave::Title => self.show_title(),
            Leave::Quit => self.quit = true,
            Leave::New => {
                let name = super::shelf::clean(self.field.trim());
                self.name = if name.is_empty() { self.shelf.name() } else { name };
                self.turn_to(World::new(self.sky));
                self.sound.seed(self.sky);
                (self.title, self.game) = (false, None);
                self.group = Some(1);
                self.keep();
                let text = say!("Willkommen in {}", self.name);
                self.toast(text, INK);
            }
            Leave::Load(id) => {
                let Some((world, away)) = self.shelf.load(id) else {
                    return self.toast(String::from("Dieses Spiel ist nicht lesbar und bleibt, wie es ist"), RED);
                };
                self.name = self.shelf.cards.iter().find(|c| c.id == id).map_or_else(String::new, |c| c.name.clone());
                self.turn_to(world);
                (self.title, self.game) = (false, Some(id));
                self.welcome_back(away);
            }
        }
    }

    pub(super) fn show_title(&mut self) {
        self.turn_to(super::title::world());
        (self.title, self.game) = (true, None);
        self.shelf.look();
        super::title::look(&mut self.cam, 0.0);
    }
}
