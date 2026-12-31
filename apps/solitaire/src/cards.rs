//! Draws the playing cards. All shapes are our own and made of curves, so that
//! a card is sharp in every size. Each card is painted once per size and then
//! only copied.

use anyos_std::{vec, Vec};
use libgamekit::board::{self, BOLD};
use libgamekit::Surface;

use crate::game::{is_red, rank, suit, Card, CARDS};

const RANKS: [&str; 13] = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"];
const PAPER: u32 = 0xfffd_fdfb;
const EDGE: u32 = 0xffc9_ccd0;
const RED: u32 = 0xffc9_323c;
const BLACK: u32 = 0xff25_2b33;
const GOLD: u32 = 0xffdd_a63e;
const GOLD_DARK: u32 = 0xffb6_7f22;
const BACK: u32 = 0xff2f_5f9e;
const BACK_LIGHT: u32 = 0xff5b_8ac6;

type Point = [f32; 2];

/// Follows cubic curves. Every curve is two handles and an end.
fn outline(start: Point, curves: &[[Point; 3]]) -> Vec<Point> {
    const PARTS: usize = 10;
    let mut points = vec![start];
    let mut from = start;
    for [a, b, to] in curves {
        for n in 1..=PARTS {
            let t = n as f32 / PARTS as f32;
            let u = 1.0 - t;
            let at = |i: usize| u * u * u * from[i] + 3.0 * u * u * t * a[i] + 3.0 * u * t * t * b[i] + t * t * t * to[i];
            points.push([at(0), at(1)]);
        }
        from = *to;
    }
    points
}

/// Four curves that are a circle as far as anybody can see.
fn circle(x: f32, y: f32, r: f32) -> Vec<Point> {
    let k = r * 0.5523;
    outline([x, y - r], &[
        [[x + k, y - r], [x + r, y - k], [x + r, y]],
        [[x + r, y + k], [x + k, y + r], [x, y + r]],
        [[x - k, y + r], [x - r, y + k], [x - r, y]],
        [[x - r, y - k], [x - k, y - r], [x, y - r]],
    ])
}

/// The shapes of a suit around the origin, one unit high.
fn suit_shapes(suit: usize) -> Vec<Vec<Point>> {
    let stem = outline([-0.03, 0.05], &[
        [[-0.03, 0.3], [-0.06, 0.42], [-0.19, 0.5]],
        [[-0.06, 0.5], [0.06, 0.5], [0.19, 0.5]],
        [[0.06, 0.42], [0.03, 0.3], [0.03, 0.05]],
    ]);
    match suit {
        0 => vec![circle(0.0, -0.25, 0.235), circle(-0.255, 0.1, 0.235), circle(0.255, 0.1, 0.235), circle(0.0, 0.02, 0.13), stem],
        1 => vec![outline([0.0, -0.5], &[
            [[0.09, -0.3], [0.24, -0.1], [0.38, 0.0]],
            [[0.24, 0.1], [0.09, 0.3], [0.0, 0.5]],
            [[-0.09, 0.3], [-0.24, 0.1], [-0.38, 0.0]],
            [[-0.24, -0.1], [-0.09, -0.3], [0.0, -0.5]],
        ])],
        2 => vec![outline([0.0, 0.48], &[
            [[-0.12, 0.26], [-0.48, 0.08], [-0.48, -0.2]],
            [[-0.48, -0.37], [-0.36, -0.46], [-0.24, -0.46]],
            [[-0.12, -0.46], [-0.03, -0.38], [0.0, -0.26]],
            [[0.03, -0.38], [0.12, -0.46], [0.24, -0.46]],
            [[0.36, -0.46], [0.48, -0.37], [0.48, -0.2]],
            [[0.48, 0.08], [0.12, 0.26], [0.0, 0.48]],
        ])],
        _ => vec![
            outline([0.0, -0.5], &[
                [[0.12, -0.28], [0.46, -0.1], [0.46, 0.13]],
                [[0.46, 0.28], [0.35, 0.36], [0.24, 0.36]],
                [[0.12, 0.36], [0.03, 0.28], [0.0, 0.17]],
                [[-0.03, 0.28], [-0.12, 0.36], [-0.24, 0.36]],
                [[-0.35, 0.36], [-0.46, 0.28], [-0.46, 0.13]],
                [[-0.46, -0.1], [-0.12, -0.28], [0.0, -0.5]],
            ]),
            stem,
        ],
    }
}

fn fill(surface: &mut Surface, shape: &[Point], x: f32, y: f32, size: f32, color: u32) {
    let points: Vec<Point> = shape.iter().map(|p| [x + p[0] * size, y + p[1] * size]).collect();
    surface.fill_polygon(&points, color);
}

pub fn draw_suit(surface: &mut Surface, suit: usize, x: f32, y: f32, size: f32, color: u32) {
    for shape in suit_shapes(suit) {
        fill(surface, &shape, x, y, size, color);
    }
}

/// Places in the upper half and the middle. The lower half is the upper one turned.
fn pips(rank: u8) -> &'static [Point] {
    const L: f32 = 0.34;
    const M: f32 = 0.5;
    const R: f32 = 0.66;
    match rank {
        1 => &[[M, 0.2]],
        2 => &[[M, 0.2], [M, 0.5]],
        3 => &[[L, 0.2], [R, 0.2]],
        4 => &[[L, 0.2], [R, 0.2], [M, 0.5]],
        5 | 6 => &[[L, 0.2], [R, 0.2], [L, 0.5], [R, 0.5]],
        7 => &[[L, 0.2], [R, 0.2], [L, 0.5], [R, 0.5], [M, 0.35]],
        8 => &[[L, 0.2], [R, 0.2], [L, 0.4], [R, 0.4], [M, 0.5]],
        9 => &[[L, 0.2], [R, 0.2], [L, 0.4], [R, 0.4], [M, 0.3]],
        _ => &[],
    }
}

/// What a jack, a queen and a king wear.
fn headdress(surface: &mut Surface, rank: u8, x: f32, y: f32, size: f32, color: u32) {
    let mut part = |points: &[Point], color: u32| fill(surface, points, x, y, size, color);
    match rank {
        10 => {
            // A cap with a feather.
            part(&outline([0.1, 0.05], &[
                [[0.2, -0.3], [0.42, -0.5], [0.52, -0.44]],
                [[0.6, -0.36], [0.44, -0.08], [0.2, 0.12]],
            ]), color);
            part(&outline([-0.46, 0.24], &[
                [[-0.5, -0.1], [-0.26, -0.3], [0.0, -0.26]],
                [[0.24, -0.22], [0.36, 0.0], [0.36, 0.24]],
            ]), GOLD);
            part(&[[-0.52, 0.2], [0.44, 0.2], [0.44, 0.36], [-0.52, 0.36]], GOLD_DARK);
        }
        11 => {
            part(&[[-0.42, 0.22], [-0.5, -0.16], [-0.24, 0.0], [0.0, -0.26], [0.24, 0.0], [0.5, -0.16], [0.42, 0.22]], GOLD);
            for (x, y) in [(-0.5, -0.2), (0.0, -0.32), (0.5, -0.2)] {
                part(&circle(x, y, 0.085), color);
            }
            part(&[[-0.42, 0.2], [0.42, 0.2], [0.42, 0.36], [-0.42, 0.36]], GOLD_DARK);
        }
        _ => {
            part(&[[-0.05, -0.52], [0.05, -0.52], [0.05, -0.2], [-0.05, -0.2]], GOLD_DARK);
            part(&[[-0.14, -0.43], [0.14, -0.43], [0.14, -0.34], [-0.14, -0.34]], GOLD_DARK);
            part(&outline([-0.42, 0.22], &[
                [[-0.62, -0.1], [-0.36, -0.34], [0.0, -0.12]],
                [[0.36, -0.34], [0.62, -0.1], [0.42, 0.22]],
            ]), GOLD);
            part(&outline([-0.14, 0.2], &[
                [[-0.18, 0.0], [-0.08, -0.12], [0.0, -0.12]],
                [[0.08, -0.12], [0.18, 0.0], [0.14, 0.2]],
            ]), color);
            part(&[[-0.44, 0.2], [0.44, 0.2], [0.44, 0.36], [-0.44, 0.36]], GOLD_DARK);
        }
    }
}

/// The pictures of all cards in one size.
pub struct Deck {
    pub width: i32,
    pub height: i32,
    pub radius: i32,
    faces: Vec<Vec<u32>>,
    back: Vec<u32>,
}

impl Deck {
    pub fn new(width: i32) -> Self {
        let width = width.max(20);
        let height = width * 7 / 5;
        let mut deck = Self { width, height, radius: (width / 13).max(3), faces: Vec::new(), back: Vec::new() };
        deck.back = deck.paint_back();
        deck.faces = (0..CARDS).map(|_| Vec::new()).collect();
        deck
    }

    /// Painted when it is seen for the first time.
    pub fn face(&mut self, card: Card) -> &[u32] {
        if self.faces[card as usize].is_empty() {
            self.faces[card as usize] = self.paint_face(card);
        }
        &self.faces[card as usize]
    }

    pub fn back(&self) -> &[u32] {
        &self.back
    }

    fn paper(&self, pixels: &mut [u32]) {
        let line = (self.width / 90).max(1);
        let mut s = Surface::new(pixels, self.width);
        s.fill_round(0, 0, self.width, self.height, self.radius, EDGE);
        s.fill_round(line, line, self.width - 2 * line, self.height - 2 * line, self.radius - line, PAPER);
    }

    fn paint_face(&self, card: Card) -> Vec<u32> {
        let (w, h) = (self.width as f32, self.height as f32);
        let (suit, rank) = (suit(card), rank(card));
        let color = if is_red(card) { RED } else { BLACK };
        let mut pixels = vec![0; (self.width * self.height) as usize];
        self.paper(&mut pixels);
        let mut s = Surface::new(&mut pixels, self.width);
        let court = rank >= 10;
        if court {
            let tint = if is_red(card) { 0xfffa_eceb } else { 0xffe9_eef4 };
            s.fill_round((w * 0.235) as i32, (h * 0.09) as i32, self.width - 2 * (w * 0.235) as i32, self.height - 2 * (h * 0.09) as i32, self.radius, tint);
            headdress(&mut s, rank, w * 0.5, h * 0.235, w * 0.36, color);
            draw_suit(&mut s, suit, w * 0.5, h * 0.4, w * 0.2, color);
        }
        // Rank and suit in the corner.
        let size = (w * if rank == 9 { 0.2 } else { 0.235 }) as i32;
        let shown = RANKS[rank as usize];
        let (text_w, text_h) = board::text_size(shown, BOLD, size);
        let middle = w * if rank == 9 { 0.14 } else { 0.125 };
        board::text(&mut s, (middle - text_w as f32 / 2.0) as i32, (h * 0.105) as i32 - text_h / 2, color, BOLD, size, shown);
        draw_suit(&mut s, suit, w * 0.125, h * 0.235, w * 0.15, color);
        for [x, y] in pips(rank).iter().filter(|p| p[1] < 0.5) {
            draw_suit(&mut s, suit, x * w, y * h, w * 0.185, color);
        }
        // The seven has a single one above the middle, everything else is even.
        let half = pixels.len() / 2;
        let single = rank == 7 - 1;
        for at in 0..half {
            let last = pixels.len() - 1 - at;
            pixels[last] = pixels[at];
        }
        let mut s = Surface::new(&mut pixels, self.width);
        for [x, y] in pips(rank).iter().filter(|p| p[1] == 0.5) {
            draw_suit(&mut s, suit, x * w, y * h, w * 0.185, color);
        }
        if single {
            draw_suit(&mut s, suit, w * 0.5, h * 0.35, w * 0.185, color);
        }
        if rank == 0 {
            draw_suit(&mut s, suit, w * 0.5, h * 0.5, w * 0.46, color);
        }
        pixels
    }

    fn paint_back(&self) -> Vec<u32> {
        let mut pixels = vec![0; (self.width * self.height) as usize];
        self.paper(&mut pixels);
        let edge = (self.width / 16).max(2);
        let (w, h) = (self.width - 2 * edge, self.height - 2 * edge);
        let mut s = Surface::new(&mut pixels, self.width);
        s.fill_round(edge, edge, w, h, self.radius - edge / 3, BACK);
        // Rows of small diamonds that end at the edge.
        let (columns, rows) = (5, 7);
        s.clip = [edge, edge, edge + w, edge + h];
        for row in 0..rows * 2 - 1 {
            for column in 0..columns - row % 2 {
                let x = edge as f32 + w as f32 * (column as f32 + 0.5 + (row % 2) as f32 * 0.5) / columns as f32;
                let y = edge as f32 + h as f32 * (row as f32 + 1.0) / (rows * 2) as f32;
                draw_suit(&mut s, 1, x, y, h as f32 / rows as f32 * 0.62, BACK_LIGHT);
            }
        }
        pixels
    }
}
