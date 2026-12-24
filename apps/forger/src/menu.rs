//! Start, worlds, pause and settings, as cards over the picture. The
//! controls are those of the system and follow its light or dark look.

use alloc::string::String;
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use ui::Widget;

use crate::logo;
use crate::save::WorldSummary;
use crate::settings::{DayLength, GameSettings};
use crate::state::{AppMode, GameState, STATE};

const PAD: i32 = 24;
const START_W: i32 = 300;
const WORLDS_W: i32 = 500;
const SETTINGS_W: i32 = 460;
const ROW: i32 = 40;

#[derive(Clone, Copy)]
pub struct MenuUi {
    overlay: ui::View,
    title: ui::ImageView,
    start: ui::Card,
    play: ui::Button,
    together: ui::Button,
    start_settings: ui::Button,
    quit: ui::Button,
    pause: ui::Card,
    resume: ui::Button,
    pause_settings: ui::Button,
    leave: ui::Button,
    open: ui::Toggle,
    open_note: ui::Label,
    games: ui::Card,
    player_name: ui::TextField,
    games_scroll: ui::ScrollView,
    games_list: ui::StackPanel,
    address: ui::TextField,
    join: ui::Button,
    games_back: ui::Button,
    worlds: ui::Card,
    worlds_scroll: ui::ScrollView,
    worlds_list: ui::StackPanel,
    survival: ui::Toggle,
    name: ui::TextField,
    create: ui::Button,
    worlds_back: ui::Button,
    settings: ui::Card,
    graphics: ui::DropDown,
    shadows: ui::Toggle,
    shadow_quality: ui::DropDown,
    reflections: ui::Toggle,
    day_length: ui::DropDown,
    mouse_speed: ui::Slider,
    show_fps: ui::Toggle,
    fly_label: ui::Label,
    fly: ui::Toggle,
    settings_back: ui::Button,
    status: ui::Label,
}

fn state() -> &'static mut GameState {
    unsafe { STATE.as_mut().unwrap() }
}

fn label(parent: &ui::Card, text: &str, x: i32, y: i32, w: i32, size: u32) -> ui::Label {
    let label = ui::Label::new(text);
    label.set_position(x, y);
    label.set_size(w as u32, size + 8);
    label.set_font_size(size);
    parent.add(&label);
    label
}

fn button(parent: &ui::Card, text: &str, x: i32, y: i32, w: i32) -> ui::Button {
    let button = ui::Button::new(text);
    button.set_position(x, y);
    button.set_size(w as u32, 32);
    parent.add(&button);
    button
}

/// A named row of the settings, its control ends at the right edge.
fn row(card: &ui::Card, n: i32, name: &str, control: &impl Widget, w: i32, h: i32) -> ui::Label {
    let y = 64 + n * ROW;
    let label = label(card, name, PAD, y + 5, 220, 14);
    let place = ui::Control::from_id(control.id());
    place.set_position(SETTINGS_W - PAD - w, y + (30 - h) / 2);
    place.set_size(w as u32, h as u32);
    card.add(control);
    label
}

pub fn build(window: &ui::Window, canvas_w: u32, canvas_h: u32, settings: &GameSettings) -> MenuUi {
    let overlay = ui::View::new();
    overlay.set_color(0x50000000);
    window.add(&overlay);

    let title = ui::ImageView::new(logo::WIDTH, logo::HEIGHT);
    title.set_scale_mode(ui::SCALE_FIT);
    let pixels = logo::draw(&crate::textures::generate_atlas(), 2);
    title.set_pixels(&pixels, logo::WIDTH * 2, logo::HEIGHT * 2);
    overlay.add(&title);

    let inner = START_W - 2 * PAD;
    let start = ui::Card::new();
    overlay.add(&start);
    let play = button(&start, t("Play"), PAD, PAD, inner);
    let together = button(&start, t("Play together"), PAD, PAD + 42, inner);
    let start_settings = button(&start, t("Settings"), PAD, PAD + 84, inner);
    let quit = button(&start, t("Quit game"), PAD, PAD + 126, inner);

    let pause = ui::Card::new();
    overlay.add(&pause);
    label(&pause, t("Paused"), PAD, 18, inner, 18);
    let resume = button(&pause, t("Resume"), PAD, 60, inner);
    let pause_settings = button(&pause, t("Settings"), PAD, 102, inner);
    let leave = button(&pause, t("Main menu"), PAD, 144, inner);
    label(&pause, t("Open to the local network"), PAD, 194, inner - 50, 14);
    let open = ui::Toggle::new(false);
    open.set_position(START_W - PAD - 44, 192);
    open.set_size(44, 24);
    pause.add(&open);
    let open_note = label(&pause, "", PAD, 222, inner, 12);
    open_note.set_size(inner as u32, 34);

    let games = ui::Card::new();
    overlay.add(&games);
    label(&games, t("Play together"), PAD, 18, 220, 18);
    let w = WORLDS_W - 2 * PAD;
    label(&games, t("Your name"), PAD, 65, 140, 14);
    let player_name = ui::TextField::new();
    player_name.set_position(PAD + 150, 60);
    player_name.set_size((w - 150) as u32, 32);
    player_name.set_text(&settings.name());
    games.add(&player_name);
    label(&games, t("Games in the local network"), PAD, 106, w, 14);
    let games_scroll = ui::ScrollView::new();
    games_scroll.set_position(PAD, 132);
    games_scroll.set_size(w as u32, 132);
    games.add(&games_scroll);
    let games_list = ui::StackPanel::vertical();
    games_scroll.add(&games_list);
    let address = ui::TextField::new();
    address.set_placeholder(t("Address of another game"));
    address.set_position(PAD, 278);
    address.set_size((w - 122) as u32, 32);
    games.add(&address);
    let join = button(&games, t("Join"), WORLDS_W - PAD - 110, 278, 110);
    let games_back = button(&games, t("Back"), PAD, 330, 110);

    let worlds = ui::Card::new();
    overlay.add(&worlds);
    label(&worlds, t("Worlds"), PAD, 18, 220, 18);
    label(&worlds, t("Survival"), WORLDS_W - PAD - 150, 22, 90, 14).set_text_align(ui::TEXT_ALIGN_RIGHT);
    let survival = ui::Toggle::new(true);
    survival.set_position(WORLDS_W - PAD - 44, 20);
    worlds.add(&survival);
    let name = ui::TextField::new();
    name.set_placeholder(t("Name of the new world"));
    name.set_position(PAD, 60);
    name.set_size((WORLDS_W - 2 * PAD - 122) as u32, 32);
    worlds.add(&name);
    let create = button(&worlds, t("Create"), WORLDS_W - PAD - 110, 60, 110);
    let worlds_scroll = ui::ScrollView::new();
    worlds_scroll.set_position(PAD, 108);
    worlds.add(&worlds_scroll);
    let worlds_list = ui::StackPanel::vertical();
    worlds_scroll.add(&worlds_list);
    let worlds_back = button(&worlds, t("Back"), PAD, 0, 110);

    let card = ui::Card::new();
    overlay.add(&card);
    label(&card, t("Settings"), PAD, 18, 220, 18);
    let graphics = ui::DropDown::new(t("Fast|Normal|High"));
    row(&card, 0, t("Graphics quality"), &graphics, 150, 28);
    let shadows = ui::Toggle::new(settings.shadows_enabled);
    row(&card, 1, t("Shadows"), &shadows, 44, 24);
    let shadow_quality = ui::DropDown::new(t("Soft|Normal|Sharp"));
    row(&card, 2, t("Shadow quality"), &shadow_quality, 150, 28);
    let reflections = ui::Toggle::new(settings.reflections);
    row(&card, 3, t("Water reflections"), &reflections, 44, 24);
    let day_length = ui::DropDown::new(t("Short|Normal|Long"));
    row(&card, 4, t("Day length"), &day_length, 150, 28);
    let mouse_speed = ui::Slider::new(settings.mouse_speed);
    row(&card, 5, t("Mouse speed"), &mouse_speed, 150, 24);
    let show_fps = ui::Toggle::new(settings.show_fps);
    row(&card, 6, t("Show frame rate"), &show_fps, 44, 24);
    let fly = ui::Toggle::new(false);
    let fly_label = row(&card, 7, t("Fly"), &fly, 44, 24);
    let settings_back = button(&card, t("Back"), PAD, 0, 110);

    let status = ui::Label::new("");
    status.set_text_color(0xFFFFFFFF);
    status.set_text_align(ui::TEXT_ALIGN_CENTER);
    overlay.add(&status);

    let ui = MenuUi {
        overlay,
        title,
        start,
        play,
        together,
        start_settings,
        quit,
        pause,
        resume,
        pause_settings,
        leave,
        open,
        open_note,
        games,
        player_name,
        games_scroll,
        games_list,
        address,
        join,
        games_back,
        worlds,
        worlds_scroll,
        worlds_list,
        survival,
        name,
        create,
        worlds_back,
        settings: card,
        graphics,
        shadows,
        shadow_quality,
        reflections,
        day_length,
        mouse_speed,
        show_fps,
        fly_label,
        fly,
        settings_back,
        status,
    };
    sync_settings(&ui, settings);
    layout(&ui, canvas_w, canvas_h);
    wire_callbacks(ui);
    ui
}

/// Centre a card below `top`, moved up where the window is low.
fn centre(card: &ui::Card, cw: i32, ch: i32, top: i32, w: i32, h: i32) {
    let y = ((ch - h) / 2).max(top).min(ch - h - 8).max(8);
    card.set_position((cw - w) / 2, y);
    card.set_size(w as u32, h as u32);
}

pub fn layout(ui: &MenuUi, canvas_w: u32, canvas_h: u32) {
    let (cw, ch) = (canvas_w as i32, canvas_h as i32);
    ui.overlay.set_position(0, 0);
    ui.overlay.set_size(canvas_w, canvas_h);
    let title_y = (ch / 8).max(16);
    ui.title.set_position((cw - logo::WIDTH as i32) / 2, title_y);
    ui.title.set_size(logo::WIDTH, logo::HEIGHT);

    centre(&ui.start, cw, ch, title_y + logo::HEIGHT as i32 + 36, START_W, 2 * PAD + 158);
    centre(&ui.pause, cw, ch, 8, START_W, 262);
    centre(&ui.games, cw, ch, 8, WORLDS_W, 386);

    let h = (ch - 80).clamp(260, 440);
    centre(&ui.worlds, cw, ch, 8, WORLDS_W, h);
    let inner = (WORLDS_W - 2 * PAD) as u32;
    ui.worlds_scroll.set_size(inner, (h - 108 - 72) as u32);
    ui.worlds_list.set_size(inner - 12, 80);
    ui.worlds_back.set_position(PAD, h - PAD - 32);

    let h = 64 + 8 * ROW + 16 + 32 + PAD;
    centre(&ui.settings, cw, ch, 8, SETTINGS_W, h);
    ui.settings_back.set_position(SETTINGS_W - PAD - 110, h - PAD - 32);

    ui.status.set_position(0, ch - 34);
    ui.status.set_size(canvas_w, 22);
}

fn show_mode(s: &GameState) {
    let ui = &s.menu_ui;
    let mode = s.app_mode;
    ui.overlay.set_visible(mode != AppMode::InGame);
    ui.title.set_visible(mode == AppMode::MainMenu);
    ui.start.set_visible(mode == AppMode::MainMenu);
    ui.pause.set_visible(mode == AppMode::Paused);
    ui.worlds.set_visible(mode == AppMode::WorldSelect);
    ui.settings.set_visible(mode == AppMode::Settings);
    ui.games.set_visible(mode == AppMode::Together);
    if mode == AppMode::Paused {
        show_open(s);
    }
    // Flying belongs to the open world, and only where it is allowed.
    let fly = s.in_world && !s.vitals.survival;
    ui.fly_label.set_visible(fly);
    ui.fly.set_visible(fly);
    if fly {
        ui.fly.set_state(s.player.is_flying() as u32);
    }
}

/// The switch for others, and where they find this game.
fn show_open(s: &GameState) {
    use crate::session::Session;
    let ui = &s.menu_ui;
    let guest = matches!(s.session, Session::Guest { .. });
    let host = matches!(s.session, Session::Host { .. });
    ui.open.set_enabled(!guest && !s.current_world_id.is_empty());
    ui.open.set_state(host as u32);
    let mut config = [0u8; 24];
    anyos_std::net::get_config(&mut config);
    ui.open_note.set_text(&match host {
        true => tf("Others join with {}", &[&alloc::format!("{}.{}.{}.{}", config[0], config[1], config[2], config[3])]),
        false if guest => String::from(t("You are a guest in this world")),
        false => String::new(),
    });
}

fn sync_settings(ui: &MenuUi, settings: &GameSettings) {
    ui.graphics.set_selected_index(settings.graphics_quality_index());
    ui.shadows.set_state(settings.shadows_enabled as u32);
    ui.shadow_quality.set_selected_index(settings.shadow_quality_index());
    ui.shadow_quality.set_enabled(settings.shadows_enabled);
    ui.reflections.set_state(settings.reflections as u32);
    ui.day_length.set_selected_index(settings.day_length as u32);
    ui.mouse_speed.set_state(settings.mouse_speed);
    ui.show_fps.set_state(settings.show_fps as u32);
}

fn set_status(ui: &MenuUi, text: &str) {
    ui.status.set_text(text);
}

fn refresh_world_list(ui: &MenuUi, worlds: &[WorldSummary]) {
    ui.worlds_list.clear();
    let w = WORLDS_W - 2 * PAD - 12;
    let mut height = 0u32;
    if worlds.is_empty() {
        let empty = ui::Label::new(t("No worlds yet."));
        empty.set_size(w as u32, 24);
        ui.worlds_list.add(&empty);
    }
    for summary in worlds {
        let row = ui::View::new();
        row.set_size(w as u32, 44);
        ui.worlds_list.add(&row);
        let name = ui::Label::new(&summary.name);
        name.set_position(0, 12);
        name.set_size((w - 110) as u32, 22);
        name.set_font_size(14);
        row.add(&name);
        let open = ui::Button::new(t("Play"));
        open.set_position(w - 96, 6);
        open.set_size(90, 30);
        let id = summary.id.clone();
        open.on_click(move |_| open_world(state(), &id));
        row.add(&open);
        height += 44;
    }
    ui.worlds_list.set_size(w as u32, height.max(80));
}

fn read_text(field: &ui::TextField) -> String {
    let mut buf = [0u8; 128];
    let len = (field.get_text(&mut buf) as usize).min(buf.len());
    core::str::from_utf8(&buf[..len])
        .map(|s| String::from(s.trim_end_matches('\0')))
        .unwrap_or_default()
}

fn go(mode: AppMode) {
    let s = state();
    s.app_mode = mode;
    refresh_menu_state(s);
}

/// Change a setting. It applies at once and is kept.
fn change(edit: impl FnOnce(&mut GameSettings)) {
    let s = state();
    let old = s.settings.clone();
    edit(&mut s.settings);
    s.settings.save(&old);
    crate::state::apply_settings(s);
    s.menu_ui.shadow_quality.set_enabled(s.settings.shadows_enabled);
}

fn wire_callbacks(ui: MenuUi) {
    ui.play.on_click(|_| go(AppMode::WorldSelect));
    ui.start_settings.on_click(|_| go(AppMode::Settings));
    ui.quit.on_click(|_| ui::quit());
    ui.resume.on_click(|_| resume(state()));
    ui.pause_settings.on_click(|_| go(AppMode::Settings));
    ui.leave.on_click(|_| {
        let s = state();
        crate::session::leave(s);
        refresh_menu_state(s);
    });
    ui.together.on_click(|_| go(AppMode::Together));
    ui.games_back.on_click(|_| back(state()));
    ui.join.on_click(|_| join(state(), &read_text(&state().menu_ui.address)));
    ui.address.on_submit(|_| join(state(), &read_text(&state().menu_ui.address)));
    ui.open.on_checked_changed(|e| {
        let s = state();
        if e.checked {
            if !crate::session::open(s) {
                set_status(&s.menu_ui, t("The game could not be opened to others."));
            }
        } else if matches!(s.session, crate::session::Session::Host { .. }) {
            crate::session::close(s);
        }
        show_open(s);
    });
    ui.worlds_back.on_click(|_| back(state()));
    ui.settings_back.on_click(|_| back(state()));
    ui.create.on_click(|_| create_world_from_field(state()));
    ui.name.on_submit(|_| create_world_from_field(state()));

    ui.graphics.on_selection_changed(|e| change(|c| c.set_graphics_quality_from_index(e.index)));
    ui.shadows.on_checked_changed(|e| change(|c| c.shadows_enabled = e.checked));
    ui.shadow_quality.on_selection_changed(|e| change(|c| c.set_shadow_quality_from_index(e.index)));
    ui.reflections.on_checked_changed(|e| change(|c| c.reflections = e.checked));
    ui.day_length.on_selection_changed(|e| {
        change(|c| {
            c.day_length = match e.index {
                0 => DayLength::Short,
                2 => DayLength::Long,
                _ => DayLength::Normal,
            }
        })
    });
    ui.mouse_speed.on_value_changed(|e| change(|c| c.mouse_speed = e.value.min(100)));
    ui.show_fps.on_checked_changed(|e| change(|c| c.show_fps = e.checked));
    ui.fly.on_checked_changed(|e| {
        let s = state();
        if s.in_world && !s.vitals.survival {
            s.player.set_flying(e.checked);
        }
    });
}

pub fn pause(s: &mut GameState) {
    crate::save_if_needed(s);
    s.app_mode = AppMode::Paused;
    refresh_menu_state(s);
}

fn resume(s: &mut GameState) {
    s.app_mode = AppMode::InGame;
    refresh_menu_state(s);
    s.canvas.focus();
    crate::capture_mouse(s);
}

/// One step back, as the escape key and the buttons do it.
pub fn back(s: &mut GameState) {
    match s.app_mode {
        AppMode::Paused => return resume(s),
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
    let name = read_text(&s.menu_ui.player_name);
    let name = String::from(crate::net::protocol::clip(name.trim(), crate::net::protocol::NAME));
    if name != s.settings.name() {
        change(|c| c.player_name = name);
    }
    let called = crate::session::join(s, address);
    set_status(&s.menu_ui, t(if called { "Connecting…" } else { "There is no game at this address." }));
}

/// A game with others is over, or never began.
pub fn ended(s: &mut GameState, why: &str) {
    if s.in_world {
        crate::release_mouse(s);
        crate::session::leave(s);
        refresh_menu_state(s);
    }
    set_status(&s.menu_ui, why);
}

/// Keep the list of games up to date while it is shown.
pub fn look_for_games(s: &mut GameState, now: u32) {
    if s.app_mode != AppMode::Together {
        s.search = None;
        return;
    }
    let fresh = s.search.is_none();
    if fresh {
        s.search = crate::net::lan::Search::new();
    }
    let changed = s.search.as_mut().is_some_and(|search| search.step(now));
    if !fresh && !changed {
        return;
    }
    let list = s.menu_ui.games_list;
    list.clear();
    let w = WORLDS_W - 2 * PAD - 12;
    let found = s.search.as_ref().map_or(&[][..], |search| &search.found);
    if found.is_empty() {
        let empty = ui::Label::new(t("Looking for games…"));
        empty.set_size(w as u32, 24);
        list.add(&empty);
    }
    for (game, _) in found {
        let row = ui::View::new();
        row.set_size(w as u32, 44);
        list.add(&row);
        let name = ui::Label::new(&game.title);
        name.set_position(0, 4);
        name.set_size((w - 110) as u32, 20);
        name.set_font_size(14);
        row.add(&name);
        let [a, b, c, d] = game.ip;
        let address = alloc::format!("{}.{}.{}.{}", a, b, c, d);
        let note = ui::Label::new(&tf("{} players, {}", &[&alloc::format!("{}", game.players), &address]));
        note.set_position(0, 24);
        note.set_size((w - 110) as u32, 16);
        note.set_font_size(11);
        row.add(&note);
        let open = ui::Button::new(t("Join"));
        open.set_position(w - 96, 6);
        open.set_size(90, 30);
        open.on_click(move |_| join(state(), &address));
        row.add(&open);
    }
    list.set_size(w as u32, (found.len() as u32 * 44).max(80));
}

pub fn refresh_menu_state(s: &mut GameState) {
    sync_settings(&s.menu_ui, &s.settings);
    show_mode(s);
    set_status(&s.menu_ui, "");
    if s.app_mode == AppMode::Paused {
        s.menu_ui.resume.focus();
    }
    if s.app_mode == AppMode::WorldSelect {
        refresh_world_list(&s.menu_ui, &s.world_summaries);
        s.menu_ui.name.focus();
    }
}

fn create_world_from_field(s: &mut GameState) {
    let name = read_text(&s.menu_ui.name);
    let seed = anyos_std::sys::uptime_ms()
        .wrapping_mul(1664525)
        .wrapping_add(1013904223);
    if let Some(summary) = crate::save::create_world(&name, seed, s.menu_ui.survival.get_state() != 0) {
        s.world_summaries = crate::save::load_world_summaries();
        s.menu_ui.name.set_text("");
        open_world(s, &summary.id);
    } else {
        set_status(&s.menu_ui, t("The world could not be created."));
        s.menu_ui.name.focus();
    }
}

fn open_world(s: &mut GameState, world_id: &str) {
    let Some(snapshot) = crate::save::load_world(world_id) else {
        set_status(&s.menu_ui, t("The world could not be loaded."));
        return;
    };
    crate::state::load_runtime_world(s, snapshot);
    crate::state::apply_settings(s);
    s.app_mode = AppMode::InGame;
    refresh_menu_state(s);
    s.canvas.focus();
}
