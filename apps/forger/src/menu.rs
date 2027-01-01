//! Start, worlds, games of others, pause and settings, drawn over the world.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;

use crate::block;
use crate::logo;
use crate::net::hosting::Plan;
use crate::net::rules::Rules;
use crate::paint::*;
use crate::save::WorldSummary;
use crate::session::Session;
use crate::settings::GameSettings;
use crate::state::{AppMode, GameState};

#[path = "menu/about.rs"]
mod about;
#[path = "menu/campaign.rs"]
mod campaign;
#[path = "menu/delete.rs"]
mod delete;
#[path = "menu/display.rs"]
mod display;
#[path = "menu/hosting.rs"]
mod hosting;
#[path = "menu/keys.rs"]
mod keys;
#[path = "menu/settings.rs"]
mod settings;
#[cfg(feature = "native")]
#[path = "menu/update.rs"]
mod update;
#[path = "menu/view.rs"]
mod view;
use view::{Input, Pick, View};

const LEFT: i32 = 44;
const PANEL_W: i32 = 520;
/// Height of a line in a list, with its gap.
const LINE: i32 = 50;

#[derive(Default)]
pub struct Menu {
    keys: Vec<(u32, u32)>,
    clicked: bool,
    wheel: i32,
    mouse: (i32, i32),
    focus: usize,
    count: usize,
    writing: bool,
    scroll: usize,
    world_name: String,
    player_name: String,
    address: String,
    password: String,
    /// The server had another key than before; joining again accepts it.
    pub doubt: bool,
    creative: bool,
    status: String,
    logo: Vec<u32>,
    own_address: String,
    /// What is set to open the world to others, and how it was the last time.
    pub plan: Plan,
    house: Rules,
    pasted: String,
    /// The part of the settings in view: the picture or the game.
    part: u8,
    /// Where the page with the keys was opened.
    keys_from: Option<AppMode>,
    /// The world to delete, as long as the question is open.
    doomed: Option<WorldSummary>,
    /// The window before the last change and until when the player can say that
    /// the new one is good.
    doubt_since: Option<(crate::display::Wish, u32)>,
}

/// What a page wants. Done after drawing, when nothing is borrowed.
enum Action {
    Go(AppMode),
    Resume,
    Back,
    Leave,
    Quit,
    /// Start again as the newer version.
    #[cfg(feature = "native")]
    Update,
    Create,
    /// Begin the campaign.
    Story,
    Replay,
    World(String),
    /// Ask whether to delete this world.
    Doom(WorldSummary),
    Delete(String),
    Join(String),
    Open(bool),
    /// Copy the invitation.
    Invite(String),
    /// Send a player away.
    Away(String),
    Settings(GameSettings),
    /// The new mode of the screen is good.
    Keep,
    Fly(bool),
    /// The introduction once more.
    Lessons,
}

impl Menu {
    pub fn new(settings: &GameSettings, logo: Vec<u32>) -> Self {
        Self { logo, player_name: settings.name(), ..Self::default() }
    }

    pub fn key(&mut self, key: u32, ch: u32) {
        if self.keys.len() < 64 {
            self.keys.push((key, ch));
        }
    }

    pub fn paste(&mut self, text: String) {
        self.pasted = text;
    }

    /// Whether a new mode of the screen still has to be confirmed.
    pub fn doubts(&self) -> bool {
        self.doubt_since.is_some()
    }

    pub fn click(&mut self) {
        self.clicked = true;
    }

    pub fn wheel(&mut self, by: i32) {
        self.wheel += by;
    }

    /// The next key and the mouse, as the controls understand them.
    fn input(&mut self, canvas: &ui::Canvas) -> Input {
        let (x, y, held) = canvas.get_mouse();
        let mut input = Input {
            mouse: (x, y),
            moved: (x, y) != self.mouse,
            clicked: core::mem::take(&mut self.clicked),
            held: held != 0,
            wheel: core::mem::take(&mut self.wheel),
            pasted: core::mem::take(&mut self.pasted),
            ..Input::default()
        };
        self.mouse = (x, y);
        if self.keys.is_empty() {
            return input;
        }
        let (key, ch) = self.keys.remove(0);
        let last = self.count.max(1);
        match key {
            ui::KEY_DOWN | ui::KEY_TAB => {
                self.focus = (self.focus + 1) % last;
                input.down = true;
            }
            ui::KEY_UP => {
                self.focus = (self.focus + last - 1) % last;
                input.up = true;
            }
            ui::KEY_LEFT => input.adjust = -1,
            ui::KEY_RIGHT => input.adjust = 1,
            ui::KEY_ENTER => input.enter = true,
            ui::KEY_BACKSPACE => input.erase = true,
            ui::KEY_DELETE => input.delete = true,
            _ if ch == ' ' as u32 && !self.writing => input.enter = true,
            _ => input.text = char::from_u32(ch).filter(|c| ch != 0 && !c.is_control()),
        }
        input
    }
}

/// Draw the menu over the picture and do what was chosen.
pub fn draw(s: &mut GameState) {
    let mut m = core::mem::take(&mut s.menu);
    let action = pages(&mut m, s);
    s.menu = m;
    if let Some(action) = action {
        perform(s, action);
    }
}

fn pages(m: &mut Menu, s: &GameState) -> Option<Action> {
    let input = m.input(&s.canvas);
    let blink = anyos_std::sys::uptime_ms() / 500 % 2 == 0;
    let p = Painter::new(&s.canvas);
    let mut v = View { p, icons: &s.icons, input, focus: m.focus, count: 0, writing: false, blink };
    let action = match s.app_mode {
        _ if m.doubt_since.is_some() => {
            let since = m.doubt_since.as_ref().map_or(0, |d| d.1);
            let gone = anyos_std::sys::uptime_ms().wrapping_sub(since) / 1000;
            display::doubt(&mut v, crate::display::DOUBT.saturating_sub(gone))
        }
        _ if m.doomed.is_some() => m.doomed.as_ref().and_then(|world| delete::draw(world, &mut v)),
        AppMode::MainMenu => start(m, &mut v, s.settings.updates),
        AppMode::Paused => pause_page(&mut v, s),
        AppMode::WorldSelect => worlds(m, &mut v, s),
        AppMode::Campaign => campaign::draw(m, &mut v, s),
        AppMode::Together => together(m, &mut v, s),
        AppMode::Hosting => hosting::draw(m, &mut v, s),
        AppMode::Settings => settings::draw(m, &mut v, s),
        AppMode::Keys => keys::draw(&mut v),
        AppMode::About => about::draw(&mut v),
        AppMode::InGame => None,
    };
    if !m.status.is_empty() {
        let w = width(&m.status, 13) + 32;
        let x = (v.p.w - w) / 2;
        v.p.fill(x, v.p.h - 48, w, 32, 8, 0xD0101418);
        v.p.text(x + 16, v.p.h - 41, 13, TEXT, &m.status);
    }
    (m.focus, m.count, m.writing) = (v.focus, v.count, v.writing);
    action
}

fn start(m: &Menu, v: &mut View, _updates: bool) -> Option<Action> {
    v.p.curtain((v.p.w * 9 / 10).max(420), 0.9);
    let entries = [
        (block::GRASS, "Play", "Your worlds, or a new one", Action::Go(AppMode::WorldSelect)),
        (block::RAIL, "Campaign", "The last rail: a story you decide", Action::Go(AppMode::Campaign)),
        (block::LAMP, "Play together", "Join a game nearby or on the internet", Action::Go(AppMode::Together)),
        (block::IRON_ORE, "Settings", "Picture, sound and controls", Action::Go(AppMode::Settings)),
        (block::WOOD_LOG, "Quit game", "", Action::Quit),
    ];
    let all = logo::HEIGHT as i32 + 36 + entries.len() as i32 * 58;
    let mut y = ((v.p.h - all) / 2).max(12);
    v.p.image(LEFT, y, logo::WIDTH as usize, &m.logo, false);
    y += logo::HEIGHT as i32 + 36;
    let mut out = None;
    for (icon, title, note, action) in entries {
        if !crate::net::POSSIBLE && matches!(action, Action::Go(AppMode::Together)) {
            continue;
        }
        let note = if note.is_empty() { "" } else { t(note) };
        if v.entry(LEFT, y, 340, icon, t(title), note) {
            out = Some(action);
        }
        y += 58;
    }
    let name = t("About Forger");
    let w = width(name, 14) + 36;
    let (x, y) = (v.p.w - w - 20, v.p.h - 52);
    if v.button(x, y, w, name, false) {
        out = Some(Action::Go(AppMode::About));
    }
    #[cfg(feature = "native")]
    if _updates && m.status.is_empty() && update::draw(v, x - 12, y) {
        out = Some(Action::Update);
    }
    out
}

fn pause_page(v: &mut View, s: &GameState) -> Option<Action> {
    v.p.curtain((v.p.w * 9 / 10).max(420), 0.9);
    let host = matches!(s.session, Session::Host { .. });
    let guest = matches!(s.session, Session::Guest { .. });
    let own = crate::net::POSSIBLE && !guest && !s.current_world_id.is_empty();
    let mut y = ((v.p.h - 92 - 58 * (4 + own as i32)) / 2).max(12);
    let name = if s.current_world_name.is_empty() { "Forger" } else { &s.current_world_name };
    v.p.text(LEFT + 12, y, 14, QUIET, name);
    v.p.text(LEFT + 12, y + 20, 30, TEXT, t("Paused"));
    if s.settings.weather {
        let now = &s.sim.weather;
        let line = format!("{}, {}", t(now.season_name()), t(now.name()));
        v.p.text(LEFT + 12, y + 58, 13, QUIET, &line);
    }
    y += 92;
    let mut out = None;
    for (icon, title, action) in [
        (block::GRASS, "Resume", Action::Resume),
        (block::LAMP, "Keys and mouse", Action::Go(AppMode::Keys)),
        (block::IRON_ORE, "Settings", Action::Go(AppMode::Settings)),
        (block::DOOR, "Play together", Action::Go(AppMode::Hosting)),
        (block::WOOD_LOG, "Main menu", Action::Leave),
    ] {
        let together = matches!(action, Action::Go(AppMode::Hosting));
        if together && !own {
            continue;
        }
        let note = match (together, host) {
            (false, _) => "",
            (_, true) => t("Your world is open to others"),
            _ => t("Open this world to others"),
        };
        if v.entry(LEFT, y, 340, icon, t(crate::touch::say(title)), note) {
            out = Some(action);
        }
        y += 58;
    }
    if guest {
        v.p.text(LEFT + 12, y + 18, 12, QUIET, t("You are a guest in this world"));
    }
    out
}

/// The panel of a page with its title. Returns the inner left edge, the top
/// of the content, its width and the place of the buttons below.
fn page(v: &View, title: &str, h: i32) -> (i32, i32, i32, i32) {
    page_of(v, title, PANEL_W, h)
}

fn page_of(v: &View, title: &str, w: i32, h: i32) -> (i32, i32, i32, i32) {
    let w = w.min(v.p.w - 24);
    let h = h.min(v.p.h - 24);
    let (x, y) = ((v.p.w - w) / 2, (v.p.h - h) / 2);
    v.p.fill(0, 0, v.p.w, v.p.h, 0, 0x58080C10);
    v.p.panel(x, y, w, h, 14, 0xE8242B32, 0xF0171C21);
    v.p.frame(x, y, w, h, 14, 1.0, 0x30FFFFFF);
    v.p.text(x + 26, y + 20, 22, TEXT, title);
    v.p.fill(x + 26, y + 54, 34, 3, 1, ACCENT);
    (x + 24, y + 74, w - 48, y + h - 56)
}

/// First line in view of a list with `count` lines and room for `room`.
/// It follows the wheel and the keyboard. `first` is the control of line 0.
fn scrolled(m: &mut Menu, v: &mut View, first: usize, count: usize, room: usize) -> usize {
    let mut at = m.scroll as i32 - v.input.wheel;
    // Beyond the last line in view the list moves instead of the focus.
    if v.input.down && v.focus == first + room && m.scroll + room < count {
        at += 1;
        v.focus -= 1;
    } else if v.input.up && first > 0 && v.focus == first - 1 && m.scroll > 0 {
        at -= 1;
        v.focus += 1;
    }
    m.scroll = (at.max(0) as usize).min(count.saturating_sub(room));
    m.scroll
}

fn bar(v: &View, x: i32, y: i32, at: usize, room: usize, count: usize) {
    if count > room {
        let long = room as i32 * LINE - 6;
        let part = (long * room as i32 / count as i32).max(20);
        let top = (long - part) * at as i32 / (count - room) as i32;
        v.p.fill(x, y + top, 4, part, 2, 0x70FFFFFF);
    }
}

fn worlds(m: &mut Menu, v: &mut View, s: &GameState) -> Option<Action> {
    let mut out = None;
    let (x, mut y, w, foot) = page(v, t("Worlds"), 520);
    let mut name = core::mem::take(&mut m.world_name);
    let enter = v.field(x, y, w - 132, t("Name of the new world"), &mut name, 40);
    m.world_name = name;
    if v.button(x + w - 120, y, 120, t("Create"), true) || enter {
        out = Some(Action::Create);
    }
    let mut survival = !m.creative;
    if v.switch(x, y + 40, w, t("Survival"), &mut survival) {
        m.creative = !survival;
    }
    y += 90;
    let list = &s.world_summaries;
    let room = ((foot - 12 - y) / LINE).max(1) as usize;
    let at = scrolled(m, v, 3, list.len(), room);
    if list.is_empty() {
        v.p.text(x + 12, y + 10, 14, QUIET, t("No worlds yet."));
    }
    for (i, world) in list.iter().skip(at).take(room).enumerate() {
        let icon = [block::GRASS, block::SAND, block::SNOW, block::STONE, block::CLAY][world.seed as usize % 5];
        out = chosen(v.item_with_bin(x, y + i as i32 * LINE, w - 10, icon, &world.name, ""), world).or(out);
    }
    bar(v, x + w - 4, y, at, room, list.len());
    if v.button(x, foot, 120, t("Back"), false) {
        out = Some(Action::Back);
    }
    out
}

/// What a line of the lists of worlds and stories asks for.
fn chosen(pick: Pick, world: &WorldSummary) -> Option<Action> {
    match pick {
        Pick::Nothing => None,
        Pick::Open => Some(Action::World(world.id.clone())),
        Pick::Delete => Some(Action::Doom(world.clone())),
    }
}

fn together(m: &mut Menu, v: &mut View, s: &GameState) -> Option<Action> {
    let mut out = None;
    let (x, mut y, w, foot) = page(v, t("Play together"), 500);
    v.p.text(x + 12, y + 8, 14, 0xFFE0E4E8, t("Your name"));
    let mut name = core::mem::take(&mut m.player_name);
    v.field(x + 180, y, w - 180, "", &mut name, crate::net::protocol::NAME);
    m.player_name = name;
    let mut address = core::mem::take(&mut m.address);
    let enter = v.field(x, y + 46, w, t("Address or invitation"), &mut address, 160);
    let mut password = core::mem::take(&mut m.password);
    let enter = v.secret(x, y + 88, w - 132, t("Password, if there is one"), &mut password, 128) || enter;
    if v.button(x + w - 120, y + 88, 120, t("Join"), true) || enter {
        out = Some(Action::Join(address.clone()));
    }
    m.address = address;
    m.password = password;
    v.p.text(x + 12, y + 142, 13, QUIET, t("Games in the local network"));
    y += 168;
    let found = s.search.as_ref().map_or(&[][..], |search| &search.found);
    let room = ((foot - 12 - y) / LINE).max(1) as usize;
    let at = scrolled(m, v, 3, found.len(), room);
    if found.is_empty() {
        v.p.text(x + 12, y + 10, 14, TEXT, t("Looking for games…"));
    }
    for (i, (game, _)) in found.iter().skip(at).take(room).enumerate() {
        let [a, b, c, d] = game.ip;
        let address = format!("{}.{}.{}.{}", a, b, c, d);
        let note = tf("{} players, {}", &[&format!("{}", game.players), &address]);
        if v.item(x, y + i as i32 * LINE, w - 10, block::LAMP, &game.title, &note) {
            out = Some(Action::Join(address));
        }
    }
    bar(v, x + w - 4, y, at, room, found.len());
    if v.button(x, foot, 120, t("Back"), false) {
        out = Some(Action::Back);
    }
    out
}

fn perform(s: &mut GameState, action: Action) {
    if let Some(sound) = s.sound.as_mut().filter(|_| !matches!(action, Action::Settings(_))) {
        sound.near(crate::audio::sounds::CLICK, 0.6);
    }
    match action {
        Action::Go(AppMode::Keys) => show_keys(s),
        Action::Go(AppMode::Hosting) => show_house(s),
        Action::Go(mode) => {
            s.app_mode = mode;
            refresh_menu_state(s);
        }
        Action::Resume => resume(s),
        Action::Back => back(s),
        Action::Quit => ui::quit(),
        #[cfg(feature = "native")]
        Action::Update => {
            if crate::update::restart() {
                ui::quit();
            }
        }
        Action::Leave => {
            crate::session::leave(s);
            refresh_menu_state(s);
        }
        Action::Create => create_world(s),
        Action::Story => {
            let seed = anyos_std::sys::uptime_ms().wrapping_mul(1664525);
            if let Some(world) = crate::theatre::create(t("The last rail"), seed) {
                s.world_summaries = crate::save::load_world_summaries();
                load(s, &world.id, true);
            } else {
                s.menu.status = String::from(t("The world could not be created."));
            }
        }
        Action::Replay => {
            // Recreate the latest campaign's original landscape without opening a save.
            let of = s.world_summaries.iter().find(|w| crate::land::campaign(w.land))
                .map_or_else(|| crate::land::for_story(42), |w| crate::land::Origin { seed: w.seed, land: w.land });
            let mut preview = crate::save::fresh_world(of.seed, of.land, true);
            preview.trains = crate::theatre::waiting_train(of);
            begin(s, preview);
            crate::intro::start(s, true);
        }
        Action::World(id) => open_world(s, &id),
        Action::Doom(world) => {
            refresh_menu_state(s);
            s.menu.doomed = Some(world);
        }
        Action::Delete(id) => {
            // Nothing may write the world once more after it is gone.
            crate::saver::settle();
            let done = crate::save::delete_world(&id);
            s.world_summaries = crate::save::load_world_summaries();
            refresh_menu_state(s);
            if !done {
                s.menu.status = String::from(t("The world could not be deleted completely. Try it again."));
            }
        }
        Action::Join(address) => join(s, &address),
        Action::Open(true) => {
            let title = s.current_world_name.clone();
            let lock = |password: &str| Some(crate::net::gate::hash(password, crate::net::keys::fresh()?));
            let rules = match s.menu.plan.rules(&s.menu.house, &title, lock) {
                Ok(rules) => rules,
                Err(why) => return s.menu.status = String::from(t(why)),
            };
            if crate::session::open(s, rules.clone()) {
                crate::session::keep_house(s, &rules);
                s.menu.house = rules;
                s.menu.plan.password.clear();
                s.menu.status.clear();
                s.menu.focus = 0;
            } else {
                s.menu.status = String::from(t("The game could not be opened to others."));
            }
        }
        Action::Open(false) => {
            if matches!(s.session, Session::Host { .. }) {
                crate::session::close(s);
            }
        }
        Action::Invite(text) => {
            crate::pasteboard::copy(&text);
            s.menu.status = String::from(t("The invitation is copied. Send it to those who may join."));
        }
        Action::Away(name) => {
            if let Session::Host { server, .. } = &mut s.session {
                server.dismiss(&name, "You were sent away.");
            }
        }
        Action::Settings(new) => change(s, new),
        Action::Keep => {
            if let Some((old, _)) = s.menu.doubt_since.take() {
                let mut before = s.settings.clone();
                before.window = old;
                s.settings.save(&before);
            }
            s.menu.focus = 0;
        }
        Action::Fly(on) => s.player.set_flying(on),
        Action::Lessons => {
            s.lessons = crate::lessons::Lessons::default();
            s.settings.keep_lessons(0);
            s.menu.status = String::from(t("The introduction starts as soon as you play on."));
        }
    }
}

/// Change the settings. They apply at once and are kept.
fn change(s: &mut GameState, new: GameSettings) {
    let old = core::mem::replace(&mut s.settings, new);
    let outcome = crate::display::change(s, &old);
    if outcome == crate::display::Outcome::Refused {
        s.menu.status = String::from(t("The monitor does not take this resolution."));
    }
    if outcome == crate::display::Outcome::Doubt {
        // Kept only once somebody has seen it, or the next start would show
        // nothing again.
        let mut calm = s.settings.clone();
        calm.window = old.window.clone();
        calm.save(&old);
        let before = s.menu.doubt_since.take().map_or(old.window.clone(), |d| d.0);
        s.menu.doubt_since = Some((before, anyos_std::sys::uptime_ms()));
        s.menu.focus = 0;
    } else {
        s.settings.save(&old);
    }
    if s.settings.updates != old.updates {
        crate::update::automatic(s.settings.updates);
    }
    crate::state::apply_settings(s);
}

pub fn pause(s: &mut GameState) {
    crate::state::save_if_needed(s);
    s.app_mode = AppMode::Paused;
    refresh_menu_state(s);
}

/// Open the list of keys. Closing it leads back to where it was opened.
pub fn show_keys(s: &mut GameState) {
    crate::game::learn(s, crate::lessons::Deed::Keys);
    let from = s.app_mode;
    if from == AppMode::InGame {
        crate::state::save_if_needed(s);
    }
    s.app_mode = AppMode::Keys;
    refresh_menu_state(s);
    s.menu.keys_from = Some(from);
}

/// The page to open the world to others, set as it was the last time.
pub fn show_house(s: &mut GameState) {
    s.app_mode = AppMode::Hosting;
    refresh_menu_state(s);
    if !matches!(s.session, Session::Host { .. }) {
        s.menu.house = crate::session::house(s);
        s.menu.plan = Plan::of(&s.menu.house);
    }
}

fn resume(s: &mut GameState) {
    s.app_mode = AppMode::InGame;
    refresh_menu_state(s);
    crate::input::capture_mouse(s);
}

/// One step back, as the escape key and the buttons do it.
pub fn back(s: &mut GameState) {
    if let Some((old, _)) = s.menu.doubt_since.take() {
        let mut new = s.settings.clone();
        new.window = old;
        s.menu.focus = 0;
        // The old one is known to be good.
        let was = core::mem::replace(&mut s.settings, new);
        crate::display::change(s, &was);
        return;
    }
    if s.menu.doomed.is_some() {
        return refresh_menu_state(s);
    }
    match s.app_mode {
        AppMode::Paused => return resume(s),
        AppMode::Keys => match s.menu.keys_from.take() {
            Some(AppMode::InGame) => return resume(s),
            from => s.app_mode = from.unwrap_or(AppMode::MainMenu),
        },
        AppMode::Hosting => s.app_mode = AppMode::Paused,
        AppMode::Settings if s.in_world => s.app_mode = AppMode::Paused,
        AppMode::Together => {
            crate::session::close(s);
            s.app_mode = AppMode::MainMenu;
        }
        _ => s.app_mode = AppMode::MainMenu,
    }
    refresh_menu_state(s);
}

fn join(s: &mut GameState, address: &str) {
    if s.session.online() || address.trim().is_empty() {
        return;
    }
    let name = String::from(crate::net::protocol::clip(s.menu.player_name.trim(), crate::net::protocol::NAME));
    if name != s.settings.name() {
        let mut new = s.settings.clone();
        new.player_name = name;
        change(s, new);
    }
    let trust = core::mem::take(&mut s.menu.doubt);
    let password = s.menu.password.clone();
    let called = crate::session::join(s, address, &password, trust);
    s.menu.status = String::from(t(if called { "Connecting…" } else { "There is no game at this address." }));
}

/// A game with others is over, or never began.
pub fn ended(s: &mut GameState, why: &str) {
    if s.in_world {
        crate::input::release_mouse(s);
        crate::session::leave(s);
        refresh_menu_state(s);
    }
    s.menu.status = String::from(why);
}

/// Keep the list of games up to date while it is shown.
pub fn look_for_games(s: &mut GameState, now: u32) {
    if s.app_mode != AppMode::Together {
        s.search = None;
        return;
    }
    if s.search.is_none() {
        s.search = crate::net::lan::Search::new();
    }
    if let Some(search) = &mut s.search {
        search.step(now);
    }
}

#[cfg(target_family = "wasm")]
impl Menu {
    /// Whether a field for text has the focus.
    pub fn writes(&self) -> bool {
        self.writing
    }
}

/// A page has just been opened.
pub fn refresh_menu_state(s: &mut GameState) {
    let mut config = [0u8; 24];
    anyos_std::net::get_config(&mut config);
    let m = &mut s.menu;
    m.own_address = format!("{}.{}.{}.{}", config[0], config[1], config[2], config[3]);
    m.status.clear();
    m.keys.clear();
    m.clicked = false;
    m.focus = 0;
    m.scroll = 0;
    m.writing = false;
    m.doomed = None;
    s.canvas.focus();
}

fn create_world(s: &mut GameState) {
    let seed = anyos_std::sys::uptime_ms().wrapping_mul(1664525).wrapping_add(1013904223);
    let name = core::mem::take(&mut s.menu.world_name);
    if let Some(summary) = crate::save::create_world(&name, seed, !s.menu.creative) {
        s.world_summaries = crate::save::load_world_summaries();
        open_world(s, &summary.id);
    } else {
        s.menu.world_name = name;
        s.menu.status = String::from(t("The world could not be created."));
    }
}

pub(crate) fn open_world(s: &mut GameState, world_id: &str) {
    load(s, world_id, false);
}

fn load(s: &mut GameState, world_id: &str, new_story: bool) {
    let Some(snapshot) = crate::save::load_world(world_id) else {
        s.menu.status = String::from(t("The world could not be loaded."));
        return;
    };
    begin(s, snapshot);
    if new_story {
        crate::intro::start(s, false);
    } else {
        crate::theatre::greet(s);
    }
}

fn begin(s: &mut GameState, snapshot: crate::save::WorldSnapshot) {
    crate::state::load_runtime_world(s, snapshot);
    crate::state::apply_settings(s);
    s.app_mode = AppMode::InGame;
    refresh_menu_state(s);
}
