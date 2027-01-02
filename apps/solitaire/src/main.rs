//! Solitaire: Klondike with one or three cards. This file connects the window
//! with the rules (`game`), the search for a way to win (`solver`, `deals`)
//! and the picture (`view`, `cards`).

#![no_std]
#![no_main]

mod cards;
mod deals;
mod game;
mod solver;
mod view;

use anyos_std::{format, i18n, i18n::t, vec, String, Vec};
use game::{Card, Game, Move, Pile, DRAW, TURN_OVER};
use libanyui_client as ui;
use libgamekit::{board::Board, clock, clock::Clock, commands, commands::Commands, panel::Panel, statistics, statistics::Record, store::Store};
use ui::Widget;
use view::View;

anyos_std::entry!(main);

const NEW: u32 = 1;
const RESTART: u32 = 2;
const STATISTICS: u32 = 3;
const QUIT: u32 = 4;
const UNDO: u32 = 10;
const REDO: u32 = 11;
const HINT: u32 = 12;
const FINISH: u32 = 13;
const DRAW_ONE: u32 = 20;
const DRAW_THREE: u32 = 21;
const SOLVABLE: u32 = 22;

struct App {
    win: ui::Window,
    menu: Commands,
    view: View,
    panel: Panel,
    game: Game,
    store: Store,
    clock: Clock,
    undo: ui::IconButton,
    redo: ui::IconButton,
    hint_key: ui::IconButton,
    finish: ui::Button,
    time: ui::Label,
    moves: ui::Label,
    points: ui::Label,
    /// The statistics know about this game.
    counted: bool,
    changed: bool,
    waits_for_deal: bool,
    /// The way to the end, once all cards are open.
    plan: Vec<Move>,
    finishing: bool,
    last_click: (u32, Option<Card>),
    frames: u32,
}

anyos_std::global_app_state!(App);

fn main() {
    if !ui::init() {
        return;
    }
    i18n::init();
    let store = Store::open("solitaire");
    let win = ui::Window::new(t("Solitaire"), -1, -1, 900, 680);
    win.set_min_size(480, 280);

    let bar = ui::bars::toolbar(&win);
    let new = bar.add_tool("plus", t("New Game"));
    let undo = bar.add_tool("arrow-back-up", t("Undo"));
    let redo = bar.add_tool("arrow-forward-up", t("Redo"));
    let hint = bar.add_tool("bulb", t("Show a Hint"));
    let finish = ui::Button::new(t("Finish"));
    finish.set_size((ui::measure_text(t("Finish"), 0, 14).0 + 36).max(90), ui::bars::FIELD_H);
    ui::form::primary(&finish);
    bar.add(&finish);

    let status = ui::bars::status_bar(&win);
    let time = ui::bars::status_text(&status, ui::DOCK_LEFT, 150, ui::TEXT_ALIGN_LEFT);
    let points = ui::bars::status_text(&status, ui::DOCK_RIGHT, 150, ui::TEXT_ALIGN_RIGHT);
    let moves = ui::bars::status_text(&status, ui::DOCK_FILL, 200, ui::TEXT_ALIGN_CENTER);

    let board = Board::new(&win);
    let panel = Panel::new(&win, new_game);

    let saved = Game::load(store.text("game")).filter(|g| !g.table().won());
    let restored = saved.is_some();
    let menu = Commands::new(ui::MenuBar::set(win.id(), menu().build()));
    unsafe {
        APP = Some(App {
            win,
            menu,
            view: View::new(board),
            panel,
            game: saved.unwrap_or_else(|| Game::new(game::shuffled(0), 1)),
            clock: Clock::at(if restored { store.number("seconds") } else { 0 }),
            store,
            undo,
            redo,
            hint_key: hint,
            finish,
            time,
            moves,
            points,
            counted: !restored,
            changed: false,
            waits_for_deal: !restored,
            plan: Vec::new(),
            finishing: false,
            last_click: (0, None),
            frames: 0,
        });
    }
    let a = app();
    a.menu.on_item(run);
    new.on_click(|_| run(NEW));
    a.undo.on_click(|_| run(UNDO));
    a.redo.on_click(|_| run(REDO));
    a.hint_key.on_click(|_| run(HINT));
    a.finish.on_click(|_| run(FINISH));
    let canvas = &a.view.board.canvas;
    canvas.on_mouse_down(|_, _, button| press(button));
    canvas.on_mouse_up(|_, _, _| let_go());
    canvas.on_mouse_move(|_, _| {
        let a = app();
        if a.view.drag.is_some() {
            let at = a.view.board.pointer();
            a.view.drag_to(at);
            animate();
        }
    });
    a.win.on_key_down(key);
    a.win.on_blur(|_| app().clock.stop());
    a.win.on_focus(|_| resume());
    a.win.on_theme_changed(|_| {
        app().panel.recolor();
        app().view.refresh();
        animate();
    });
    a.win.on_close(|_| {
        save();
        ui::quit();
    });
    options_changed();
    refresh();
    resume();
    canvas.focus();
    ui::set_timer(100, tick);
    ui::run();
    app().store.finish();
    ui::shutdown();
}

fn menu() -> ui::MenuBarBuilder {
    let checked = ui::MENU_FLAG_CHECKED;
    ui::MenuBarBuilder::new()
        .menu(t("Game"))
        .item_with_icon(NEW, &commands::with_ctrl(t("New Game"), "N"), 0, "plus")
        .item(RESTART, t("Start This Game Again"), 0)
        .separator()
        .item(DRAW_ONE, t("Draw One Card"), checked)
        .item(DRAW_THREE, t("Draw Three Cards"), 0)
        .item(SOLVABLE, t("Only Games That Can Be Won"), checked)
        .separator()
        .item(STATISTICS, t("Statistics..."), 0)
        .separator()
        .item(QUIT, &commands::with_ctrl(t("Quit"), "Q"), 0)
        .end_menu()
        .menu(t("Edit"))
        .item_with_icon(UNDO, &commands::with_ctrl(t("Undo"), "Z"), 0, "arrow-back-up")
        .item_with_icon(REDO, &commands::with_ctrl(t("Redo"), "Y"), 0, "arrow-forward-up")
        .separator()
        .item_with_icon(HINT, &format!("{}\tH", t("Show a Hint")), 0, "bulb")
        .item(FINISH, t("Finish"), 0)
        .end_menu()
}

fn run(command: u32) {
    let a = app();
    match command {
        NEW => ask_for_new(),
        RESTART if a.waits_for_deal || a.game.table().won() => {}
        RESTART => {
            // The same as taking back every move: no loss, and the time goes on.
            let clock = core::mem::take(&mut a.clock);
            a.game.restart();
            deal_out();
            a.clock = clock;
        }
        STATISTICS => show_statistics(),
        QUIT => {
            save();
            ui::quit();
        }
        UNDO | REDO if a.waits_for_deal || a.game.table().won() => {}
        UNDO | REDO => {
            a.finishing = false;
            let done = if command == UNDO { a.game.undo() } else { a.game.redo() };
            if done {
                a.changed = true;
                a.view.drag = None;
                a.view.follow(a.game.table(), 0);
                refresh();
            }
        }
        HINT => hint(),
        FINISH => {
            a.finishing = !a.plan.is_empty();
            animate();
        }
        DRAW_ONE | DRAW_THREE => {
            a.store.set("draw_three", command == DRAW_THREE);
            options_changed();
            if !a.game.begun() || a.game.table().won() {
                new_game();
            } else {
                let count = a.game.table().draw_count;
                if (count == 3) != (command == DRAW_THREE) {
                    ui::MessageBox::offer(t("Start a new game?"), t("The number of cards to draw changes with the next game."), t("New Game"), new_game);
                }
            }
        }
        SOLVABLE => {
            let on = !a.store.flag("solvable", true);
            a.store.set("solvable", on);
            options_changed();
        }
        _ => {}
    }
}

fn options() -> (u8, bool) {
    let store = &app().store;
    (if store.flag("draw_three", false) { 3 } else { 1 }, store.flag("solvable", true))
}

fn options_changed() {
    let (draw_count, solvable) = options();
    let menu = &mut app().menu;
    menu.check(DRAW_ONE, draw_count == 1);
    menu.check(DRAW_THREE, draw_count == 3);
    menu.check(SOLVABLE, solvable);
    deals::prepare(draw_count, solvable);
    app().changed = true;
}

fn ask_for_new() {
    let a = app();
    if !a.game.begun() || a.game.table().won() {
        return new_game();
    }
    ui::MessageBox::offer(t("Start a new game?"), t("The game you are playing counts as lost."), t("New Game"), new_game);
}

fn new_game() {
    count_loss();
    app().waits_for_deal = true;
    app().panel.hide();
    app().view.board.canvas.focus();
    try_deal();
}

fn try_deal() {
    let (draw_count, solvable) = options();
    let Some(order) = deals::take(draw_count, solvable) else { return };
    let a = app();
    a.waits_for_deal = false;
    a.game = Game::new(order, draw_count);
    deal_out();
    // The one after this is ready by then.
    deals::prepare(draw_count, solvable);
}

fn deal_out() {
    let a = app();
    a.clock = Clock::default();
    a.counted = false;
    a.changed = true;
    a.finishing = false;
    a.panel.hide();
    a.view.gather();
    a.view.follow(a.game.table(), 22);
    refresh();
}

fn records() -> [Record; 2] {
    ["one", "three"].map(|key| Record::read(&app().store.data["records"][key]))
}

fn keep_records(records: [Record; 2]) {
    let mut value = anyos_std::json::Value::new_object();
    value.set("one", records[0].write());
    value.set("three", records[1].write());
    app().store.data.set("records", value);
    app().changed = true;
}

fn count_loss() {
    let a = app();
    if !a.counted && a.game.begun() && !a.game.table().won() {
        a.counted = true;
        let mut records = records();
        records[(a.game.table().draw_count == 3) as usize].lose();
        keep_records(records);
    }
}

fn show_statistics() {
    let [one, three] = records();
    let shown = [(String::from(t("Draw One Card")), one), (String::from(t("Draw Three Cards")), three)];
    statistics::show(&app().win, &shown, (options().0 == 3) as usize, true, || keep_records([Record::default(); 2]));
}

fn play(m: Move) -> bool {
    let a = app();
    if !a.game.play(m) {
        return false;
    }
    a.changed = true;
    if a.win_is_new() {
        a.won();
    }
    resume();
    a.view.follow(a.game.table(), 0);
    refresh();
    true
}

impl App {
    fn win_is_new(&self) -> bool {
        self.game.table().won() && !self.counted
    }

    fn won(&mut self) {
        self.clock.stop();
        self.counted = true;
        self.finishing = false;
        let mut records = records();
        records[(self.game.table().draw_count == 3) as usize].win(self.clock.seconds(), self.game.points() as u64, true);
        keep_records(records);
    }
}

fn show_won() {
    let a = app();
    let text = format!(
        "{}: {}\n{}: {}\n{}: {}",
        t("Playing time"), clock::shown(a.clock.seconds()), t("Moves"), a.game.move_count(), t("Points"), a.game.points(),
    );
    a.panel.show(&a.view.board, t("You have won!"), &text, t("New Game"));
}

fn hint() {
    let a = app();
    if a.finishing || a.waits_for_deal || a.game.table().won() {
        return;
    }
    match a.game.table().hint() {
        Some(m) => {
            a.view.show_hint(m);
            animate();
        }
        None => ui::MessageBox::show(ui::MessageBoxType::Info, t("No useful move is left. Take back some moves or start a new game."), None),
    }
}

/// The clock runs from the first move on while the window is in front.
fn resume() {
    let a = app();
    if a.game.move_count() > 0 && !a.game.table().won() {
        a.clock.start();
    }
}

fn save() {
    let a = app();
    a.changed = false;
    let game = if a.waits_for_deal || a.game.table().won() { String::new() } else { a.game.save() };
    a.store.set("game", game);
    a.store.set("seconds", a.clock.seconds());
    a.store.save();
}

/// Texts and buttons for the position on the table.
fn refresh() {
    let a = app();
    let plays = !a.waits_for_deal && !a.game.table().won();
    let (undo, redo) = (plays && a.game.can_undo(), plays && a.game.can_redo());
    a.undo.set_enabled(undo);
    a.redo.set_enabled(redo);
    a.menu.enable(UNDO, undo);
    a.menu.enable(REDO, redo);
    a.hint_key.set_enabled(plays && !a.finishing);
    a.menu.enable(HINT, plays && !a.finishing);
    a.menu.enable(RESTART, undo);
    if !a.finishing {
        let open = a.game.table().open() && !a.game.table().won() && a.game.move_count() > 0;
        a.plan = if open { solver::solve(a.game.table(), solver::EFFORT, || false).unwrap_or_default() } else { Vec::new() };
    }
    a.finish.set_visible(!a.plan.is_empty());
    a.menu.enable(FINISH, !a.plan.is_empty());
    a.moves.set_text(&format!("{}: {}", t("Moves"), a.game.move_count()));
    a.points.set_text(&format!("{}: {}", t("Points"), a.game.points()));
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
    if a.view.fit(a.game.table()) {
        a.panel.fit(&a.view.board);
        animate();
    }
    if a.waits_for_deal && a.view.board.width > 0 {
        try_deal();
    }
    if turn % 5 == 0 && a.clock.runs() {
        show_time();
    }
    if turn % 50 == 0 && a.changed {
        save();
    }
}

/// Draw now, and again at every frame as long as something moves.
fn animate() {
    let a = app();
    if a.frames == 0 {
        a.frames = ui::set_timer_raw(16, frame, 0);
    }
}

extern "C" fn frame(_: u32, _: u32, _: u64) {
    let a = app();
    let celebrated = a.view.celebrates();
    let more = a.view.draw(a.game.table());
    if a.finishing && !a.view.moving() {
        // One card after the other.
        if a.plan.is_empty() {
            a.finishing = false;
        } else {
            let m = a.plan.remove(0);
            play(m);
        }
        return;
    }
    if more {
        return;
    }
    ui::kill_timer(a.frames);
    a.frames = 0;
    if a.game.table().won() && !a.waits_for_deal {
        if celebrated || !ui::theme::animations_enabled() {
            show_won();
        } else if a.counted && !a.view.celebrates() {
            a.view.celebrate();
            animate();
        }
    }
}

fn press(button: u32) {
    let a = app();
    if button != 1 || a.finishing || a.waits_for_deal || a.game.table().won() {
        return;
    }
    a.view.cursor = None;
    let pointer = a.view.board.pointer();
    let Some((pile, count)) = a.view.hit(a.game.table(), pointer) else { return refresh_view() };
    if pile == Pile::Stock {
        a.last_click = (0, None);
        play(if a.game.table().stock().is_empty() { TURN_OVER } else { DRAW });
        return;
    }
    let cards = held(pile, count);
    let time = anyos_std::sys::uptime_ms();
    let twice = cards.last().copied().filter(|_| cards.len() == 1);
    if twice.is_some() && a.last_click.1 == twice && time.wrapping_sub(a.last_click.0) <= ui::theme::double_click_ms() {
        a.last_click = (0, None);
        if let Some(m) = a.game.table().put_away(pile) {
            play(m);
            return;
        }
    }
    a.last_click = (time, twice);
    a.view.grab(pile, &cards, pointer);
    refresh_view();
}

/// The cards that can be taken from there, the lowest first.
fn held(pile: Pile, count: usize) -> Vec<Card> {
    let table = app().game.table();
    match pile {
        Pile::Foundation(s) => table.home[s as usize].checked_sub(1).map_or(Vec::new(), |rank| vec![s * 13 + rank]),
        _ => table.taken(pile, count).map_or(Vec::new(), <[Card]>::to_vec),
    }
}

fn let_go() {
    let a = app();
    let Some(drag) = &a.view.drag else { return };
    let target = if drag.moved { a.view.target(a.game.table()) } else { None };
    match target {
        Some(m) => {
            // From the hand to its place, not from the old pile.
            a.game.play(m);
            a.view.release(a.game.table());
            after_drop();
        }
        None => {
            a.view.release(a.game.table());
            animate();
        }
    }
}

fn after_drop() {
    let a = app();
    a.changed = true;
    a.last_click = (0, None);
    if a.win_is_new() {
        a.won();
    }
    resume();
    refresh();
}

fn refresh_view() {
    app().view.refresh();
    animate();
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
    if a.finishing || a.waits_for_deal || a.game.table().won() {
        return;
    }
    if letter != 'h' {
        a.view.end_hint();
    }
    let cursor = a.view.cursor;
    match key.keycode {
        ui::KEY_LEFT | ui::KEY_RIGHT => move_cursor(if key.keycode == ui::KEY_LEFT { -1 } else { 1 }),
        ui::KEY_UP | ui::KEY_DOWN => change_row(key.keycode == ui::KEY_UP),
        ui::KEY_ENTER => match cursor {
            Some(cursor) => choose(cursor),
            None => move_cursor(0),
        },
        ui::KEY_ESCAPE => {
            a.view.cursor = None;
            a.view.release(a.game.table());
            animate();
        }
        ui::KEY_BACKSPACE => run(UNDO),
        ui::KEY_SPACE => draw_card(),
        _ => match letter {
            ' ' if key.char_code == 0x20 => draw_card(),
            'h' => run(HINT),
            'f' => {
                if let Some(m) = cursor.and_then(|(pile, _)| a.game.table().put_away(pile)) {
                    play(m);
                }
            }
            _ => {}
        },
    }
}

fn draw_card() {
    let a = app();
    if a.view.drag.is_none() {
        play(if a.game.table().stock().is_empty() { TURN_OVER } else { DRAW });
    }
}

const UPPER: [Pile; 6] = [Pile::Stock, Pile::Waste, Pile::Foundation(0), Pile::Foundation(1), Pile::Foundation(2), Pile::Foundation(3)];

fn set_cursor(pile: Pile, count: usize) {
    let a = app();
    a.view.cursor = Some((pile, count));
    refresh_view();
}

fn move_cursor(by: i32) {
    let next = match app().view.cursor {
        None => Pile::Column(0),
        Some((Pile::Column(n), _)) => Pile::Column((n as i32 + by).rem_euclid(7) as u8),
        Some((pile, _)) => {
            let at = UPPER.iter().position(|p| *p == pile).unwrap_or(0) as i32;
            UPPER[(at + by).rem_euclid(6) as usize]
        }
    };
    set_cursor(next, 1);
}

/// Up takes more cards of a column, then goes to the upper row.
fn change_row(up: bool) {
    let a = app();
    let held_already = a.view.drag.is_some();
    match a.view.cursor {
        None => move_cursor(0),
        Some((Pile::Column(n), count)) => {
            let open = a.game.table().column(n as usize).len() - a.game.table().hidden(n as usize);
            if up && count < open && !held_already {
                set_cursor(Pile::Column(n), count + 1);
            } else if up {
                set_cursor(UPPER[[0, 1, 1, 2, 3, 4, 5][n as usize]], 1);
            } else if count > 1 {
                set_cursor(Pile::Column(n), count - 1);
            }
        }
        Some((pile, _)) if !up => {
            let at = UPPER.iter().position(|p| *p == pile).unwrap_or(0);
            set_cursor(Pile::Column([0, 1, 3, 4, 5, 6][at]), 1);
        }
        _ => {}
    }
}

/// Enter takes cards and lays them down on the next pile.
fn choose((pile, count): (Pile, usize)) {
    let a = app();
    if let Some(drag) = a.view.drag.take() {
        let m = Move::new(drag.from, pile, drag.cards.len() as u8);
        if !play(m) {
            a.view.follow(a.game.table(), 0);
            animate();
        }
        if let Pile::Column(_) = pile {
            set_cursor(pile, 1);
        }
        return;
    }
    if pile == Pile::Stock {
        return draw_card();
    }
    let cards = held(pile, count);
    if !cards.is_empty() {
        // Raised a little, so that it is clear what will move.
        let lift = a.view.board.px(8);
        a.view.grab(pile, &cards, (0, 0));
        a.view.lift(lift);
        refresh_view();
    }
}
