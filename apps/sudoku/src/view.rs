//! Draws the board: digits, notes, the chosen cell and what a hint points at.

use anyos_std::{format, Vec};
use libanyui_client as ui;
use libgamekit::board::{self, mix, Board, BOLD, REGULAR};
use libgamekit::Surface;

use crate::game::{digits, Game};
use crate::logic::{sees, unit, CELLS};

const GROW_MS: u32 = 160;

/// Cells that a hint talks about.
#[derive(Default, Clone)]
pub struct Shown {
    pub unit: Option<usize>,
    pub because: Vec<usize>,
    pub cell: Option<usize>,
    pub remove: Vec<(usize, u16)>,
}

pub struct Look {
    pub mistakes: bool,
    pub same: bool,
    pub paused: bool,
}

pub struct View {
    pub board: Board,
    pub chosen: usize,
    pub hint: Option<Shown>,
    left: i32,
    top: i32,
    cell: i32,
    /// A digit that has just been set, and when.
    fresh: Option<(usize, u32)>,
    party: Option<u32>,
}

fn now() -> u32 {
    anyos_std::sys::uptime_ms()
}

impl View {
    pub fn new(board: Board) -> Self {
        Self { board, chosen: 40, hint: None, left: 0, top: 0, cell: 10, fresh: None, party: None }
    }

    pub fn fit(&mut self) -> bool {
        if !self.board.fit() {
            return false;
        }
        let room = self.board.width.min(self.board.height);
        let side = room - 2 * self.board.px(18).min(room / 24);
        self.cell = (side / 9).max(8);
        self.left = (self.board.width - 9 * self.cell) / 2;
        self.top = (self.board.height - 9 * self.cell) / 2;
        true
    }

    pub fn hit(&self, (x, y): (i32, i32)) -> Option<usize> {
        let (column, row) = ((x - self.left).div_euclid(self.cell), (y - self.top).div_euclid(self.cell));
        ((0..9).contains(&column) && (0..9).contains(&row)).then_some((row * 9 + column) as usize)
    }

    pub fn grow(&mut self, cell: usize) {
        self.fresh = ui::theme::animations_enabled().then(|| (cell, now()));
    }

    pub fn celebrate(&mut self) {
        self.party = ui::theme::animations_enabled().then(now);
    }

    pub fn celebrates(&self) -> bool {
        self.party.is_some()
    }

    /// Draw everything. Returns whether something still moves.
    pub fn draw(&mut self, game: &Game, look: &Look) -> bool {
        let time = now();
        self.fresh = self.fresh.filter(|(_, start)| time.wrapping_sub(*start) < GROW_MS);
        self.party = self.party.filter(|start| time.wrapping_sub(*start) < 1500);
        let area = self.board.whole();
        let Self { board, chosen, hint, left, top, cell, fresh, party } = self;
        let (left, top, size, chosen) = (*left, *top, *cell, *chosen);
        let colors = ui::theme::colors();
        let paper = if ui::theme::is_light() { 0xffff_ffff } else { colors.card_bg };
        let (thin, thick) = (board.px(1).max(1), board.px(2).max(2));
        let radius = board.px(8);
        let digit = game.position().grid[chosen];
        let empty = Shown::default();
        let hint = hint.as_ref().unwrap_or(&empty);
        let hinting = hint.cell.is_some() || !hint.because.is_empty();
        let fine = mix(paper, colors.text, 44);
        let strong = mix(paper, colors.text, 150);
        board.paint(area, |s| {
            s.fill_rect(0, 0, s.width, s.height, colors.window_bg);
            let whole = 9 * size;
            s.fill_round(left - thick, top - thick, whole + 2 * thick, whole + 2 * thick, radius, strong);
            s.fill_round(left, top, whole, whole, radius - thick, paper);
            for n in 0..CELLS {
                let (x, y) = (left + (n % 9) as i32 * size, top + (n / 9) as i32 * size);
                let mut part = 0;
                if !look.paused {
                    if hinting {
                        if hint.unit.is_some_and(|u| unit(u).contains(&n)) {
                            part = 26;
                        }
                        if hint.because.contains(&n) {
                            part = 80;
                        }
                        if hint.cell == Some(n) {
                            part = 120;
                        }
                    } else if n == chosen {
                        part = 96;
                    } else if look.same && digit != 0 && game.position().grid[n] == digit {
                        part = 70;
                    } else if sees(n, chosen) {
                        part = 20;
                    }
                }
                if let Some(start) = party {
                    // A wave from the corner over the board.
                    let passed = time.wrapping_sub(*start) as i32 - (n % 9 + n / 9) as i32 * 60;
                    part = if (0..500).contains(&passed) { 120 - (passed - 250).abs() * 120 / 250 } else { 0 }.max(0) as u32;
                }
                if part > 0 {
                    corner_rect(s, [x, y, size, size], n, radius - thick, mix(paper, colors.accent, part));
                }
            }
            for n in 1..9 {
                let (line, color) = if n % 3 == 0 { (thick, strong) } else { (thin, fine) };
                s.fill_rect(left + n * size - line / 2, top, line, whole, color);
            }
            for n in 1..9 {
                let (line, color) = if n % 3 == 0 { (thick, strong) } else { (thin, fine) };
                s.fill_rect(left, top + n * size - line / 2, whole, line, color);
            }
            if look.paused {
                return;
            }
            let frame = if hinting { hint.cell } else { Some(chosen) };
            if let Some(n) = frame {
                let (x, y) = (left + (n % 9) as i32 * size, top + (n / 9) as i32 * size);
                for [x, y, w, h] in [[x, y, size, thick], [x, y + size - thick, size, thick], [x, y, thick, size], [x + size - thick, y, thick, size]] {
                    s.fill_rect(x, y, w, h, colors.accent);
                }
            }
            for n in 0..CELLS {
                let area = [left + (n % 9) as i32 * size, top + (n / 9) as i32 * size, size, size];
                let value = game.position().grid[n];
                if value != 0 {
                    let given = game.is_given(n);
                    let wrong = look.mistakes && value != game.solution[n];
                    let color = if given { colors.text } else { mix(colors.accent, colors.text, 120) };
                    let mut high = size * 58 / 100;
                    if let Some((_, start)) = fresh.filter(|(cell, _)| *cell == n) {
                        high = high * (60 + 40 * time.wrapping_sub(start).min(GROW_MS) as i32 / GROW_MS as i32) / 100;
                    }
                    board::text_centered(s, area, color, if given { BOLD } else { REGULAR }, high, &format!("{value}"));
                    if wrong {
                        // Struck through, so that the colour alone does not say it.
                        let (x, y, w) = (area[0] as f32, area[1] as f32, size as f32);
                        let half = w * 0.028;
                        s.fill_polygon(&[
                            [x + w * 0.2 - half, y + w * 0.78 - half], [x + w * 0.8 - half, y + w * 0.22 - half],
                            [x + w * 0.8 + half, y + w * 0.22 + half], [x + w * 0.2 + half, y + w * 0.78 + half],
                        ], colors.destructive);
                    }
                    continue;
                }
                let gone = hint.remove.iter().find(|(cell, _)| *cell == n).map_or(0, |(_, marks)| *marks);
                let notes = game.position().notes[n];
                for d in digits(notes | gone) {
                    let third = size / 3;
                    let inset = (size - 3 * third) / 2;
                    let at = [area[0] + inset + (d as i32 - 1) % 3 * third, area[1] + inset + (d as i32 - 1) / 3 * third, third, third];
                    let out = gone >> d & 1 == 1;
                    let color = if look.same && digit == d && !hinting { colors.accent } else { colors.text_secondary };
                    board::text_centered(s, at, color, if color == colors.accent { BOLD } else { REGULAR }, size * 25 / 100, &format!("{d}"));
                    if out {
                        s.fill_rect(at[0] + third / 5, at[1] + third / 2, third * 3 / 5, thick, colors.destructive);
                    }
                }
            }
        });
        self.fresh.is_some() || self.party.is_some()
    }
}

/// A cell in the corner of the board follows its round corner.
fn corner_rect(s: &mut Surface, [x, y, w, h]: [i32; 4], cell: usize, radius: i32, color: u32) {
    let (right, low) = match cell {
        0 => (false, false),
        8 => (true, false),
        72 => (false, true),
        80 => (true, true),
        _ => return s.fill_rect(x, y, w, h, color),
    };
    let clip = s.clip;
    s.clip = [clip[0].max(x), clip[1].max(y), clip[2].min(x + w), clip[3].min(y + h)];
    let (x, y) = (if right { x - w } else { x }, if low { y - h } else { y });
    s.fill_round(x, y, 2 * w, 2 * h, radius, color);
    s.clip = clip;
}
