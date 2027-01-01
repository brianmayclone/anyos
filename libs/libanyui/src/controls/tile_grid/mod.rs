//! TileGrid: large tiles with a picture and a name below, for places that
//! are opened often. Tiles can be dragged to another place.
//!
//! The text holds one name per line. `base.state` is the tile that was
//! pressed last, `NONE` beside all tiles. A click means open. A change means
//! that a tile was moved, see `take_move`. A submit asks to remove `state`.
//! With `adding`, a last tile with a plus follows; a click on it reports the
//! number behind the last name.

use crate::control::{
    prepare_render, Control, ControlBase, ControlId, ControlKind, EventResponse, TextControlBase,
    KEY_DELETE, KEY_DOWN, KEY_END, KEY_ENTER, KEY_HOME, KEY_LEFT, KEY_RIGHT, KEY_SPACE, KEY_UP, MOD_CTRL,
};
use crate::theme::{scale, scale_i32};
use alloc::vec::Vec;

pub(crate) mod picture;
mod places;
pub use picture::Picture;
use places::Places;

pub const NONE: u32 = u32::MAX;
const NAME_SIZE: u16 = 12;
const CORNER: u32 = 10;
/// The pointer moves this far before a press becomes a drag.
const DRAG_START: i32 = 6;

/// A pressed tile.
struct Press {
    tile: usize,
    from: (i32, i32),
    at: (i32, i32),
    /// Where the tile would land.
    target: Option<usize>,
}

pub struct TileGrid {
    text_base: TextControlBase,
    pictures: Vec<Option<Picture>>,
    /// One bit for each tile that shows a pin.
    pinned: u32,
    /// Context menu of tiles with a pin, that of the others without one.
    pinned_menu: Option<ControlId>,
    adding: bool,
    hovered: Option<usize>,
    /// The tile that the keyboard acts on.
    current: usize,
    press: Option<Press>,
    /// The release ended a drag, so the click that follows opens nothing.
    dropped: bool,
    moved: Option<(usize, usize)>,
}

impl TileGrid {
    pub fn new(text_base: TextControlBase) -> Self {
        let mut grid = Self {
            text_base,
            pictures: Vec::new(),
            pinned: 0,
            pinned_menu: None,
            adding: false,
            hovered: None,
            current: 0,
            press: None,
            dropped: false,
            moved: None,
        };
        grid.text_base.base.state = NONE;
        grid
    }

    fn names(&self) -> impl Iterator<Item = &[u8]> {
        self.text_base.text.split(|&b| b == b'\n').filter(|name| !name.is_empty())
    }

    fn len(&self) -> usize {
        self.names().count()
    }

    fn cells(&self) -> usize {
        self.len() + self.adding as usize
    }

    fn places(&self) -> Places {
        Places::new(self.text_base.base.w)
    }

    /// Height that shows all tiles in this width.
    pub fn full_height(&self, width: u32) -> u32 {
        Places::new(width).height(self.cells())
    }

    fn is_pinned(&self, tile: usize) -> bool {
        tile < 32 && self.pinned >> tile & 1 != 0
    }

    pub fn set_options(&mut self, pinned: u32, pinned_menu: Option<ControlId>, adding: bool) {
        self.pinned_menu = pinned_menu;
        if (self.pinned, self.adding) != (pinned, adding) {
            (self.pinned, self.adding) = (pinned, adding);
            self.text_base.base.mark_dirty();
        }
    }

    pub fn set_picture(&mut self, tile: usize, picture: Option<Picture>) {
        if tile >= self.len() {
            return;
        }
        if self.pictures.len() <= tile {
            self.pictures.resize_with(tile + 1, || None);
        }
        self.pictures[tile] = picture;
        self.text_base.base.mark_dirty();
    }

    /// The last move, from and to, until it was asked for.
    pub fn take_move(&mut self) -> Option<(usize, usize)> {
        self.moved.take()
    }

    /// The context menu belongs to tiles, not to the space around them.
    pub fn menu(&self) -> Option<ControlId> {
        let tile = self.text_base.base.state as usize;
        let own = self.pinned_menu.filter(|_| self.is_pinned(tile));
        own.or(self.text_base.base.context_menu).filter(|_| tile < self.len())
    }

    fn select(&mut self, tile: usize) {
        self.text_base.base.state = tile as u32;
        self.current = tile;
        self.text_base.base.mark_dirty();
    }

    fn move_to(&mut self, from: usize, to: usize) -> EventResponse {
        if from == to {
            return EventResponse::CONSUMED;
        }
        self.moved = Some((from, to));
        self.select(to);
        EventResponse::CHANGED
    }

    /// The cell where a tile is drawn while another one is dragged.
    fn shown_at(&self, tile: usize) -> usize {
        match &self.press {
            Some(Press { tile: from, target: Some(to), .. }) => {
                if tile == *from {
                    *to
                } else if *from < tile && tile <= *to {
                    tile - 1
                } else if *to <= tile && tile < *from {
                    tile + 1
                } else {
                    tile
                }
            }
            _ => tile,
        }
    }

    fn draw_tile(&self, surface: &crate::draw::Surface, at: (i32, i32), tile: usize, name: &[u8], lifted: bool) {
        let tc = crate::theme::colors();
        let base = &self.text_base.base;
        let (w, h) = (scale(places::WIDTH), scale(places::PICTURE));
        let (x, y) = at;
        let corner = scale(CORNER);
        let adding = tile >= self.len();
        let lit = self.hovered == Some(tile) || lifted;
        if lifted {
            crate::draw::draw_shadow_rounded_rect(surface, x, y, w, h, corner as i32, 0, scale_i32(3), scale_i32(10), 70);
        }
        if !adding || lit {
            crate::draw::fill_rounded_rect(surface, x, y, w, h, corner, if lit { tc.control_hover } else { tc.card_bg });
        }
        let middle = (x + w as i32 / 2, y + h as i32 / 2);
        match self.pictures.get(tile).and_then(Option::as_ref) {
            Some(picture) if !adding => picture.draw(surface, x, y, w, h, corner),
            _ if adding => {
                let (long, thick) = (scale_i32(22), scale_i32(2).max(1));
                let color = tc.text_secondary;
                crate::draw::fill_rect(surface, middle.0 - long / 2, middle.1 - thick / 2, long as u32, thick as u32, color);
                crate::draw::fill_rect(surface, middle.0 - thick / 2, middle.1 - long / 2, thick as u32, long as u32, color);
            }
            _ => {
                // Without any picture the first letter tells the tiles apart.
                let letter: alloc::string::String = core::str::from_utf8(name).unwrap_or_default().chars().take(1)
                    .flat_map(char::to_uppercase).collect();
                let size = crate::draw::scale_font(34);
                let (tw, _) = crate::draw::text_size_at(letter.as_bytes(), size);
                let ty = crate::draw::caption_y(y, h, 0, size);
                crate::draw::draw_text_sized(surface, middle.0 - tw as i32 / 2, ty, tc.text_secondary, letter.as_bytes(), size);
            }
        }
        crate::draw::draw_rounded_border(surface, x, y, w, h, corner, if lit { tc.input_border } else { tc.card_border });
        if base.focused && self.current == tile && !lifted {
            // Around the picture, which would cover a ring inside.
            for out in 1..=scale(3) {
                crate::draw::draw_rounded_border(surface, x - out as i32, y - out as i32, w + 2 * out, h + 2 * out, corner + out, tc.accent);
            }
        }

        let size = crate::draw::scale_font(NAME_SIZE);
        let measure = |s: &str| crate::draw::text_size_at(s.as_bytes(), size).0;
        let pin = if self.is_pinned(tile) { scale(14) } else { 0 };
        let short = crate::dialogs::layout::shorten(core::str::from_utf8(name).unwrap_or_default(), w - pin, measure);
        let left = middle.0 - (measure(&short) + pin) as i32 / 2;
        let (line, line_h) = (y + h as i32 + scale_i32(places::NAME_GAP as i32), scale(places::NAME));
        if pin > 0 {
            super::chrome::draw_symbol(surface, left + pin as i32 / 2 - scale_i32(2), line + line_h as i32 / 2,
                super::chrome::Symbol::Pin, tc.text_secondary);
        }
        crate::draw::draw_text_sized(surface, left + pin as i32, crate::draw::caption_y(line, line_h, 0, size),
            if adding { tc.text_secondary } else { tc.text }, short.as_bytes(), size);
    }
}

impl Control for TileGrid {
    fn base(&self) -> &ControlBase {
        &self.text_base.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.text_base.base
    }
    fn text_base(&self) -> Option<&TextControlBase> {
        Some(&self.text_base)
    }
    fn text_base_mut(&mut self) -> Option<&mut TextControlBase> {
        Some(&mut self.text_base)
    }
    fn kind(&self) -> ControlKind {
        ControlKind::TileGrid
    }
    fn is_interactive(&self) -> bool {
        !self.text_base.base.disabled
    }
    fn accepts_focus(&self) -> bool {
        self.is_interactive()
    }

    /// New names start without pictures.
    fn set_text(&mut self, text: &[u8]) {
        self.text_base.text = text.to_vec();
        self.pictures.clear();
        self.press = None;
        self.hovered = None;
        self.current = self.current.min(self.cells().saturating_sub(1));
        self.text_base.base.mark_dirty();
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let ctx = prepare_render(&self.text_base.base, ax, ay);
        let clip = surface.with_clip(ctx.x, ctx.y, ctx.w, ctx.h);
        let places = self.places();
        let dragged = self.press.as_ref().filter(|press| press.target.is_some());
        let add: &[u8] = &self.text_base.text[self.text_base.text.len()..];
        for (tile, name) in self.names().chain(self.adding.then_some(add)).enumerate() {
            if dragged.is_some_and(|press| press.tile == tile) {
                continue;
            }
            let (x, y) = places.cell(self.shown_at(tile));
            self.draw_tile(&clip, (ctx.x + scale_i32(x), ctx.y + scale_i32(y)), tile, name, false);
        }
        if let Some((press, name)) = dragged.and_then(|press| Some((press, self.names().nth(press.tile)?))) {
            let (x, y) = places.cell(press.tile);
            let at = (x + press.at.0 - press.from.0, y + press.at.1 - press.from.1);
            self.draw_tile(&clip, (ctx.x + scale_i32(at.0), ctx.y + scale_i32(at.1)), press.tile, name, true);
        }
    }

    fn handle_mouse_down(&mut self, lx: i32, ly: i32, button: u32) -> EventResponse {
        self.dropped = false;
        let hit = self.places().hit(lx, ly, self.cells());
        self.text_base.base.state = hit.map_or(NONE, |tile| tile as u32);
        if let Some(tile) = hit {
            self.current = tile;
            if button & 1 != 0 && tile < self.len() {
                self.press = Some(Press { tile, from: (lx, ly), at: (lx, ly), target: None });
            }
        }
        self.text_base.base.mark_dirty();
        EventResponse::CONSUMED
    }

    fn handle_mouse_move(&mut self, lx: i32, ly: i32) -> EventResponse {
        let (places, len) = (self.places(), self.len());
        if let Some(press) = &mut self.press {
            press.at = (lx, ly);
            let far = (lx - press.from.0).abs().max((ly - press.from.1).abs()) >= DRAG_START;
            if far || press.target.is_some() {
                press.target = Some(places.nearest(lx, ly, len));
                self.hovered = None;
                return EventResponse::CONSUMED;
            }
            return EventResponse::IGNORED;
        }
        let hovered = places.hit(lx, ly, self.cells());
        if hovered == self.hovered {
            return EventResponse::IGNORED;
        }
        self.hovered = hovered;
        EventResponse::CONSUMED
    }

    fn handle_mouse_up(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        let Some(press) = self.press.take() else { return EventResponse::IGNORED };
        let Some(target) = press.target else { return EventResponse::CONSUMED };
        self.dropped = true;
        self.text_base.base.mark_dirty();
        self.move_to(press.tile, target)
    }

    fn handle_mouse_leave(&mut self) {
        self.text_base.base.hovered = false;
        self.hovered = None;
        self.text_base.base.mark_dirty();
    }

    fn handle_click(&mut self, lx: i32, ly: i32, _button: u32) -> EventResponse {
        if core::mem::take(&mut self.dropped) {
            return EventResponse::CONSUMED;
        }
        match self.places().hit(lx, ly, self.cells()) {
            Some(tile) if tile as u32 == self.text_base.base.state => EventResponse::CLICK,
            _ => EventResponse::CONSUMED,
        }
    }

    fn handle_blur(&mut self) {
        self.text_base.base.focused = false;
        self.press = None;
        self.text_base.base.mark_dirty();
    }

    fn handle_key_down(&mut self, key: u32, _char: u32, modifiers: u32) -> EventResponse {
        let cells = self.cells();
        if cells == 0 {
            return EventResponse::IGNORED;
        }
        let from = self.current.min(cells - 1);
        let to = match key {
            KEY_LEFT => from.saturating_sub(1),
            KEY_RIGHT => (from + 1).min(cells - 1),
            KEY_UP | KEY_DOWN => self.places().beside(from, key == KEY_DOWN, cells),
            KEY_HOME => 0,
            KEY_END => cells - 1,
            KEY_ENTER | KEY_SPACE => {
                self.select(from);
                return EventResponse::CLICK;
            }
            KEY_DELETE if from < self.len() => {
                self.select(from);
                return EventResponse::SUBMIT;
            }
            _ => return EventResponse::IGNORED,
        };
        if modifiers & MOD_CTRL != 0 {
            return if from < self.len() { self.move_to(from, to.min(self.len() - 1)) } else { EventResponse::CONSUMED };
        }
        self.select(to);
        EventResponse::CONSUMED
    }
}
