//! Sudoku with four levels. This file connects the window with the game
//! (`game`, `logic`), the maker of puzzles (`puzzle`, `maker`), the texts of
//! hints (`words`) and the picture (`view`).

#![no_std]
#![no_main]

mod game;
mod logic;
mod maker;
mod puzzle;
mod view;
mod words;

use anyos_std::{format, i18n, i18n::t, String, Vec};
use game::{Act, Game, Hint};
use libanyui_client as ui;
use libgamekit::{board::Board, clock, clock::Clock, commands, commands::Commands, panel::Panel, statistics, statistics::Record, store::Store};
use ui::Widget;
use view::{Look, Shown, View};

anyos_std::entry!(main);

const NEW: u32 = 1;
const RESTART: u32 = 2;
const STATISTICS: u32 = 3;
const QUIT: u32 = 4;
const PAUSE: u32 = 5;
/// The level follows.
const LEVEL: u32 = 30;
const UNDO: u32 = 10;
const REDO: u32 = 11;
const HINT: u32 = 12;
const CLEAR: u32 = 13;
const NOTES: u32 = 14;
const ALL_NOTES: u32 = 15;
const MISTAKES: u32 = 20;
const SAME: u32 = 21;
const TIDY: u32 = 22;

const SIDE_W: u32 = 214;
const KEY_W: u32 = 60;
const LEVEL_NAMES: [&str; 4] = ["Easy", "Medium", "Hard", "Expert"];

struct App {
    win: ui::Window,
    menu: Commands,
    view: View,
    panel: Panel,
    game: Game,
    level: usize,
    store: Store,
    clock: Clock,
    undo: ui::IconButton,
    redo: ui::IconButton,
    pause: ui::IconButton,
    hint_key: ui::IconButton,
    keys: Vec<ui::Button>,
    notes_key: ui::Button,
    clear_key: ui::Button,
    hint_card: ui::Card,
    hint_open: bool,
    hint_title: ui::Label,
    hint_text: ui::Label,
    hint_enter: ui::Button,
    time: ui::Label,
    level_text: ui::Label,
    left_text: ui::Label,
    /// Digits go into the notes.
    notes: bool,
    paused: bool,
    counted: bool,
    changed: bool,
    waits_for_puzzle: bool,
    /// Hints were used, so the time does not count as the best.
    hinted: bool,
    found: Option<(usize, u8)>,
    frames: u32,
}

anyos_std::global_app_state!(App);

fn main() {
    if !ui::init() {
        return;
    }
    i18n::init();
    let store = Store::open("sudoku");
    let win = ui::Window::new(t("Sudoku"), -1, -1, 800, 640);

    let bar = ui::bars::toolbar(&win);
    let new = bar.add_tool("plus", t("New Game"));
    let undo = bar.add_tool("arrow-back-up", t("Undo"));
    let redo = bar.add_tool("arrow-forward-up", t("Redo"));
    let hint = bar.add_tool("bulb", t("Show a Hint"));
    let pause = bar.add_tool("player-pause", t("Pause"));

    let status = ui::bars::status_bar(&win);
    let time = ui::bars::status_text(&status, ui::DOCK_LEFT, 150, ui::TEXT_ALIGN_LEFT);
    let left_text = ui::bars::status_text(&status, ui::DOCK_RIGHT, 190, ui::TEXT_ALIGN_RIGHT);
    let level_text = ui::bars::status_text(&status, ui::DOCK_FILL, 200, ui::TEXT_ALIGN_CENTER);

    let side = ui::View::new();
    side.set_dock(ui::DOCK_RIGHT);
    side.set_size(SIDE_W, 500);
    side.set_color(ui::theme::colors().window_bg);
    win.add(&side);
    let mut keys = Vec::new();
    for digit in 1..=9 {
        let key = ui::Button::new(&format!("{digit}"));
        key.set_font_size(20);
        key.on_click(move |_| enter(digit as u8, app().notes));
        side.add(&key);
        keys.push(key);
    }
    let wide = 3 * KEY_W + 16;
    let notes_key = ui::Button::new(t("Notes"));
    side.add(&notes_key);
    let clear = ui::Button::new(t("Erase"));
    side.add(&clear);
    let hint_card = ui::Card::new();
    let hint_title = ui::Label::new("");
    hint_title.set_font(1);
    hint_title.set_font_size(14);
    hint_title.set_position(14, 12);
    hint_title.set_size(wide - 28, 20);
    let hint_text = ui::Label::new("");
    hint_text.set_font_size(13);
    hint_text.set_position(14, 38);
    let hint_enter = ui::Button::new("");
    ui::form::primary(&hint_enter);
    hint_card.add(&hint_title);
    hint_card.add(&hint_text);
    hint_card.add(&hint_enter);
    hint_card.set_visible(false);
    side.add(&hint_card);

    let board = Board::new(&win);
    let panel = Panel::new(&win, panel_action);

    let saved = Game::load(store.text("game")).filter(|g| !g.solved());
    let restored = saved.is_some();
    let level = (store.number("level") as usize).min(3);
    let menu = Commands::new(ui::MenuBar::set(win.id(), menu().build()));
    unsafe {
        APP = Some(App {
            win,
            menu,
            view: View::new(board),
            panel,
            game: saved.unwrap_or_else(|| Game::new(FIRST).expect("a valid puzzle")),
            level,
            clock: Clock::at(if restored { store.number("seconds") } else { 0 }),
            hinted: restored && store.flag("hinted", false),
            store,
            undo,
            redo,
            pause,
            hint_key: hint,
            keys,
            notes_key,
            clear_key: clear,
            hint_card,
            hint_open: false,
            hint_title,
            hint_text,
            hint_enter,
            time,
            level_text,
            left_text,
            notes: false,
            paused: false,
            counted: !restored,
            changed: false,
            waits_for_puzzle: !restored,
            found: None,
            frames: 0,
        });
    }
    let a = app();
    a.menu.on_item(run);
    new.on_click(|_| run(NEW));
    a.undo.on_click(|_| run(UNDO));
    a.redo.on_click(|_| run(REDO));
    a.hint_key.on_click(|_| run(HINT));
    a.pause.on_click(|_| run(PAUSE));
    a.notes_key.on_click(|_| run(NOTES));
    a.clear_key.on_click(|_| run(CLEAR));
    a.hint_enter.on_click(|_| follow_hint());
    let canvas = &a.view.board.canvas;
    canvas.on_mouse_down(|_, _, button| {
        let a = app();
        if a.paused || button > 2 {
            return;
        }
        if let Some(cell) = a.view.hit(a.view.board.pointer()) {
            choose(cell);
        }
    });
    a.win.on_key_down(key);
    a.win.on_blur(|_| app().clock.stop());
    a.win.on_focus(|_| resume());
    a.win.on_theme_changed(|_| {
        app().panel.recolor();
        refresh();
    });
    a.win.on_close(|_| {
        save();
        ui::quit();
    });
    arrange();
    options_changed();
    refresh();
    resume();
    canvas.focus();
    ui::set_timer(100, tick);
    ui::run();
    app().store.finish();
    ui::shutdown();
}

/// Places the keys beside the board. In a low window they move together, and a
/// hint covers them.
fn arrange() {
    let a = app();
    let low = a.view.board.canvas.get_size().1 < 420;
    let (top, high, gap) = if low { (8, 34, 6) } else { (18, 48, 8) };
    for (n, key) in a.keys.iter().enumerate() {
        let (column, row) = (n as i32 % 3, n as i32 / 3);
        key.set_position(column * (KEY_W as i32 + 8), top + row * (high + gap));
        key.set_size(KEY_W, high as u32);
    }
    let below = top + 3 * (high + gap) + 4;
    let half = (3 * KEY_W + 8) / 2;
    a.notes_key.set_position(0, below);
    a.clear_key.set_position(half as i32 + 8, below);
    for key in [&a.notes_key, &a.clear_key] {
        key.set_size(half, high.min(34) as u32);
        key.set_visible(!(low && a.hint_open));
    }
    a.hint_card.set_position(0, if low { 4 } else { below + 50 });
}

/// Stands in until the first own puzzle is ready.
const FIRST: logic::Grid = [
    5, 3, 0, 0, 7, 0, 0, 0, 0, 6, 0, 0, 1, 9, 5, 0, 0, 0, 0, 9, 8, 0, 0, 0, 0, 6, 0, 8, 0, 0, 0, 6, 0, 0, 0, 3, 4, 0, 0, 8, 0,
    3, 0, 0, 1, 7, 0, 0, 0, 2, 0, 0, 0, 6, 0, 6, 0, 0, 0, 0, 2, 8, 0, 0, 0, 0, 4, 1, 9, 0, 0, 5, 0, 0, 0, 0, 8, 0, 0, 7, 9,
];

fn menu() -> ui::MenuBarBuilder {
    let mut game = ui::MenuBarBuilder::new()
        .menu(t("Game"))
        .item_with_icon(NEW, &commands::with_ctrl(t("New Game"), "N"), 0, "plus")
        .item(RESTART, t("Start This Game Again"), 0)
        .item_with_icon(PAUSE, &format!("{}\tP", t("Pause")), 0, "player-pause")
        .separator();
    for (n, name) in LEVEL_NAMES.iter().enumerate() {
        game = game.item(LEVEL + n as u32, t(name), 0);
    }
    game.separator()
        .item(STATISTICS, t("Statistics..."), 0)
        .separator()
        .item(QUIT, &commands::with_ctrl(t("Quit"), "Q"), 0)
        .end_menu()
        .menu(t("Edit"))
        .item_with_icon(UNDO, &commands::with_ctrl(t("Undo"), "Z"), 0, "arrow-back-up")
        .item_with_icon(REDO, &commands::with_ctrl(t("Redo"), "Y"), 0, "arrow-forward-up")
        .separator()
        .item(NOTES, &format!("{}\tN", t("Notes")), 0)
        .item(ALL_NOTES, t("Write All Notes"), 0)
        .item(CLEAR, &format!("{}\t{}", t("Erase"), t("Del")), 0)
        .separator()
        .item_with_icon(HINT, &format!("{}\tH", t("Show a Hint")), 0, "bulb")
        .end_menu()
        .menu(t("View"))
        .item(MISTAKES, t("Show Mistakes"), 0)
        .item(SAME, t("Highlight Equal Digits"), 0)
        .item(TIDY, t("Tidy Up Notes"), 0)
        .end_menu()
}

fn run(command: u32) {
    let a = app();
    match command {
        NEW => ask_for_new(a.level),
        n if (LEVEL..LEVEL + 4).contains(&n) => ask_for_new((n - LEVEL) as usize),
        RESTART => {
            // The same as taking back every step: no loss, and the time goes on.
            let (clock, hinted) = (core::mem::take(&mut a.clock), a.hinted);
            a.game.restart();
            begin();
            (a.clock, a.hinted) = (clock, hinted);
        }
        PAUSE => pause(!a.paused),
        STATISTICS => show_statistics(),
        QUIT => {
            save();
            ui::quit();
        }
        MISTAKES | SAME | TIDY => {
            let (key, usual) = option(command);
            let on = !a.store.flag(key, usual);
            a.store.set(key, on);
            options_changed();
            refresh();
        }
        _ if a.paused || a.waits_for_puzzle || a.game.solved() => {}
        UNDO | REDO => {
            let done = if command == UNDO { a.game.undo() } else { a.game.redo() };
            if done {
                changed();
            }
        }
        HINT => hint(),
        CLEAR => act(Act::Clear { cell: a.view.chosen as u8 }),
        ALL_NOTES => act(Act::AllNotes),
        NOTES => {
            a.notes = !a.notes;
            refresh();
        }
        _ => {}
    }
}

/// Name in the saved file and what holds at first.
fn option(command: u32) -> (&'static str, bool) {
    match command {
        MISTAKES => ("mistakes", false),
        SAME => ("same", true),
        _ => ("tidy", true),
    }
}

fn is_on(command: u32) -> bool {
    let (key, usual) = option(command);
    app().store.flag(key, usual)
}

fn options_changed() {
    let a = app();
    for command in [MISTAKES, SAME, TIDY] {
        a.menu.check(command, is_on(command));
    }
    for n in 0..4 {
        a.menu.check(LEVEL + n as u32, n == a.level);
    }
    a.changed = true;
}

fn ask_for_new(level: usize) {
    let a = app();
    if !a.game.begun() || a.game.solved() {
        return new_game(level);
    }
    ui::MessageBox::offer(t("Start a new game?"), t("The game you are playing counts as lost."), t("New Game"), move || new_game(level));
}

fn new_game(level: usize) {
    count_loss();
    let a = app();
    a.level = level;
    a.store.set("level", level as u64);
    a.waits_for_puzzle = true;
    a.panel.hide();
    options_changed();
    try_puzzle();
    refresh();
}

fn try_puzzle() {
    let a = app();
    let Some(game) = maker::take(a.level).and_then(Game::new) else { return };
    a.game = game;
    a.waits_for_puzzle = false;
    begin();
    // The one after this is ready by then.
    maker::prepare(a.level);
}

fn begin() {
    let a = app();
    a.clock = Clock::default();
    a.counted = false;
    a.hinted = false;
    a.paused = false;
    a.view.chosen = a.game.given.iter().position(|d| *d == 0).unwrap_or(0);
    a.panel.hide();
    a.view.board.canvas.focus();
    changed();
}

fn records() -> [Record; 4] {
    core::array::from_fn(|n| Record::read(&app().store.data["records"][LEVEL_NAMES[n]]))
}

fn keep_records(records: [Record; 4]) {
    let mut value = anyos_std::json::Value::new_object();
    for (name, record) in LEVEL_NAMES.iter().zip(records) {
        value.set(name, record.write());
    }
    app().store.data.set("records", value);
    app().changed = true;
}

fn count_loss() {
    let a = app();
    if !a.counted && a.game.begun() && !a.game.solved() {
        a.counted = true;
        let mut records = records();
        records[a.level].lose();
        keep_records(records);
    }
}

fn show_statistics() {
    let shown: Vec<(String, Record)> = LEVEL_NAMES.iter().zip(records()).map(|(name, record)| (String::from(t(name)), record)).collect();
    statistics::show(&app().win, &shown, app().level, false, || keep_records([Record::default(); 4]));
}

fn choose(cell: usize) {
    let a = app();
    a.view.chosen = cell;
    hide_hint();
    a.view.board.canvas.focus();
    refresh();
}

fn enter(digit: u8, note: bool) {
    let a = app();
    let cell = a.view.chosen as u8;
    let there = a.game.position().grid[cell as usize];
    if note {
        act(Act::Note { cell, digit });
    } else if there == digit {
        // The same digit once more takes it away.
        act(Act::Clear { cell });
    } else {
        act(Act::Digit { cell, digit, tidy: is_on(TIDY) });
    }
    a.view.board.canvas.focus();
}

fn act(act: Act) {
    let a = app();
    if a.paused || a.waits_for_puzzle || a.game.solved() || !a.game.act(act) {
        return;
    }
    if let Act::Digit { cell, .. } = act {
        a.view.grow(cell as usize);
    }
    changed();
    if a.game.solved() {
        a.clock.stop();
        let mut records = records();
        records[a.level].win(a.clock.seconds(), 0, !a.hinted);
        a.counted = true;
        keep_records(records);
        a.view.celebrate();
        animate();
    }
}

/// After every change of the position.
fn changed() {
    app().changed = true;
    hide_hint();
    resume();
    refresh();
}

fn hide_hint() {
    let a = app();
    a.view.hint = None;
    a.found = None;
    a.hint_card.set_visible(false);
    a.hint_open = false;
    arrange();
}

fn hint() {
    let a = app();
    let (title, text, shown, action) = match a.game.hint() {
        Some(Hint::Wrong(cell)) => {
            a.found = Some((cell, 0));
            let shown = Shown { cell: Some(cell), ..Shown::default() };
            (t("A mistake"), String::from(t("This digit is not right.")), shown, t("Erase"))
        }
        Some(Hint::Step(step)) => {
            a.found = step.place;
            let action = if step.place.is_some() { t("Enter Digit") } else { t("Next Hint") };
            let text = words::reason(&step);
            let title = words::title(&step);
            (title, text, Shown { unit: step.unit, because: step.because, cell: step.place.map(|p| p.0), remove: step.remove }, action)
        }
        None => return,
    };
    a.hinted = true;
    if let Some((cell, _)) = a.found {
        a.view.chosen = cell;
    }
    a.view.hint = Some(shown);
    a.hint_title.set_text(title);
    // The label breaks no lines on its own.
    let width = 3 * KEY_W + 16 - 28;
    let lines = wrapped(&text, width);
    let height = lines.lines().count() as u32 * 18;
    a.hint_text.set_text(&lines);
    a.hint_text.set_size(width, height);
    a.hint_enter.set_text(action);
    a.hint_enter.set_position(14, 38 + height as i32 + 12);
    a.hint_enter.set_size(width, 32);
    a.hint_card.set_size(width + 28, 38 + height + 12 + 32 + 14);
    a.hint_card.set_visible(true);
    a.hint_open = true;
    arrange();
    animate();
}

fn wrapped(text: &str, width: u32) -> String {
    let (mut all, mut line) = (String::new(), String::new());
    for word in text.split(' ') {
        let longer = if line.is_empty() { String::from(word) } else { format!("{line} {word}") };
        if !line.is_empty() && ui::measure_text(&longer, 0, 13).0 > width {
            all.push_str(&line);
            all.push('\n');
            line = String::from(word);
        } else {
            line = longer;
        }
    }
    all + &line
}

fn follow_hint() {
    match app().found {
        Some((cell, 0)) => act(Act::Clear { cell: cell as u8 }),
        Some((cell, digit)) => act(Act::Digit { cell: cell as u8, digit, tidy: is_on(TIDY) }),
        None => hint(),
    }
    app().view.board.canvas.focus();
}

fn pause(on: bool) {
    let a = app();
    if a.game.solved() || a.waits_for_puzzle || a.paused == on {
        return;
    }
    a.paused = on;
    if on {
        a.clock.stop();
        hide_hint();
        a.panel.show(&a.view.board, t("Paused"), t("The board is covered until you go on."), t("Resume"));
    } else {
        a.panel.hide();
        a.view.board.canvas.focus();
        resume();
    }
    refresh();
}

fn panel_action() {
    let a = app();
    if a.paused {
        pause(false);
    } else {
        new_game(a.level);
    }
}

/// The clock runs while the window is in front and the game is not paused.
fn resume() {
    let a = app();
    if !a.paused && !a.waits_for_puzzle && !a.game.solved() {
        a.clock.start();
    }
}

fn save() {
    let a = app();
    a.changed = false;
    let game = if a.waits_for_puzzle || a.game.solved() { String::new() } else { a.game.save() };
    a.store.set("game", game);
    a.store.set("seconds", a.clock.seconds());
    a.store.set("hinted", a.hinted);
    a.store.save();
}

fn refresh() {
    let a = app();
    let plays = !a.paused && !a.waits_for_puzzle && !a.game.solved();
    let (undo, redo) = (plays && a.game.can_undo(), plays && a.game.can_redo());
    a.undo.set_enabled(undo);
    a.redo.set_enabled(redo);
    a.pause.set_enabled(plays || a.paused);
    a.hint_key.set_enabled(plays);
    a.menu.enable(UNDO, undo);
    a.menu.enable(REDO, redo);
    a.menu.enable(HINT, plays);
    a.menu.enable(ALL_NOTES, plays);
    a.menu.enable(RESTART, plays && a.game.act_count() > 0);
    a.menu.enable(PAUSE, plays || a.paused);
    // The menu shows whether digits go into the notes.
    a.menu.check(NOTES, a.notes);
    a.menu.enable(CLEAR, plays && !a.game.is_given(a.view.chosen));
    let colors = ui::theme::colors();
    for (n, key) in a.keys.iter().enumerate() {
        // A digit that is on the board nine times is done.
        key.set_enabled(plays && a.game.count(n as u8 + 1) < 9);
    }
    a.notes_key.set_enabled(plays);
    a.clear_key.set_enabled(plays && !a.game.is_given(a.view.chosen));
    a.notes_key.set_color(if a.notes { colors.accent } else { colors.control_bg });
    a.notes_key.set_text_color(if a.notes { 0xffff_ffff } else { colors.text });
    a.level_text.set_text(if a.waits_for_puzzle { t("Making a new puzzle...") } else { t(LEVEL_NAMES[a.level]) });
    let open = a.game.position().grid.iter().filter(|d| **d == 0).count();
    a.left_text.set_text(&format!("{}: {open}", t("Free cells")));
    show_time();
    animate();
}

fn show_time() {
    let a = app();
    a.time.set_text(&format!("{}: {}", t("Playing time"), clock::shown(a.clock.seconds())));
}

fn tick() {
    let a = app();
    static mut TURN: u32 = 0;
    let turn = unsafe {
        TURN = TURN.wrapping_add(1);
        TURN
    };
    if a.view.fit() {
        a.panel.fit(&a.view.board);
        arrange();
        animate();
    }
    if a.waits_for_puzzle {
        try_puzzle();
    }
    if turn % 5 == 0 && a.clock.runs() {
        show_time();
    }
    if turn % 50 == 0 && a.changed {
        save();
    }
}

fn animate() {
    let a = app();
    if a.frames == 0 {
        a.frames = ui::set_timer_raw(16, frame, 0);
    }
}

extern "C" fn frame(_: u32, _: u32, _: u64) {
    let a = app();
    let look = Look { mistakes: is_on(MISTAKES), same: is_on(SAME), paused: a.paused || a.waits_for_puzzle };
    if a.view.draw(&a.game, &look) {
        return;
    }
    ui::kill_timer(a.frames);
    a.frames = 0;
    if a.game.solved() && !a.waits_for_puzzle {
        let text = format!("{}\n{}: {}", t(LEVEL_NAMES[a.level]), t("Playing time"), clock::shown(a.clock.seconds()));
        a.panel.show(&a.view.board, t("Solved!"), &text, t("New Game"));
    }
}

fn key(key: &ui::KeyEvent) {
    let a = app();
    let letter = char::from_u32(key.char_code).unwrap_or(' ').to_ascii_lowercase();
    if key.ctrl() {
        match letter {
            'n' => run(NEW),
            'z' => run(if key.shift() { REDO } else { UNDO }),
            'y' => run(REDO),
            'q' => run(QUIT),
            _ => {}
        }
        return;
    }
    if letter == 'p' {
        return run(PAUSE);
    }
    if a.paused || a.game.solved() {
        return;
    }
    let (row, column) = (a.view.chosen / 9, a.view.chosen % 9);
    match key.keycode {
        ui::KEY_UP => choose((row + 8) % 9 * 9 + column),
        ui::KEY_DOWN => choose((row + 1) % 9 * 9 + column),
        ui::KEY_LEFT => choose(row * 9 + (column + 8) % 9),
        ui::KEY_RIGHT => choose(row * 9 + (column + 1) % 9),
        ui::KEY_DELETE | ui::KEY_BACKSPACE => run(CLEAR),
        ui::KEY_ESCAPE => {
            hide_hint();
            animate();
        }
        ui::KEY_ENTER if a.view.hint.is_some() => follow_hint(),
        _ => match letter {
            '1'..='9' => enter(letter as u8 - b'0', a.notes),
            '0' => run(CLEAR),
            'n' => run(NOTES),
            'h' => run(HINT),
            _ => {}
        },
    }
}
