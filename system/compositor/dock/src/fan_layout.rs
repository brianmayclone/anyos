//! Places for the cards of a group in logical screen pixels. A few cards
//! rise from the Dock in a gentle arc. More of them form a grid.
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self { Rect { x, y, w, h } }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    fn union(self, o: Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect::new(x, y, (self.x + self.w).max(o.x + o.w) - x, (self.y + self.h).max(o.y + o.h) - y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot { pub card: Rect, pub label: Rect }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge { Bottom, Left, Right }

/// Where the group lives. `inset` is the space the Dock occupies at its edge
/// and `along` the centre of the icon on that edge.
pub struct Anchor { pub edge: Edge, pub along: i32, pub inset: i32 }

pub struct Layout {
    pub slots: Vec<Slot>,
    /// Backing of the grid. A fan floats freely.
    pub panel: Option<Rect>,
    pub bounds: Rect,
    /// Cards per row, for the arrow keys.
    pub columns: usize,
}

const CARD: (i32, i32) = (144, 90);
/// Below this height a window can no longer be recognized.
const SMALLEST_FAN_CARD: i32 = 60;
const LARGEST_FAN: usize = 8;
const GAP: i32 = 14;
const LABEL_H: i32 = 26;
const EDGE: i32 = 12;
/// Between a panel and the Dock, with room for the pointer to its icon.
pub const DOCK_GAP: i32 = 17;

/// Room for the shadow left of and above a surface. The desktop moves windows
/// that reach beyond the screen or below the menu bar, which would shift the
/// surface itself.
pub fn margins(surface: Rect, wanted: i32) -> (i32, i32) {
    (surface.x.clamp(0, wanted), (surface.y - 28).clamp(0, wanted))
}
const MENU_BAR: i32 = 28;
const PAD: i32 = 16;

fn fan(widths: &[i32], a: &Anchor, screen: (i32, i32)) -> Option<Layout> {
    let n = widths.len() as i32;
    let bottom = screen.1 - a.inset - GAP;
    let room = bottom - MENU_BAR - EDGE;
    let h = (room / n - GAP).min(CARD.1);
    if a.edge != Edge::Bottom || widths.len() > LARGEST_FAN || h < SMALLEST_FAN_CARD {
        return None;
    }
    let w = h * CARD.0 / CARD.1;
    let widest = widths.iter().copied().max().unwrap_or(0);
    let bend = |i: i32| i * i * 14 / (n - 1).max(1);
    // Labels sit on the left and the arc leans right, unless the edge is near.
    let labels_left = a.along - w / 2 - 10 - widest >= EDGE;
    let side = if labels_left { 1 } else { -1 };
    let mut slots: Vec<Slot> = widths.iter().zip(0..).map(|(lw, i)| {
        let x = a.along - w / 2 + side * bend(i);
        let y = bottom - h - i * (h + GAP);
        let lx = if labels_left { x - 10 - lw } else { x + w + 10 };
        Slot { card: Rect::new(x, y, w, h), label: Rect::new(lx, y + (h - LABEL_H) / 2, *lw, LABEL_H) }
    }).collect();
    let bounds = shift_inside(&mut slots, screen);
    Some(Layout { slots, panel: None, bounds, columns: 1 })
}

fn bounds(slots: &[Slot]) -> Rect {
    slots.iter().fold(slots[0].card, |r, s| r.union(s.card).union(s.label))
}

fn shift_inside(slots: &mut [Slot], screen: (i32, i32)) -> Rect {
    let b = bounds(slots);
    // On a screen that is too narrow, the start of the labels wins.
    let dx = (screen.0 - EDGE - b.x - b.w).min(0).max(EDGE - b.x);
    for s in slots.iter_mut() {
        s.card.x += dx;
        s.label.x += dx;
    }
    bounds(slots)
}

fn grid(n: usize, a: &Anchor, screen: (i32, i32)) -> Layout {
    let (mut room_w, mut room_h) = (screen.0 - 2 * (EDGE + PAD), screen.1 - MENU_BAR - 2 * (EDGE + PAD));
    if a.edge == Edge::Bottom { room_h -= a.inset + DOCK_GAP - EDGE } else { room_w -= a.inset + DOCK_GAP - EDGE }
    let n = n as i32;
    let ceil = |a: i32, b: i32| (a + b - 1) / b;
    // The largest cards that fit. Prefer a grid wider than tall.
    let (mut cw, mut columns, mut rows) = (CARD.0, 1, n);
    loop {
        let ch = cw * CARD.1 / CARD.0;
        let most = ((room_w + GAP) / (cw + GAP)).max(1);
        let tall = ((room_h + GAP) / (ch + LABEL_H + GAP)).max(1);
        columns = (1..=most).find(|c| c * c * 2 >= n * 3).unwrap_or(most).max(ceil(n, tall));
        rows = ceil(n, columns);
        if columns <= most || cw <= 32 { break; }
        cw -= 4;
    }
    let ch = cw * CARD.1 / CARD.0;
    let (w, h) = (columns * (cw + GAP) - GAP + 2 * PAD, rows * (ch + LABEL_H + GAP) - GAP + 2 * PAD);
    let clamp = |v: i32, lo: i32, hi: i32| v.min(hi).max(lo);
    let across = clamp(a.along - w / 2, EDGE, screen.0 - EDGE - w);
    let upright = clamp(a.along - h / 2, MENU_BAR + EDGE, screen.1 - EDGE - h);
    let (x, y) = match a.edge {
        Edge::Bottom => (across, (screen.1 - a.inset - DOCK_GAP - h).max(MENU_BAR + EDGE)),
        Edge::Left => (a.inset + DOCK_GAP, upright),
        Edge::Right => (screen.0 - a.inset - DOCK_GAP - w, upright),
    };
    let slots = (0..n).map(|i| {
        let card = Rect::new(x + PAD + i % columns * (cw + GAP), y + PAD + i / columns * (ch + LABEL_H + GAP), cw, ch);
        Slot { card, label: Rect::new(card.x, card.y + ch, cw, LABEL_H) }
    }).collect();
    let panel = Rect::new(x, y, w, h);
    Layout { slots, panel: Some(panel), bounds: panel, columns: columns as usize }
}

/// `widths` are the label widths. The first instance is closest to the Dock.
pub fn arrange(widths: &[i32], anchor: &Anchor, screen: (i32, i32)) -> Layout {
    fan(widths, anchor, screen).unwrap_or_else(|| grid(widths.len(), anchor, screen))
}

/// Move the selection with an arrow: dx to the right, dy down.
pub fn step(selected: Option<usize>, count: usize, layout: &Layout, dx: i32, dy: i32) -> Option<usize> {
    if count == 0 { return None; }
    let Some(at) = selected else { return Some(0) };
    // A fan grows upwards from its first card.
    let delta = if layout.panel.is_none() { dx - dy } else { dx + dy * layout.columns as i32 };
    let next = at as i32 + delta;
    Some(if (0..count as i32).contains(&next) { next as usize } else { at })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn inside(l: &Layout, screen: (i32, i32), a: &Anchor) {
        let area = match a.edge {
            Edge::Bottom => Rect::new(0, MENU_BAR, screen.0, screen.1 - MENU_BAR - a.inset),
            Edge::Left => Rect::new(a.inset, MENU_BAR, screen.0 - a.inset, screen.1 - MENU_BAR),
            Edge::Right => Rect::new(0, MENU_BAR, screen.0 - a.inset, screen.1 - MENU_BAR),
        };
        for (i, s) in l.slots.iter().enumerate() {
            for r in [s.card, s.label, l.bounds] {
                assert!(area.contains(r.x, r.y), "{r:?} {area:?}");
                assert!(r.x + r.w <= area.x + area.w && r.y + r.h <= area.y + area.h, "{r:?} {area:?}");
            }
            for o in &l.slots[..i] {
                assert!(!o.card.contains(s.card.x + s.card.w / 2, s.card.y + s.card.h / 2));
            }
        }
    }

    #[test]
    fn every_count_fits_on_every_screen_and_edge() {
        for screen in [(800, 600), (1024, 768), (1280, 720), (1920, 1080), (3840, 2160)] {
            for edge in [Edge::Bottom, Edge::Left, Edge::Right] {
                let length = if edge == Edge::Bottom { screen.0 } else { screen.1 };
                for along in [40, length / 2, length - 40] {
                    for n in 3..=40 {
                        let a = Anchor { edge, along, inset: 74 };
                        let l = arrange(&vec![200; n], &a, screen);
                        assert_eq!(l.slots.len(), n);
                        inside(&l, screen, &a);
                    }
                }
            }
        }
    }

    #[test]
    fn few_instances_rise_from_the_icon_and_many_form_a_grid() {
        let a = Anchor { edge: Edge::Bottom, along: 500, inset: 74 };
        let l = arrange(&[90, 200, 120], &a, (1024, 768));
        assert!(l.panel.is_none());
        assert_eq!(l.slots[0].card.x + l.slots[0].card.w / 2, 500);
        assert!(l.slots[1].card.y < l.slots[0].card.y && l.slots[2].card.x > l.slots[1].card.x);
        assert!(l.slots.iter().all(|s| s.label.x + s.label.w < s.card.x));
        assert!(arrange(&[90; 9], &a, (1920, 1080)).panel.is_some());
        assert!(arrange(&[90; 3], &Anchor { edge: Edge::Left, ..a }, (1024, 768)).panel.is_some());
        // Near the left edge the labels change sides.
        let l = arrange(&[200; 3], &Anchor { along: 90, ..a }, (1024, 768));
        assert!(l.slots.iter().all(|s| s.label.x > s.card.x));
    }

    #[test]
    fn arrows_follow_the_picture_and_stop_at_the_ends() {
        let a = Anchor { edge: Edge::Bottom, along: 500, inset: 74 };
        let fan = arrange(&[90; 3], &a, (1024, 768));
        assert_eq!(step(None, 3, &fan, 0, -1), Some(0));
        assert_eq!(step(Some(0), 3, &fan, 0, -1), Some(1));
        assert_eq!(step(Some(0), 3, &fan, 0, 1), Some(0));
        assert_eq!(step(Some(2), 3, &fan, 0, -1), Some(2));
        let grid = arrange(&[90; 12], &a, (1024, 768));
        assert_eq!(step(Some(0), 12, &grid, 0, 1), Some(grid.columns));
        assert_eq!(step(Some(0), 12, &grid, -1, 0), Some(0));
    }
}
